use std::ffi::c_void;

use super::*;

impl SparkLoraTrainer {
    pub(super) fn ensure_kl_buffers(&self) -> Result<(CuDevicePtr, CuDevicePtr), String> {
        let mut ref_h = self.d_ref_h_final_bf16.get();
        if ref_h == 0 {
            ref_h = self.ctx.alloc(self.cfg.max_seq_len * T_H * 2)?;
            self.d_ref_h_final_bf16.set(ref_h);
        }
        let mut ref_logits = self.d_ref_logits_f32.get();
        if ref_logits == 0 {
            ref_logits = self.ctx.alloc(T_CE_CHUNK * T_VOCAB * 4)?;
            self.d_ref_logits_f32.set(ref_logits);
        }
        Ok((ref_h, ref_logits))
    }


    pub(super) fn run_reference_hidden(&self, t: usize, ref_h_bf16: CuDevicePtr) -> Result<(), String> {
        // Ping-pongs d_dh and d_dh_branch without touching d_ckpts[0] (embedding output).
        for li in 0..T_N_LAYERS {
            let src = if li == 0 {
                self.d_ckpts[0]
            } else if li % 2 == 1 {
                self.d_dh
            } else {
                self.d_dh_branch
            };
            let dst = if li + 1 == T_N_LAYERS {
                self.d_h_final_in
            } else if li % 2 == 0 {
                self.d_dh
            } else {
                self.d_dh_branch
            };
            self.forward_layer(li, t, src, dst, 0, 0.0, false)?;
        }
        self.rmsnorm_fwd(t, self.d_h_final_in, self.final_norm, ref_h_bf16, self.d_inv_rms_final)
    }

