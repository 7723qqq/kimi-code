use super::*;

impl SparkEngine {
    pub(super) fn prefill_cached(
        &mut self,
        ids: &[i32],
        run_dspark_inject: bool,
    ) -> Result<(i32, usize, usize, bool), String> {
        let cur_sig = self.current_lora_sig();
        let lcp = if self.cached_lora_sig == cur_sig && !self.cached_ids.is_empty() {
            let raw_lcp = common_prefix_len(&self.cached_ids, ids).min(ids.len().saturating_sub(1));
            let ring_intact = self.cached_max_written <= RING_CACHE_CAP
                || self.cached_max_written <= raw_lcp + (RING_CACHE_CAP - SLIDING_WINDOW);
            let dft_intact = !run_dspark_inject || self.cached_dft_len >= raw_lcp;
            if ring_intact && dft_intact { raw_lcp } else { 0 }
        } else {
            0
        };

        let cache_hit = lcp > 0;
        if cache_hit {
            self.prefix_hits = self.prefix_hits.saturating_add(1);
            self.cached_ids.truncate(lcp);
            if run_dspark_inject {
                self.cached_dft_len = lcp;
            } else {
                self.cached_dft_len = self.cached_dft_len.min(lcp);
            }
        } else {
            self.tgt.clear_kv()?;
            if run_dspark_inject {
                self.dft.clear_kv(&self.tgt)?;
            }
            self.cached_ids.clear();
            self.cached_dft_len = 0;
            self.cached_max_written = 0;
            self.cached_lora_sig = cur_sig;
        }

        let use_tok_routing = self.has_early_token_routing();
        let lora_refs: Vec<(&LoraAdapter, f32)> = self
            .active_loras
            .iter()
            .filter_map(|(n, s)| self.loras.get(n).map(|a| (a, *s)))
            .collect();
        let mut pos = lcp as i32;
        let mut first_tok = 0i32;
        let mut last_chunk_len = 1usize;
        let remaining = &ids[lcp..];
        if remaining.len() > 8 {
            let total_chunks = remaining.len().div_ceil(MAX_PREFILL_M);
            let mut route_buf = Vec::new();
            for (ci, chunk) in remaining.chunks(MAX_PREFILL_M).enumerate() {
                let m = chunk.len();
                let is_last = ci + 1 == total_chunks;
                if use_tok_routing {
                    route_buf.clear();
                    route_buf.extend(chunk.iter().map(|&id| self.token_lang_route(id)));
                    self.tgt.set_p_tok_lang(&route_buf)?;
                }
                self.tgt.forward_prefill_with_loras(
                    chunk,
                    pos,
                    run_dspark_inject,
                    is_last,
                    &lora_refs,
                )?;
                if is_last {
                    last_chunk_len = 1;
                    first_tok = self.tgt.read_tokens(1)?[0];
                }
                if run_dspark_inject {
                    let mut sub = 0usize;
                    while sub < m {
                        let sub_m = (m - sub).min(8);
                        let ptr = self.tgt.d_p_layer_inp + (sub * 5 * 2560 * 4) as u64;
                        self.dft
                            .inject_ctx_from(&self.tgt, ptr, pos + sub as i32, sub_m)?;
                        sub += sub_m;
                    }
                }
                if run_dspark_inject || (ci + 1) % 32 == 0 {
                    self.tgt.ctx.sync()?;
                }
                self.cached_ids.extend_from_slice(chunk);
                pos += m as i32;
                self.cached_max_written = self.cached_max_written.max(pos as usize);
                if run_dspark_inject {
                    self.cached_dft_len = pos as usize;
                }
            }
            return Ok((first_tok, last_chunk_len, lcp, cache_hit));
        }
        for chunk in remaining.chunks(BLOCK_SIZE + 1) {
            let m = chunk.len();
            last_chunk_len = m;
            if use_tok_routing {
                let routes: Vec<i32> = chunk.iter().map(|&id| self.token_lang_route(id)).collect();
                self.tgt.set_tok_lang(&routes)?;
            }
            self.tgt.set_pos(pos)?;
            self.tgt.embed_tokens(chunk)?;
            self.tgt
                .forward_graph_body_with_loras(m, run_dspark_inject, true, &lora_refs)?;
            let toks = self.tgt.read_tokens(m)?;
            first_tok = toks[m - 1];
            if run_dspark_inject {
                self.dft.inject_ctx(&self.tgt, pos, m)?;
            }
            self.cached_ids.extend_from_slice(chunk);
            pos += m as i32;
            self.cached_max_written = self.cached_max_written.max(pos as usize);
            if run_dspark_inject {
                self.cached_dft_len = pos as usize;
            }
        }
        Ok((first_tok, last_chunk_len, lcp, cache_hit))
    }


