use std::ffi::c_void;

use super::*;

impl SparkLoraTrainer {
    pub fn forward_backward_sample(
        &self,
        ids: &[i32],
        labels: &[i32],
        loss_scale: f32,
        train_mode: bool,
        seed: u64,
    ) -> Result<(f32, usize), String> {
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

        let drop_p = if train_mode { self.cfg.dropout } else { 0.0 };
        let id_bytes: Vec<u8> = ids.iter().flat_map(|v| v.to_le_bytes()).collect();
        self.ctx.htod_async(self.d_ids, &id_bytes)?;
        let mut h_i = T_H as i32;
        let mut t_i = t as i32;
        self.ctx.launch(self.k.embd_fwd, ((T_H as u32).div_ceil(256), t as u32, 1), (256, 1, 1), 0, &mut [
            (&self.embedding as *const u64) as *mut c_void,
            (&self.d_ids as *const u64) as *mut c_void,
            (&self.d_ckpts[0] as *const u64) as *mut c_void,
            (&mut h_i as *mut i32) as *mut c_void,
            (&mut t_i as *mut i32) as *mut c_void,
        ])?;

        for li in 0..T_N_LAYERS {
            let src = self.d_ckpts[li];
            let dst = if li + 1 < T_N_LAYERS { self.d_ckpts[li + 1] } else { self.d_h_final_in };
            self.forward_layer(li, t, src, dst, seed, drop_p, true)?;
        }
        self.rmsnorm_fwd(t, self.d_h_final_in, self.final_norm, self.d_h_final_bf16, self.d_inv_rms_final)?;

        let grad_scale = if train_mode { loss_scale / (n_valid as f32) } else { 0.0 };
        if train_mode {
            self.ctx.zero_async(self.d_dh_branch, t * T_H * 4)?;
        }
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
            let mut v_i = T_VOCAB as i32;
            let mut gs = grad_scale;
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
        Ok(((loss_sum / (n_valid as f64)) as f32, n_valid))
    }


    pub fn forward_last_logits(&self, ids: &[i32]) -> Result<Vec<f32>, String> {
        let t = ids.len();
        if t == 0 || t > self.cfg.max_seq_len {
            return Err(format!("invalid len {t}"));
        }
        let id_bytes: Vec<u8> = ids.iter().flat_map(|v| v.to_le_bytes()).collect();
        self.ctx.htod_async(self.d_ids, &id_bytes)?;
        let mut h_i = T_H as i32;
        let mut t_i = t as i32;
        self.ctx.launch(self.k.embd_fwd, ((T_H as u32).div_ceil(256), t as u32, 1), (256, 1, 1), 0, &mut [
            (&self.embedding as *const u64) as *mut c_void,
            (&self.d_ids as *const u64) as *mut c_void,
            (&self.d_ckpts[0] as *const u64) as *mut c_void,
            (&mut h_i as *mut i32) as *mut c_void,
            (&mut t_i as *mut i32) as *mut c_void,
        ])?;
        for li in 0..T_N_LAYERS {
            let src = self.d_ckpts[li];
            let dst = if li + 1 < T_N_LAYERS { self.d_ckpts[li + 1] } else { self.d_h_final_in };
            self.forward_layer(li, t, src, dst, 0, 0.0, true)?;
        }
        self.rmsnorm_fwd(t, self.d_h_final_in, self.final_norm, self.d_h_final_bf16, self.d_inv_rms_final)?;
        let last_h = self.d_h_final_bf16 + ((t - 1) * T_H * 2) as u64;
        self.cublas.gemm_row_major_bf16_to_f32(
            1, T_VOCAB, T_H, last_h, self.embedding, true, self.d_logits_f32, 1.0, 0.0,
        )?;
        let mut out = vec![0u8; T_VOCAB * 4];
        self.ctx.dtoh_sync(&mut out, self.d_logits_f32)?;
        Ok(out.chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect())
    }

}