    pub fn forward_backward_guided(
        &self,
        ids: &[i32],
        labels: &[i32],
        row_weights: Option<&[f32]>,
        forbidden_ids: Option<&[Vec<i32>]>,
        loss_scale: f32,
        train_mode: bool,
        seed: u64,
        opts: GuidedLossOptions,
    ) -> Result<GuidedLossStats, String> {
        let t = ids.len();
        if t < 2 || t > self.cfg.max_seq_len || labels.len() != t {
            return Err(format!("invalid sample len t={t} (max {})", self.cfg.max_seq_len));
        }
        if let Some(ws) = row_weights && ws.len() != t {
            return Err(format!("row_weights len {} != ids len {t}", ws.len()));
        }
        if let Some(fs) = forbidden_ids && fs.len() != t {
            return Err(format!("forbidden_ids len {} != ids len {t}", fs.len()));
        }

        let mut valid_rows: Vec<i32> = Vec::new();
        let mut valid_tgts: Vec<i32> = Vec::new();
        let mut valid_weights: Vec<f32> = Vec::new();
        let mut valid_forbs: Vec<[i32; T_MAX_FORBIDDEN]> = Vec::new();
        let mut any_forb = false;
        let mut weight_sum = 0.0f64;

        for pos in 0..(t - 1) {
            let lbl = labels[pos + 1];
            if lbl < 0 {
                continue;
            }
            let w = row_weights.map_or(1.0f32, |ws| ws[pos + 1]);
            let mut slot = [-1i32; T_MAX_FORBIDDEN];
            if let Some(fs) = forbidden_ids {
                let mut written = 0usize;
                for &fid in &fs[pos + 1] {
                    if written >= T_MAX_FORBIDDEN {
                        break;
                    }
                    if fid < 0 || fid >= T_VOCAB as i32 || fid == lbl {
                        continue;
                    }
                    if slot[..written].contains(&fid) {
                        continue;
                    }
                    slot[written] = fid;
                    written += 1;
                    any_forb = true;
                }
            }
            valid_rows.push(pos as i32);
            valid_tgts.push(lbl);
            valid_weights.push(w);
            valid_forbs.push(slot);
            weight_sum += w as f64;
        }
        let n_valid = valid_rows.len();
        if n_valid == 0 {
            return Ok(GuidedLossStats::default());
        }

        let need_kl = opts.kl_mode != KlMode::None && ((train_mode && opts.kl_beta > 0.0) || opts.include_kl_in_eval);
        let kl_mode_i = if need_kl { opts.kl_mode as i32 } else { 0i32 };
        let (ref_h_bf16, ref_logits_f32) = if need_kl {
            self.ensure_kl_buffers()?
        } else {
            (0, 0)
        };

        let drop_p = if train_mode { self.cfg.dropout } else { 0.0 };
        self.embed_tokens(ids)?;
        if need_kl {
            self.run_reference_hidden(t, ref_h_bf16)?;
        }
        for li in 0..T_N_LAYERS {
            let src = self.d_ckpts[li];
            let dst = if li + 1 < T_N_LAYERS { self.d_ckpts[li + 1] } else { self.d_h_final_in };
            self.forward_layer(li, t, src, dst, seed, drop_p, true)?;
        }
        self.rmsnorm_fwd(t, self.d_h_final_in, self.final_norm, self.d_h_final_bf16, self.d_inv_rms_final)?;

        let ce_denom = if opts.normalize_by_weight { weight_sum.max(1e-12) } else { 1.0 };
        let aux_denom = if opts.normalize_by_weight { n_valid as f64 } else { 1.0 };
        let mut h_i = T_H as i32;
        let mut v_i = T_VOCAB as i32;
        if train_mode {
            self.ctx.zero_async(self.d_dh_branch, t * T_H * 4)?;
        }

        let mut ce_weighted_sum = 0.0f64;
        let mut ce_unweighted_sum = 0.0f64;
        let mut kl_sum = 0.0f64;
        let mut ul_sum = 0.0f64;
        let mf_i = if any_forb { T_MAX_FORBIDDEN as i32 } else { 0i32 };

        for chunk_start in (0..n_valid).step_by(T_CE_CHUNK) {
            let c_len = (n_valid - chunk_start).min(T_CE_CHUNK);
            let r_bytes: Vec<u8> = valid_rows[chunk_start..chunk_start + c_len].iter().flat_map(|v| v.to_le_bytes()).collect();
            let t_bytes: Vec<u8> = valid_tgts[chunk_start..chunk_start + c_len].iter().flat_map(|v| v.to_le_bytes()).collect();
            let ce_s_bytes: Vec<u8> = valid_weights[chunk_start..chunk_start + c_len]
                .iter()
                .flat_map(|&w| {
                    let s = if train_mode { ((loss_scale as f64) * (w as f64) / ce_denom) as f32 } else { 0.0 };
                    s.to_le_bytes()
                })
                .collect();
            let kl_s_val = if train_mode && need_kl && opts.kl_beta > 0.0 {
                ((loss_scale as f64) * (opts.kl_beta as f64) / aux_denom) as f32
            } else {
                0.0
            };
            let kl_s_bytes: Vec<u8> = (0..c_len).flat_map(|_| kl_s_val.to_le_bytes()).collect();
            let ul_s_bytes: Vec<u8> = valid_forbs[chunk_start..chunk_start + c_len]
                .iter()
                .flat_map(|slot| {
                    let has_any = slot[0] >= 0;
                    let s = if train_mode && has_any && opts.ul_weight > 0.0 {
                        ((loss_scale as f64) * (opts.ul_weight as f64) / aux_denom) as f32
                    } else {
                        0.0
                    };
                    s.to_le_bytes()
                })
                .collect();
            self.ctx.htod_async(self.d_row_idx, &r_bytes)?;
            self.ctx.htod_async(self.d_targets, &t_bytes)?;
            self.ctx.htod_async(self.d_row_ce_scales, &ce_s_bytes)?;
            self.ctx.htod_async(self.d_row_kl_scales, &kl_s_bytes)?;
            self.ctx.htod_async(self.d_row_ul_scales, &ul_s_bytes)?;
            if any_forb {
                let mut fb_bytes = Vec::with_capacity(c_len * T_MAX_FORBIDDEN * 4);
                for slot in &valid_forbs[chunk_start..chunk_start + c_len] {
                    for &fid in slot {
                        fb_bytes.extend_from_slice(&fid.to_le_bytes());
                    }
                }
                self.ctx.htod_async(self.d_forb_ids, &fb_bytes)?;
            }

            let mut c_i = c_len as i32;
            if need_kl {
                self.ctx.launch(self.k.gather_rows_bf16, ((T_H as u32).div_ceil(256), c_len as u32, 1), (256, 1, 1), 0, &mut [
                    (&ref_h_bf16 as *const u64) as *mut c_void,
                    (&self.d_row_idx as *const u64) as *mut c_void,
                    (&self.d_h_chunk_bf16 as *const u64) as *mut c_void,
                    (&mut h_i as *mut i32) as *mut c_void,
                    (&mut c_i as *mut i32) as *mut c_void,
                ])?;
                self.cublas.gemm_row_major_bf16_to_f32(
                    c_len, T_VOCAB, T_H, self.d_h_chunk_bf16, self.embedding, true, ref_logits_f32, 1.0, 0.0,
                )?;
            }
            self.ctx.launch(self.k.gather_rows_bf16, ((T_H as u32).div_ceil(256), c_len as u32, 1), (256, 1, 1), 0, &mut [
                (&self.d_h_final_bf16 as *const u64) as *mut c_void,
                (&self.d_row_idx as *const u64) as *mut c_void,
                (&self.d_h_chunk_bf16 as *const u64) as *mut c_void,
                (&mut h_i as *mut i32) as *mut c_void,
                (&mut c_i as *mut i32) as *mut c_void,
            ])?;
            self.cublas.gemm_row_major_bf16_to_f32(
                c_len, T_VOCAB, T_H, self.d_h_chunk_bf16, self.embedding, true, self.d_logits_f32, 1.0, 0.0,
            )?;

            let ref_ptr: CuDevicePtr = if need_kl { ref_logits_f32 } else { 0 };
            let forb_ptr: CuDevicePtr = if any_forb { self.d_forb_ids } else { 0 };
            let mut mf_arg = mf_i;
            let mut km_arg = kl_mode_i;
            self.ctx.launch(self.k.ce_guided_fwd_bwd, (c_len as u32, 1, 1), (256, 1, 1), 0, &mut [
                (&self.d_logits_f32 as *const u64) as *mut c_void,
                (&ref_ptr as *const u64) as *mut c_void,
                (&self.d_targets as *const u64) as *mut c_void,
                (&forb_ptr as *const u64) as *mut c_void,
                (&mut mf_arg as *mut i32) as *mut c_void,
                (&self.d_row_ce_scales as *const u64) as *mut c_void,
                (&self.d_row_kl_scales as *const u64) as *mut c_void,
                (&self.d_row_ul_scales as *const u64) as *mut c_void,
                (&self.d_row_losses as *const u64) as *mut c_void,
                (&self.d_row_kl_losses as *const u64) as *mut c_void,
                (&self.d_row_ul_losses as *const u64) as *mut c_void,
                (&mut v_i as *mut i32) as *mut c_void,
                (&mut c_i as *mut i32) as *mut c_void,
                (&mut km_arg as *mut i32) as *mut c_void,
            ])?;

            let mut ce_host = vec![0u8; c_len * 4];
            let mut kl_host = vec![0u8; c_len * 4];
            let mut ul_host = vec![0u8; c_len * 4];
            self.ctx.dtoh_sync(&mut ce_host, self.d_row_losses)?;
            self.ctx.dtoh_sync(&mut kl_host, self.d_row_kl_losses)?;
            self.ctx.dtoh_sync(&mut ul_host, self.d_row_ul_losses)?;
            for i in 0..c_len {
                let ce_v = f32::from_le_bytes(ce_host[i * 4..i * 4 + 4].try_into().unwrap()) as f64;
                let kl_v = f32::from_le_bytes(kl_host[i * 4..i * 4 + 4].try_into().unwrap()) as f64;
                let ul_v = f32::from_le_bytes(ul_host[i * 4..i * 4 + 4].try_into().unwrap()) as f64;
                let w_v = valid_weights[chunk_start + i] as f64;
                ce_unweighted_sum += ce_v;
                ce_weighted_sum += ce_v * w_v;
                kl_sum += kl_v;
                ul_sum += ul_v;
            }

            if train_mode {
                self.cast_f32_to_bf16(self.d_logits_f32, self.d_dlogits_bf16, c_len * T_VOCAB)?;
                self.cublas.gemm_row_major_bf16_to_bf16(
                    c_len, T_H, T_VOCAB, self.d_dlogits_bf16, self.embedding, false, self.d_d_h_chunk_bf16, 1.0, 0.0,
                )?;
                self.ctx.launch(self.k.scatter_rows_bf16_to_f32, ((T_H as u32).div_ceil(256), c_len as u32, 1), (256, 1, 1), 0, &mut [
                    (&self.d_d_h_chunk_bf16 as *const u64) as *mut c_void,
                    (&self.d_row_idx as *const u64) as *mut c_void,
                    (&self.d_dh_branch as *const u64) as *mut c_void,
                    (&mut h_i as *mut i32) as *mut c_void,
                    (&mut c_i as *mut i32) as *mut c_void,
                ])?;
            }
        }

        if train_mode {
            self.rmsnorm_bwd(t, self.d_dh_branch, self.d_h_final_in, self.final_norm, self.d_inv_rms_final, self.d_dh, false)?;
            for li in (0..T_N_LAYERS).rev() {
                self.backward_layer(li, t, seed, drop_p)?;
            }
        }
        self.ctx.sync()?;

        let ce_loss = if weight_sum > 0.0 {
            ce_weighted_sum / weight_sum
        } else {
            ce_unweighted_sum / (n_valid as f64)
        };
        let kl_loss = kl_sum / (n_valid as f64);
        let ul_loss = ul_sum / (n_valid as f64);
        let total = ce_loss
            + (if need_kl { opts.kl_beta as f64 } else { 0.0 }) * kl_loss
            + (opts.ul_weight as f64) * ul_loss;
        Ok(GuidedLossStats {
            total_loss: total as f32,
            ce_loss: ce_loss as f32,
            kl_loss: kl_loss as f32,
            ul_loss: ul_loss as f32,
            sum_logp: -ce_unweighted_sum,
            n_valid,
            weight_sum,
        })
    }

