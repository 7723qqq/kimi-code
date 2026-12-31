use std::time::Instant;

use super::*;

impl SparkEngine {
    pub fn generate(&mut self, prompt: &str, opts: &GenerateOptions) -> Result<GenerateResult, String> {
        let mut sink = |_chunk: StreamChunk| {};
        self.generate_with_stream(prompt, opts, &mut sink)
    }

    pub fn generate_segments(&mut self, segments: &[PromptSegment<'_>], opts: &GenerateOptions) -> Result<GenerateResult, String> {
        let mut sink = |_chunk: StreamChunk| {};
        self.generate_segments_with_stream(segments, opts, &mut sink)
    }

    pub fn generate_segments_with_stream<F: FnMut(StreamChunk)>(
        &mut self,
        segments: &[PromptSegment<'_>],
        opts: &GenerateOptions,
        on_chunk: &mut F,
    ) -> Result<GenerateResult, String> {
        let prompt_ids = self.encode_segments(segments)?;
        self.generate_ids_with_stream(prompt_ids, opts, on_chunk)
    }

    pub fn generate_with_stream<F: FnMut(StreamChunk)>(
        &mut self,
        prompt: &str,
        opts: &GenerateOptions,
        on_chunk: &mut F,
    ) -> Result<GenerateResult, String> {
        let prompt_ids = self.encode(prompt)?;
        self.generate_ids_with_stream(prompt_ids, opts, on_chunk)
    }

    pub(super) fn generate_ids_with_stream<F: FnMut(StreamChunk)>(
        &mut self,
        prompt_ids: Vec<i32>,
        opts: &GenerateOptions,
        on_chunk: &mut F,
    ) -> Result<GenerateResult, String> {
        self.tgt.ctx.set_current()?;
        self.calls += 1;
        let grammar_compiled = match opts.grammar.as_deref() {
            Some(g) if !g.trim().is_empty() => {
                Some(Grammar::parse(g, opts.grammar_root.as_deref().unwrap_or("root"))?)
            }
            _ => None,
        };
        let mut g_state = grammar_compiled.as_ref().map(|g| g.initial_state());
        let has_lora = !self.active_loras.is_empty();
        let use_tok_routing = self.has_early_token_routing();
        let use_spec_sample = opts.temperature > 0.01;
        let active_vocab_opt = if self.tgt.nv.is_some() {
            None
        } else {
            match opts.lang_vocab.as_deref() {
                Some(v) if !v.is_empty() && v != "all" && g_state.is_none() && !use_spec_sample => Some(v),
                _ => None,
            }
        };

        if prompt_ids.is_empty() {
            return Err("empty prompt".into());
        }
        let max_in = self
            .max_ctx
            .saturating_sub(opts.max_tokens.min(self.max_ctx) + 16);
        let ids = truncate_preserving_system(&prompt_ids, max_in, DEFAULT_EOS_ID);
        let max_new = opts
            .max_tokens
            .min(self.max_ctx.saturating_sub(ids.len() + BLOCK_SIZE + 2))
            .max(1);

        let (g1_cap, g4, g8) = if has_lora || active_vocab_opt.is_some() {
            self.ensure_lora_graphs_for(active_vocab_opt)?
        } else {
            (
                self.tgt.graph_m1_cap.ok_or("missing m1_cap graph")?,
                self.tgt.graph_m4.ok_or("missing m4 graph")?,
                self.tgt.graph_m8.ok_or("missing m8 graph")?,
            )
        };

        let t_prefill = Instant::now();
        let (raw_first_tok, last_chunk_len, prefix_reused_tokens, prefix_cache_hit) =
            self.prefill_cached(&ids, true)?;
        let prefill_ms = t_prefill.elapsed().as_secs_f64() * 1000.0;

        let mut pos = ids.len() as i32;
        let gd = self.dft.graph_draft.ok_or("missing draft graph")?;
        let gd_sample = self.dft.graph_draft_sample.ok_or("missing draft sample graph")?;
        let top_p = opts.top_p.clamp(0.01, 1.0);

        let mut out_ids: Vec<i32> = Vec::with_capacity(max_new.min(4096));
        let mut byte_acc: Vec<u8> = Vec::with_capacity(256);
        let mut emitted_bytes = 0usize;
        let mut stop_reason = "limit".to_string();
        let mut steps = 0usize;
        let mut drafted = 0usize;
        let mut accepted = 0usize;
        let mut m4_steps = 0usize;
        let mut loop_escapes = 0usize;
        let mut escape_remaining = 0usize;
        let mut last_escape_len = 0usize;
        let mut draft_ms = 0.0f64;
        let mut verify_ms = 0.0f64;
        let mut inject_ms = 0.0f64;
        let t_wall = Instant::now();

        let first_tok = if let Some(ref st) = g_state {
            if st.token_allowed(raw_first_tok, DEFAULT_EOS_ID, &self.token_bytes) {
                raw_first_tok
            } else {
                let row = self.read_logits_row(last_chunk_len - 1)?;
                match st.pick_best_valid_greedy(&row, DEFAULT_EOS_ID, &self.token_bytes) {
                    Some(t) => t,
                    None => {
                        stop_reason = "grammar".to_string();
                        DEFAULT_EOS_ID
                    }
                }
            }
        } else {
            raw_first_tok
        };

        if stop_reason == "limit" {
            if first_tok == DEFAULT_EOS_ID {
                stop_reason = "eos".to_string();
            } else {
                out_ids.push(first_tok);
                if let Some(bytes) = self.token_bytes.get(first_tok.max(0) as usize) {
                    byte_acc.extend_from_slice(bytes);
                }
                Self::emit_utf8_stream(&byte_acc, &mut emitted_bytes, &t_wall, 1, 0, on_chunk);
                if let Some(st) = g_state.take() {
                    g_state = st.try_step_bytes(&self.token_bytes[first_tok as usize]);
                    if g_state.is_none() {
                        stop_reason = "grammar".to_string();
                    }
                }
            }
        }

        let mut anchor = first_tok;
        while stop_reason == "limit"
            && out_ids.len() < max_new
            && (pos as usize) + BLOCK_SIZE + 2 < self.max_ctx
        {
            if g_state.is_some() && use_spec_sample {
                let tv = Instant::now();
                if use_tok_routing {
                    self.tgt.set_tok_lang(&[self.token_lang_route(anchor)])?;
                }
                self.tgt.set_pos(pos)?;
                self.tgt.embed_tokens(&[anchor])?;
                self.tgt.ctx.launch_graph(g1_cap)?;
                let row = self.read_logits_row(0)?;
                let st = g_state.as_ref().unwrap();
                let inv_temp = 1.0f32 / opts.temperature.max(0.05);
                let max_l = row.iter().copied().fold(f32::NEG_INFINITY, f32::max);
                let mut cands: Vec<(i32, f32)> = row
                    .iter()
                    .enumerate()
                    .filter_map(|(id, &lv)| {
                        let w = ((lv - max_l) * inv_temp).exp();
                        if w >= 1e-6 { Some((id as i32, w)) } else { None }
                    })
                    .collect();
                cands = st.filter_candidates(&cands, DEFAULT_EOS_ID, &self.token_bytes);
                let tt = if cands.is_empty() {
                    match st.pick_best_valid_greedy(&row, DEFAULT_EOS_ID, &self.token_bytes) {
                        Some(id) => id,
                        None => {
                            stop_reason = "grammar".to_string();
                            break;
                        }
                    }
                } else {
                    cands.sort_unstable_by(|a, b| {
                        b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal)
                    });
                    if top_p < 0.9999 {
                        let total_w: f32 = cands.iter().map(|x| x.1).sum();
                        let mut cum = 0.0f32;
                        let mut keep = 0usize;
                        for &(_, w) in &cands {
                            cum += w / total_w.max(1e-12);
                            keep += 1;
                            if cum >= top_p {
                                break;
                            }
                        }
                        cands.truncate(keep.max(1));
                    }
                    let sum_w: f32 = cands.iter().map(|x| x.1).sum();
                    let inv_s = 1.0 / sum_w.max(1e-12);
                    for p in &mut cands {
                        p.1 *= inv_s;
                    }
                    self.sample_from_dist(&cands)
                };
                verify_ms += tv.elapsed().as_secs_f64() * 1000.0;
                steps += 1;
                if tt == DEFAULT_EOS_ID {
                    stop_reason = "eos".to_string();
                    break;
                }
                out_ids.push(tt);
                if let Some(bytes) = self.token_bytes.get(tt.max(0) as usize) {
                    byte_acc.extend_from_slice(bytes);
                }
                if let Some(prev_st) = g_state.take() {
                    g_state = prev_st.try_step_bytes(&self.token_bytes[tt as usize]);
                }
                if g_state.is_none() {
                    stop_reason = "grammar".to_string();
                } else {
                    let ti = Instant::now();
                    self.dft.inject_ctx(&self.tgt, pos, 1)?;
                    inject_ms += ti.elapsed().as_secs_f64() * 1000.0;
                }
                Self::emit_utf8_stream(&byte_acc, &mut emitted_bytes, &t_wall, 1, 0, on_chunk);
                if stop_reason != "limit" {
                    break;
                }
                self.cached_ids.push(anchor);
                pos += 1;
                self.cached_dft_len = pos as usize;
                self.cached_max_written = self.cached_max_written.max(pos as usize);
                anchor = tt;
                let cooldown = 64usize << loop_escapes.min(4);
                let max_escapes = 12usize;
                if g_state.is_none()
                    && opts.loop_escape
                    && escape_remaining == 0
                    && loop_escapes < max_escapes
                    && out_ids.len() >= last_escape_len + cooldown
                    && detect_loop(&out_ids)
                {
                    loop_escapes += 1;
                    escape_remaining = opts.escape_burst;
                    last_escape_len = out_ids.len();
                }
                continue;
            }

            if escape_remaining > 0 && g_state.is_none() {
                let tv = Instant::now();
                if use_tok_routing {
                    self.tgt.set_tok_lang(&[self.token_lang_route(anchor)])?;
                }
                self.tgt.set_pos(pos)?;
                self.tgt.embed_tokens(&[anchor])?;
                self.tgt.ctx.launch_graph(g1_cap)?;
                let tt = self.sample_stochastic_m1(&out_ids, opts.escape_temp, opts.repeat_penalty)?;
                verify_ms += tv.elapsed().as_secs_f64() * 1000.0;
                steps += 1;
                if tt == DEFAULT_EOS_ID {
                    stop_reason = "eos".to_string();
                    break;
                }
                out_ids.push(tt);
                if let Some(bytes) = self.token_bytes.get(tt.max(0) as usize) {
                    byte_acc.extend_from_slice(bytes);
                }
                let ti = Instant::now();
                self.dft.inject_ctx(&self.tgt, pos, 1)?;
                inject_ms += ti.elapsed().as_secs_f64() * 1000.0;
                Self::emit_utf8_stream(&byte_acc, &mut emitted_bytes, &t_wall, 1, 0, on_chunk);
                self.cached_ids.push(anchor);
                pos += 1;
                self.cached_dft_len = pos as usize;
                self.cached_max_written = self.cached_max_written.max(pos as usize);
                anchor = tt;
                escape_remaining -= 1;
                continue;
            }

            if use_spec_sample {
                let inv_temp = 1.0f32 / opts.temperature.max(0.05);
                steps += 1;
                let td = Instant::now();
                let seed = self.next_seed();
                self.dft.set_sample_params(&self.tgt, inv_temp, seed)?;
                self.dft.set_draft_inputs(&self.tgt, pos, anchor)?;
                self.tgt.ctx.launch_graph(gd_sample)?;
                self.cached_max_written =
                    self.cached_max_written.max((pos as usize) + BLOCK_SIZE + 1);
                let (draft_toks, confs, d_lses, d_lx) =
                    self.dft.read_draft_sample_outputs(&self.tgt)?;
                draft_ms += td.elapsed().as_secs_f64() * 1000.0;

                let p012 = confs[0] * confs[1] * confs[2];
                let k_ver = if opts.conf_thresh > 0.0 && p012 < opts.conf_thresh {
                    m4_steps += 1;
                    3usize
                } else {
                    BLOCK_SIZE
                };
                drafted += k_ver;

                let tv = Instant::now();
                self.tgt.set_pos(pos)?;
                let ver_in_buf: Vec<i32> = if k_ver == 3 {
                    let v = vec![anchor, draft_toks[0], draft_toks[1], draft_toks[2]];
                    if use_tok_routing {
                        let routes = [
                            self.token_lang_route(v[0]),
                            self.token_lang_route(v[1]),
                            self.token_lang_route(v[2]),
                            self.token_lang_route(v[3]),
                        ];
                        self.tgt.set_tok_lang(&routes)?;
                    }
                    self.tgt.embed_tokens(&v)?;
                    self.tgt.ctx.launch_graph(g4)?;
                    v
                } else {
                    let mut v = vec![0i32; BLOCK_SIZE + 1];
                    v[0] = anchor;
                    v[1..].copy_from_slice(&draft_toks);
                    if use_tok_routing {
                        let mut routes = [0i32; BLOCK_SIZE + 1];
                        for i in 0..=BLOCK_SIZE {
                            routes[i] = self.token_lang_route(v[i]);
                        }
                        self.tgt.set_tok_lang(&routes)?;
                    }
                    self.tgt.embed_tokens(&v)?;
                    self.tgt.ctx.launch_graph(g8)?;
                    v
                };
                let (_, tgt_dists) = self.fetch_target_top_p(k_ver + 1, opts.temperature, top_p)?;
                verify_ms += tv.elapsed().as_secs_f64() * 1000.0;

                let mut n_acc = 1usize;
                let mut step_toks = 0u32;
                let mut step_acc = 0u32;
                let mut next_anchor = DEFAULT_EOS_ID;
                let mut done = false;
                for i in 0..=k_ver {
                    let p_dist = &tgt_dists[i];
                    if i == k_ver {
                        let bonus = self.sample_from_dist(p_dist);
                        if bonus == DEFAULT_EOS_ID {
                            stop_reason = "eos".to_string();
                            done = true;
                            break;
                        }
                        out_ids.push(bonus);
                        if let Some(bytes) = self.token_bytes.get(bonus.max(0) as usize) {
                            byte_acc.extend_from_slice(bytes);
                        }
                        step_toks += 1;
                        n_acc = k_ver + 1;
                        next_anchor = bonus;
                        break;
                    }
                    let x = draft_toks[i];
                    let p_x = p_dist
                        .iter()
                        .find(|&&(id, _)| id == x)
                        .map(|&(_, p)| p)
                        .unwrap_or(0.0);
                    let q_x = (d_lx[i] * inv_temp - d_lses[i]).exp().max(1e-30);
                    let u = self.next_u01();
                    if u * q_x < p_x {
                        accepted += 1;
                        step_acc += 1;
                        if x == DEFAULT_EOS_ID {
                            stop_reason = "eos".to_string();
                            done = true;
                            break;
                        }
                        out_ids.push(x);
                        if let Some(bytes) = self.token_bytes.get(x.max(0) as usize) {
                            byte_acc.extend_from_slice(bytes);
                        }
                        step_toks += 1;
                        if out_ids.len() >= max_new {
                            done = true;
                            break;
                        }
                        n_acc = i + 2;
                        continue;
                    }
                    let cand_ids: Vec<i32> = p_dist.iter().map(|&(id, _)| id).collect();
                    let d_cand_logits = self.dft.eval_markov_at_ids(&self.tgt, i, &cand_ids)?;
                    let mut resid: Vec<(i32, f32)> = Vec::with_capacity(p_dist.len());
                    let mut r_sum = 0.0f32;
                    for (k, &(id, p_v)) in p_dist.iter().enumerate() {
                        let q_v = if k < d_cand_logits.len() {
                            (d_cand_logits[k] * inv_temp - d_lses[i]).exp()
                        } else {
                            0.0
                        };
                        let w = (p_v - q_v).max(0.0);
                        if w > 0.0 {
                            r_sum += w;
                            resid.push((id, w));
                        }
                    }
                    let x_new = if r_sum > 1e-12 {
                        let inv_r = 1.0f32 / r_sum;
                        for pair in &mut resid {
                            pair.1 *= inv_r;
                        }
                        self.sample_from_dist(&resid)
                    } else {
                        self.sample_from_dist(p_dist)
                    };
                    if x_new == DEFAULT_EOS_ID {
                        stop_reason = "eos".to_string();
                        done = true;
                        break;
                    }
                    out_ids.push(x_new);
                    if let Some(bytes) = self.token_bytes.get(x_new.max(0) as usize) {
                        byte_acc.extend_from_slice(bytes);
                    }
                    step_toks += 1;
                    n_acc = i + 1;
                    next_anchor = x_new;
                    break;
                }
                if !done {
                    let ti = Instant::now();
                    self.dft.inject_ctx(&self.tgt, pos, n_acc)?;
                    inject_ms += ti.elapsed().as_secs_f64() * 1000.0;
                }
                if step_toks > 0 {
                    Self::emit_utf8_stream(
                        &byte_acc,
                        &mut emitted_bytes,
                        &t_wall,
                        step_toks,
                        step_acc,
                        on_chunk,
                    );
                }
                if done {
                    break;
                }
                self.cached_ids.extend_from_slice(&ver_in_buf[..n_acc]);
                pos += n_acc as i32;
                self.cached_dft_len = pos as usize;
                self.cached_max_written = self.cached_max_written.max(pos as usize);
                anchor = next_anchor;
                continue;
            }

            steps += 1;
            let td = Instant::now();
            self.dft.set_draft_inputs(&self.tgt, pos, anchor)?;
            self.tgt.ctx.launch_graph(gd)?;
            self.cached_max_written =
                self.cached_max_written.max((pos as usize) + BLOCK_SIZE + 1);
            let (draft_toks, confs) = self.dft.read_draft_toks_and_confs(&self.tgt)?;
            draft_ms += td.elapsed().as_secs_f64() * 1000.0;

            let p012 = confs[0] * confs[1] * confs[2];
            let k_ver = if opts.conf_thresh > 0.0 && p012 < opts.conf_thresh {
                m4_steps += 1;
                3usize
            } else {
                BLOCK_SIZE
            };
            drafted += k_ver;

            let tv = Instant::now();
            self.tgt.set_pos(pos)?;
            let ver_in_buf: Vec<i32> = if k_ver == 3 {
                let v = vec![anchor, draft_toks[0], draft_toks[1], draft_toks[2]];
                if use_tok_routing {
                    let routes = [
                        self.token_lang_route(v[0]),
                        self.token_lang_route(v[1]),
                        self.token_lang_route(v[2]),
                        self.token_lang_route(v[3]),
                    ];
                    self.tgt.set_tok_lang(&routes)?;
                }
                self.tgt.embed_tokens(&v)?;
                self.tgt.ctx.launch_graph(g4)?;
                v
            } else {
                let mut v = vec![0i32; BLOCK_SIZE + 1];
                v[0] = anchor;
                v[1..].copy_from_slice(&draft_toks);
                if use_tok_routing {
                    let mut routes = [0i32; BLOCK_SIZE + 1];
                    for i in 0..=BLOCK_SIZE {
                        routes[i] = self.token_lang_route(v[i]);
                    }
                    self.tgt.set_tok_lang(&routes)?;
                }
                self.tgt.embed_tokens(&v)?;
                self.tgt.ctx.launch_graph(g8)?;
                v
            };
            let tgt_toks = self.tgt.read_tokens(k_ver + 1)?;
            verify_ms += tv.elapsed().as_secs_f64() * 1000.0;

            let mut n_acc = 1usize;
            let mut step_toks = 0u32;
            let mut step_acc = 0u32;
            let mut next_anchor = tgt_toks[0];
            let mut done = false;
            for i in 0..=k_ver {
                let raw_tt = tgt_toks[i];
                let tt = if let Some(ref st) = g_state {
                    if st.token_allowed(raw_tt, DEFAULT_EOS_ID, &self.token_bytes) {
                        raw_tt
                    } else {
                        let row = self.read_logits_row(i)?;
                        match st.pick_best_valid_greedy(&row, DEFAULT_EOS_ID, &self.token_bytes) {
                            Some(valid) => valid,
                            None => {
                                stop_reason = "grammar".to_string();
                                done = true;
                                break;
                            }
                        }
                    }
                } else {
                    raw_tt
                };
                if tt == DEFAULT_EOS_ID {
                    stop_reason = "eos".to_string();
                    done = true;
                    break;
                }
                out_ids.push(tt);
                if let Some(bytes) = self.token_bytes.get(tt.max(0) as usize) {
                    byte_acc.extend_from_slice(bytes);
                }
                step_toks += 1;
                if let Some(prev_st) = g_state.take() {
                    g_state = prev_st.try_step_bytes(&self.token_bytes[tt as usize]);
                    if g_state.is_none() {
                        stop_reason = "grammar".to_string();
                        done = true;
                        break;
                    }
                }
                if out_ids.len() >= max_new {
                    done = true;
                    break;
                }
                if i < k_ver && tt == draft_toks[i] {
                    accepted += 1;
                    step_acc += 1;
                    n_acc = i + 2;
                    continue;
                }
                n_acc = i + 1;
                next_anchor = tt;
                break;
            }
            if !done {
                let ti = Instant::now();
                self.dft.inject_ctx(&self.tgt, pos, n_acc)?;
                inject_ms += ti.elapsed().as_secs_f64() * 1000.0;
            }
            if step_toks > 0 {
                Self::emit_utf8_stream(
                    &byte_acc,
                    &mut emitted_bytes,
                    &t_wall,
                    step_toks,
                    step_acc,
                    on_chunk,
                );
            }
            if done {
                break;
            }
            self.cached_ids.extend_from_slice(&ver_in_buf[..n_acc]);
            pos += n_acc as i32;
            self.cached_dft_len = pos as usize;
            self.cached_max_written = self.cached_max_written.max(pos as usize);
            anchor = next_anchor;

            let cooldown = 64usize << loop_escapes.min(4);
            let max_escapes = 12usize;
            if g_state.is_none()
                && opts.loop_escape
                && loop_escapes < max_escapes
                && out_ids.len() >= last_escape_len + cooldown
                && detect_loop(&out_ids)
            {
                loop_escapes += 1;
                escape_remaining = opts.escape_burst;
                last_escape_len = out_ids.len();
            }
        }

        let wall_ms = t_wall.elapsed().as_secs_f64() * 1000.0;
        let mut clean_text = self.decode(&out_ids)?;
        for s in &opts.stop_strings {
            if let Some(idx) = clean_text.find(s) {
                clean_text.truncate(idx);
                stop_reason = "stop".to_string();
            }
        }
        Ok(GenerateResult {
            tokens: out_ids.len(),
            text: clean_text,
            wall_ms,
            tps: out_ids.len() as f64 / (wall_ms / 1000.0).max(1e-6),
            stop_reason,
            steps,
            drafted,
            accepted,
            m4_steps,
            loop_escapes,
            draft_ms,
            verify_ms,
            inject_ms,
            prefill_ms,
            prefix_reused_tokens,
            prefix_cache_hit,
        })
    }
}