    pub(super) fn prefill_cached_collect_norm_rows(
        &mut self,
        ids: &[i32],
        need_rows: &[usize],
    ) -> Result<(Vec<Vec<f32>>, usize, bool), String> {
        let earliest_need = need_rows.iter().copied().min().unwrap_or(ids.len());
        let cur_sig = self.current_lora_sig();
        let lcp = if self.cached_lora_sig == cur_sig && !self.cached_ids.is_empty() {
            let raw_lcp = common_prefix_len(&self.cached_ids, ids)
                .min(earliest_need)
                .min(ids.len().saturating_sub(1));
            let ring_intact = self.cached_max_written <= RING_CACHE_CAP
                || self.cached_max_written <= raw_lcp + (RING_CACHE_CAP - SLIDING_WINDOW);
            if ring_intact { raw_lcp } else { 0 }
        } else {
            0
        };

        let cache_hit = lcp > 0;
        if cache_hit {
            self.prefix_hits = self.prefix_hits.saturating_add(1);
            self.cached_ids.truncate(lcp);
            self.cached_dft_len = self.cached_dft_len.min(lcp);
        } else {
            self.tgt.clear_kv()?;
            self.cached_ids.clear();
            self.cached_dft_len = 0;
            self.cached_max_written = 0;
            self.cached_lora_sig = cur_sig;
        }

        let use_tok_routing = self.has_early_token_routing();
        let lora_refs: Vec<(&LoraAdapter, f32)> = self
            .active_loras
            .iter()
            .filter_map(|(n, s)| self.loras.get(n).map(|a| (a, *s)))
            .collect();
        let mut extracted: Vec<Option<Vec<f32>>> = vec![None; need_rows.len()];
        let mut pos = lcp as i32;
        let remaining = &ids[lcp..];
        let mut collect_for_chunk = |tgt: &SparkTargetEngine, from_prefill: bool, chunk_start: usize, m: usize| -> Result<(), String> {
            let mut local_idxs = Vec::new();
            let mut out_slots = Vec::new();
            for (slot, &gr) in need_rows.iter().enumerate() {
                if gr >= chunk_start && gr < chunk_start + m {
                    local_idxs.push(gr - chunk_start);
                    out_slots.push(slot);
                }
            }
            if !local_idxs.is_empty() {
                let rows = tgt.read_final_norm_rows(from_prefill, &local_idxs)?;
                for (slot, row) in out_slots.into_iter().zip(rows.into_iter()) {
                    extracted[slot] = Some(row);
                }
            }
            Ok(())
        };

        if remaining.len() > 8 {
            let mut route_buf = Vec::new();
            for chunk in remaining.chunks(MAX_PREFILL_M) {
                let m = chunk.len();
                if use_tok_routing {
                    route_buf.clear();
                    route_buf.extend(chunk.iter().map(|&id| self.token_lang_route(id)));
                    self.tgt.set_p_tok_lang(&route_buf)?;
                }
                self.tgt.forward_prefill_with_loras(chunk, pos, false, false, &lora_refs)?;
                collect_for_chunk(&self.tgt, true, pos as usize, m)?;
                self.tgt.ctx.sync()?;
                self.cached_ids.extend_from_slice(chunk);
                pos += m as i32;
                self.cached_max_written = self.cached_max_written.max(pos as usize);
            }
        } else {
            for chunk in remaining.chunks(BLOCK_SIZE + 1) {
                let m = chunk.len();
                if use_tok_routing {
                    let routes: Vec<i32> = chunk.iter().map(|&id| self.token_lang_route(id)).collect();
                    self.tgt.set_tok_lang(&routes)?;
                }
                self.tgt.set_pos(pos)?;
                self.tgt.embed_tokens(chunk)?;
                self.tgt.forward_graph_body_with_loras(m, false, false, &lora_refs)?;
                collect_for_chunk(&self.tgt, false, pos as usize, m)?;
                self.tgt.ctx.sync()?;
                self.cached_ids.extend_from_slice(chunk);
                pos += m as i32;
                self.cached_max_written = self.cached_max_written.max(pos as usize);
            }
        }
        let rows = extracted
            .into_iter()
            .enumerate()
            .map(|(i, opt)| opt.ok_or_else(|| format!("missing extracted norm row for slot {i}")))
            .collect::<Result<Vec<_>, String>>()?;
        Ok((rows, lcp, cache_hit))
    }

}