    pub fn forward_sum_logp(
        &self,
        ids: &[i32],
        labels: &[i32],
        apply_lora: bool,
        drop_p: f32,
        seed: u64,
    ) -> Result<(f64, usize), String> {
        let t = ids.len();
        if t < 2 || t > self.cfg.max_seq_len || labels.len() != t {
            return Err(format!("invalid sample len t={t} (max {})", self.cfg.max_seq_len));
        }
        let mut valid_rows: Vec<i32> = Vec::new();
        let mut valid_tgts: Vec<i32> = Vec::new();
        for pos in 0..(t - 1) {
            let lbl = labels[pos + 1];
            if lbl >= 0 {
                valid_rows.push(pos as i32);
                valid_tgts.push(lbl);
            }
        }
        let n_valid = valid_rows.len();
        if n_valid == 0 {
            return Ok((0.0, 0));
        }
        self.embed_tokens(ids)?;
        for li in 0..T_N_LAYERS {
            let src = self.d_ckpts[li];
            let dst = if li + 1 < T_N_LAYERS { self.d_ckpts[li + 1] } else { self.d_h_final_in };
            self.forward_layer(li, t, src, dst, seed, drop_p, apply_lora)?;
        }
        self.rmsnorm_fwd(t, self.d_h_final_in, self.final_norm, self.d_h_final_bf16, self.d_inv_rms_final)?;

        let mut h_i = T_H as i32;
        let mut v_i = T_VOCAB as i32;
        let mut loss_sum = 0.0f64;
        for chunk_start in (0..n_valid).step_by(T_CE_CHUNK) {
            let c_len = (n_valid - chunk_start).min(T_CE_CHUNK);
            let r_bytes: Vec<u8> = valid_rows[chunk_start..chunk_start + c_len].iter().flat_map(|v| v.to_le_bytes()).collect();
            let t_bytes: Vec<u8> = valid_tgts[chunk_start..chunk_start + c_len].iter().flat_map(|v| v.to_le_bytes()).collect();
            self.ctx.htod_async(self.d_row_idx, &r_bytes)?;
            self.ctx.htod_async(self.d_targets, &t_bytes)?;
            let mut c_i = c_len as i32;
            self.ctx.launch(self.k.gather_rows_bf16, ((T_H as u32).div_ceil(256), c_len as u32, 1), (256, 1, 1), 0, &mut [
                (&self.d_h_final_bf16 as *const u64) as *mut c_void,
                (&self.d_row_idx as *const u64) as *mut c_void,
                (&self.d_h_chunk_bf16 as *const u64) as *mut c_void,
                (&mut h_i as *mut i32) as *mut c_void,
                (&mut c_i as *mut i32) as *mut c_void,
            ])?;
            self.cublas.gemm_row_major_bf16_to_f32(
                c_len, T_VOCAB, T_H, self.d_h_chunk_bf16, self.embedding, true, self.d_logits_f32, 1.0, 0.0,
            )?;
            let mut gs = 0.0f32;
            self.ctx.launch(self.k.ce_softmax_fwd_bwd, (c_len as u32, 1, 1), (256, 1, 1), 0, &mut [
                (&self.d_logits_f32 as *const u64) as *mut c_void,
                (&self.d_targets as *const u64) as *mut c_void,
                (&self.d_row_losses as *const u64) as *mut c_void,
                (&mut v_i as *mut i32) as *mut c_void,
                (&mut c_i as *mut i32) as *mut c_void,
                (&mut gs as *mut f32) as *mut c_void,
            ])?;
            let mut l_host = vec![0u8; c_len * 4];
            self.ctx.dtoh_sync(&mut l_host, self.d_row_losses)?;
            for ch in l_host.chunks_exact(4) {
                loss_sum += f32::from_le_bytes(ch.try_into().unwrap()) as f64;
            }
        }
        self.ctx.sync()?;
        Ok((-loss_sum, n_valid))
    }

