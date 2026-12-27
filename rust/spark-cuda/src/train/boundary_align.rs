use super::*;

impl SparkLoraTrainer {
    pub fn forward_boundary_states(
        &self,
        ids: &[i32],
        pool_start: usize,
        pool_end: usize,
        in_tap: usize,
        out_tap: usize,
        apply_lora: bool,
    ) -> Result<(Vec<f32>, Vec<f32>, Vec<f32>, Vec<f32>), String> {
        let t = ids.len();
        if t < 2 || t > self.cfg.max_seq_len {
            return Err(format!("invalid boundary sample len t={t}"));
        }
        if in_tap >= T_N_LAYERS || out_tap >= T_N_LAYERS || in_tap >= out_tap {
            return Err(format!("invalid boundary taps in={in_tap} out={out_tap}"));
        }
        self.embed_tokens(ids)?;
        for li in 0..out_tap {
            let src = self.d_ckpts[li];
            let dst = self.d_ckpts[li + 1];
            self.forward_layer(li, t, src, dst, 0, 0.0, apply_lora)?;
        }
        let read_pair = |tap: usize| -> Result<(Vec<f32>, Vec<f32>), String> {
            let mut buf = vec![0u8; t * T_H * 4];
            self.ctx.dtoh_sync(&mut buf, self.d_ckpts[tap])?;
            let p_s = pool_start.min(t - 1);
            let p_e = pool_end.max(p_s + 1).min(t);
            let mut last = vec![0f32; T_H];
            let mut pool = vec![0f32; T_H];
            let lo = (t - 1) * T_H * 4;
            for d in 0..T_H {
                last[d] = f32::from_le_bytes(buf[lo + d * 4..lo + d * 4 + 4].try_into().unwrap());
            }
            for pos in p_s..p_e {
                let off = pos * T_H * 4;
                for d in 0..T_H {
                    pool[d] += f32::from_le_bytes(buf[off + d * 4..off + d * 4 + 4].try_into().unwrap());
                }
            }
            let inv = 1.0 / (p_e - p_s) as f32;
            for v in &mut pool {
                *v *= inv;
            }
            Ok((last, pool))
        };
        let (in_l, in_p) = read_pair(in_tap)?;
        let (out_l, out_p) = read_pair(out_tap)?;
        Ok((in_l, in_p, out_l, out_p))
    }