    pub fn step_rpo_pair(
        &self,
        chosen_ids: &[i32],
        chosen_labels: &[i32],
        rejected_ids: &[i32],
        rejected_labels: &[i32],
        beta: f32,
        rpo_alpha: f32,
        length_norm: bool,
        accum_scale: f32,
        train_mode: bool,
        seed_w: u64,
        seed_l: u64,
    ) -> Result<RpoPairStats, String> {
        let drop_p = if train_mode { self.cfg.dropout } else { 0.0 };
        let (ref_w, n_w) = self.forward_sum_logp(chosen_ids, chosen_labels, false, 0.0, 0)?;
        let (ref_l, n_l) = self.forward_sum_logp(rejected_ids, rejected_labels, false, 0.0, 0)?;
        if n_w == 0 || n_l == 0 {
            return Err(format!("empty response tokens in DPO pair: n_w={n_w} n_l={n_l}"));
        }
        let (cur_w, _) = self.forward_sum_logp(chosen_ids, chosen_labels, true, drop_p, seed_w)?;
        let (cur_l, _) = self.forward_sum_logp(rejected_ids, rejected_labels, true, drop_p, seed_l)?;

        let norm_w = if length_norm { n_w as f64 } else { 1.0 };
        let norm_l = if length_norm { n_l as f64 } else { 1.0 };
        let delta_w = (cur_w - ref_w) / norm_w;
        let delta_l = (cur_l - ref_l) / norm_l;
        let beta_f = beta as f64;
        let rpo_f = rpo_alpha as f64;
        let margin = beta_f * (delta_w - delta_l);
        let dpo_loss = if margin >= 0.0 {
            (-margin).exp().ln_1p()
        } else {
            -margin + margin.exp().ln_1p()
        };
        let sig_neg_m = if margin >= 0.0 {
            let e = (-margin).exp();
            e / (1.0 + e)
        } else {
            1.0 / (1.0 + margin.exp())
        };
        let nll_loss = -cur_w / (n_w as f64);
        let total_loss = dpo_loss + rpo_f * nll_loss;

        if train_mode {
            let sum_opts = GuidedLossOptions {
                kl_mode: KlMode::None,
                kl_beta: 0.0,
                ul_weight: 0.0,
                normalize_by_weight: false,
                include_kl_in_eval: false,
            };
            let w_scale = (((beta_f * sig_neg_m) / norm_w) + (rpo_f / (n_w as f64))) * (accum_scale as f64);
            let l_scale = (-(beta_f * sig_neg_m) / norm_l) * (accum_scale as f64);
            let _ = self.forward_backward_guided(
                chosen_ids, chosen_labels, None, None, w_scale as f32, true, seed_w, sum_opts,
            )?;
            let _ = self.forward_backward_guided(
                rejected_ids, rejected_labels, None, None, l_scale as f32, true, seed_l, sum_opts,
            )?;
        }

        Ok(RpoPairStats {
            total_loss: total_loss as f32,
            dpo_loss: dpo_loss as f32,
            nll_loss: nll_loss as f32,
            margin: margin as f32,
            reward_chosen: (beta_f * delta_w) as f32,
            reward_rejected: (beta_f * delta_l) as f32,
            n_chosen: n_w,
            n_rejected: n_l,
        })
    }

    pub fn forward_backward_pointer(
        &self,
        ids: &[i32],
        opt_positions: &[usize],
        decide_position: usize,
        target_idx: usize,
        head: &mut crate::pointer_head::PointerHeadTrainer,
        loss_scale: f32,
        apply_lora: bool,
        train_mode: bool,
        train_lora: bool,
        seed: u64,
    ) -> Result<(f32, Vec<f32>), String> {
        let t = ids.len();
        if t < 2 || t > self.cfg.max_seq_len {
            return Err(format!("invalid pointer sample len t={t} (max {})", self.cfg.max_seq_len));
        }
        if decide_position >= t || opt_positions.iter().any(|&p| p >= t) {
            return Err("pointer position out of bounds".into());
        }
        let drop_p = if train_mode && apply_lora { self.cfg.dropout } else { 0.0 };
        self.embed_tokens(ids)?;
        for li in 0..T_N_LAYERS {
            let src = self.d_ckpts[li];
            let dst = if li + 1 < T_N_LAYERS { self.d_ckpts[li + 1] } else { self.d_h_final_in };
            self.forward_layer(li, t, src, dst, seed, drop_p, apply_lora)?;
        }
        self.rmsnorm_fwd(t, self.d_h_final_in, self.final_norm, self.d_h_final_bf16, self.d_inv_rms_final)?;

        let read_bf16_row = |pos: usize| -> Result<Vec<f32>, String> {
            let mut raw = vec![0u8; T_H * 2];
            self.ctx.dtoh_sync(&mut raw, self.d_h_final_bf16 + (pos * T_H * 2) as u64)?;
            Ok(raw
                .chunks_exact(2)
                .map(|c| bf16::from_bits(u16::from_le_bytes(c.try_into().unwrap())).to_f32())
                .collect())
        };
        let h_decide = read_bf16_row(decide_position)?;
        let mut h_opts = Vec::with_capacity(opt_positions.len());
        for &p in opt_positions {
            h_opts.push(read_bf16_row(p)?);
        }

        let effective_scale = if train_mode { loss_scale } else { 0.0 };
        let (loss, scores, d_hd, d_ho) =
            head.forward_backward(&h_decide, &h_opts, target_idx, effective_scale)?;

        if train_mode && train_lora && apply_lora {
            let mut accum: std::collections::BTreeMap<usize, Vec<f32>> = std::collections::BTreeMap::new();
            let entry = accum.entry(decide_position).or_insert_with(|| vec![0.0; T_H]);
            for i in 0..T_H {
                entry[i] += d_hd[i];
            }
            for (&p, g) in opt_positions.iter().zip(d_ho.iter()) {
                let e = accum.entry(p).or_insert_with(|| vec![0.0; T_H]);
                for i in 0..T_H {
                    e[i] += g[i];
                }
            }
            self.ctx.zero_async(self.d_dh_branch, t * T_H * 4)?;
            for (pos, g) in accum {
                let bytes: Vec<u8> = g.iter().flat_map(|v| v.to_le_bytes()).collect();
                self.ctx.htod_async(self.d_dh_branch + (pos * T_H * 4) as u64, &bytes)?;
            }
            self.rmsnorm_bwd(t, self.d_dh_branch, self.d_h_final_in, self.final_norm, self.d_inv_rms_final, self.d_dh, false)?;
            for li in (0..T_N_LAYERS).rev() {
                self.backward_layer(li, t, seed, drop_p)?;
            }
        }
        self.ctx.sync()?;
        Ok((loss, scores))
    }

}