    #[allow(clippy::too_many_arguments)]
    pub fn forward_backward_boundary_align(
        &self,
        ids: &[i32],
        pool_start: usize,
        pool_end: usize,
        in_tap: usize,
        out_tap: usize,
        target_in_last: &[f32],
        target_in_pool: &[f32],
        target_out_last: &[f32],
        target_out_pool: &[f32],
        w_last: f32,
        w_pool: f32,
        loss_scale: f32,
        train_mode: bool,
        seed: u64,
    ) -> Result<(f32, f32, f32, f32), String> {
        let t = ids.len();
        if t < 2 || t > self.cfg.max_seq_len {
            return Err(format!("invalid align sample len t={t}"));
        }
        let drop_p = if train_mode { self.cfg.dropout } else { 0.0 };
        self.embed_tokens(ids)?;
        for li in 0..out_tap {
            let src = self.d_ckpts[li];
            let dst = self.d_ckpts[li + 1];
            self.forward_layer(li, t, src, dst, seed, drop_p, true)?;
        }
        let cos_loss_and_grad = |tap: usize, tgt_last: &[f32], tgt_pool: &[f32]| -> Result<(f32, f32, Vec<f32>, Vec<f32>), String> {
            let mut buf = vec![0u8; t * T_H * 4];
            self.ctx.dtoh_sync(&mut buf, self.d_ckpts[tap])?;
            let p_s = pool_start.min(t - 1);
            let p_e = pool_end.max(p_s + 1).min(t);
            let lo = (t - 1) * T_H * 4;
            let mut last = vec![0f32; T_H];
            let mut pool = vec![0f32; T_H];
            for d in 0..T_H {
                last[d] = f32::from_le_bytes(buf[lo + d * 4..lo + d * 4 + 4].try_into().unwrap());
            }
            for pos in p_s..p_e {
                let off = pos * T_H * 4;
                for d in 0..T_H {
                    pool[d] += f32::from_le_bytes(buf[off + d * 4..off + d * 4 + 4].try_into().unwrap());
                }
            }
            let inv = 1.0 / (p_e - p_s) as f32;
            for v in &mut pool {
                *v *= inv;
            }
            let one_cos = |h: &[f32], tgt: &[f32], wt: f32| -> (f32, Vec<f32>) {
                let mut hn2 = 0f64;
                let mut tn2 = 0f64;
                let mut dot = 0f64;
                for d in 0..T_H {
                    let hv = h[d] as f64;
                    let tv = tgt[d] as f64;
                    hn2 += hv * hv;
                    tn2 += tv * tv;
                    dot += hv * tv;
                }
                let hn = hn2.sqrt().max(1e-8);
                let tn = tn2.sqrt().max(1e-8);
                let cos = (dot / (hn * tn)).clamp(-1.0, 1.0);
                let loss = (1.0 - cos) as f32;
                let mut g = vec![0f32; T_H];
                if wt > 0.0 && train_mode {
                    let scale = -(wt as f64) * (loss_scale as f64) / hn;
                    let inv_tn = 1.0 / tn;
                    let inv_hn = 1.0 / hn;
                    for d in 0..T_H {
                        let t_hat = (tgt[d] as f64) * inv_tn;
                        let h_hat = (h[d] as f64) * inv_hn;
                        g[d] = (scale * (t_hat - cos * h_hat)) as f32;
                    }
                }
                (loss, g)
            };
            let (l_last, g_last) = one_cos(&last, tgt_last, w_last);
            let (l_pool, g_pool) = one_cos(&pool, tgt_pool, w_pool);
            Ok((l_last, l_pool, g_last, g_pool))
        };
        let (in_ll, in_lp, g_in_l, g_in_p) = cos_loss_and_grad(in_tap, target_in_last, target_in_pool)?;
        let (out_ll, out_lp, g_out_l, g_out_p) = cos_loss_and_grad(out_tap, target_out_last, target_out_pool)?;
        if train_mode {
            let p_s = pool_start.min(t - 1);
            let p_e = pool_end.max(p_s + 1).min(t);
            let inv = 1.0 / (p_e - p_s) as f32;
            let upload_grad = |g_last: &[f32], g_pool: &[f32], add: bool| -> Result<(), String> {
                let mut grad_all = vec![0f32; t * T_H];
                for pos in p_s..p_e {
                    let off = pos * T_H;
                    for d in 0..T_H {
                        grad_all[off + d] += g_pool[d] * inv;
                    }
                }
                let lo = (t - 1) * T_H;
                for d in 0..T_H {
                    grad_all[lo + d] += g_last[d];
                }
                let bytes: Vec<u8> = grad_all.iter().flat_map(|v| v.to_le_bytes()).collect();
                if add {
                    self.ctx.htod_async(self.d_lora_delta_f32, &bytes)?;
                    self.add_f32_to_f32(self.d_lora_delta_f32, self.d_dh, t * T_H)
                } else {
                    self.ctx.htod_async(self.d_dh, &bytes)
                }
            };
            upload_grad(&g_out_l, &g_out_p, false)?;
            for li in (in_tap..out_tap).rev() {
                self.backward_layer(li, t, seed, drop_p)?;
            }
            upload_grad(&g_in_l, &g_in_p, true)?;
            for li in (0..in_tap).rev() {
                self.backward_layer(li, t, seed, drop_p)?;
            }
            self.ctx.sync()?;
        }
        Ok((in_ll, in_lp, out_ll, out_lp))
    }

}
