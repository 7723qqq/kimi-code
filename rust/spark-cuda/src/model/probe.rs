use std::ffi::c_void;

use super::*;

impl SparkTargetEngine {
    pub fn forward_probe_layer_states(
        &self,
        ids: &[i32],
        pool_start: usize,
        pool_end: usize,
        loras: &[(&LoraAdapter, f32)],
        mut on_layer: impl FnMut(usize, &[f32], &[f32], Option<&[f32]>) -> Result<(), String>,
    ) -> Result<(), String> {
        let m = ids.len();
        if m == 0 || m > MAX_PREFILL_M {
            return Err(format!("invalid probe seq len {m} (max {MAX_PREFILL_M})"));
        }
        let has_lora = loras.iter().any(|(_, s)| s.abs() > 1e-12);
        let p_s = pool_start.min(m - 1);
        let p_e = pool_end.max(p_s + 1).min(m);
        self.clear_kv()?;
        let m_bytes = m * 4;
        if !self.h_io.is_null() {
            let slot = self.h_prefill_slot.get();
            self.h_prefill_slot.set((slot + 1) & (H_PREFILL_SLOTS - 1));
            unsafe {
                let dst = self.h_io.add(H_OFF_PREFILL_IDS + slot * MAX_PREFILL_M * 4);
                std::ptr::copy_nonoverlapping(ids.as_ptr().cast::<u8>(), dst, m_bytes);
                self.ctx.htod_async_raw(self.d_p_ids, dst, m_bytes)?;
            }
        } else {
            let id_bytes: Vec<u8> = ids.iter().flat_map(|x| x.to_le_bytes()).collect();
            self.ctx.htod_async(self.d_p_ids, &id_bytes)?;
        }
        let mut h_i = H as i32;
        let mut ffn_i = FFN as i32;
        let mut nh_i = N_HEADS as i32;
        let mut m_i = m as i32;
        let mut eps = EPS;
        let mut win_i = SLIDING_WINDOW as i32;
        let null_u64: u64 = 0;

        self.ctx.launch(
            self.k.embd_lookup_bf16,
            ((H as u32).div_ceil(256), m as u32, 1),
            (256, 1, 1),
            0,
            &mut [
                (&self.token_embd as *const u64) as *mut c_void,
                (&self.d_p_ids as *const u64) as *mut c_void,
                (&self.d_p_x as *const u64) as *mut c_void,
                (&mut h_i as *mut i32) as *mut c_void,
                (&mut m_i as *mut i32) as *mut c_void,
            ],
        )?;

        let mut x_buf = vec![0u8; m * H * 4];
        let mut last_vec = vec![0f32; H];
        let mut pool_vec = vec![0f32; H];
        let mut logits_b = vec![0u8; VOCAB * 4];
        let mut logits_f = vec![0f32; VOCAB];
        let read_state_and_lens = |tap_idx: usize, compute_lens: bool, x_buf: &mut [u8], last_vec: &mut [f32], pool_vec: &mut [f32], logits_b: &mut [u8], logits_f: &mut [f32], cb: &mut dyn FnMut(usize, &[f32], &[f32], Option<&[f32]>) -> Result<(), String>| -> Result<(), String> {
            self.ctx.dtoh_sync(x_buf, self.d_p_x)?;
            let last_off = (m - 1) * H * 4;
            for d in 0..H {
                last_vec[d] = f32::from_le_bytes(x_buf[last_off + d * 4..last_off + d * 4 + 4].try_into().unwrap());
                pool_vec[d] = 0.0;
            }
            let cnt = (p_e - p_s) as f32;
            for t in p_s..p_e {
                let off = t * H * 4;
                for d in 0..H {
                    pool_vec[d] += f32::from_le_bytes(x_buf[off + d * 4..off + d * 4 + 4].try_into().unwrap());
                }
            }
            let inv_cnt = 1.0 / cnt.max(1.0);
            for v in pool_vec.iter_mut() {
                *v *= inv_cnt;
            }
            let lens_opt = if compute_lens {
                let last_x = self.d_p_x + last_off as u64;
                let mut h_c = H as i32;
                let mut one_c = 1i32;
                let mut eps_c = EPS;
                self.ctx.launch(
                    self.k.res_add_rmsnorm_quant_q8_1,
                    (1, 1, 1),
                    (256, 1, 1),
                    0,
                    &mut [
                        (&last_x as *const u64) as *mut c_void,
                        (&null_u64 as *const u64) as *mut c_void,
                        (&self.output_norm as *const u64) as *mut c_void,
                        (&null_u64 as *const u64) as *mut c_void,
                        (&self.d_xq8 as *const u64) as *mut c_void,
                        (&mut h_c as *mut i32) as *mut c_void,
                        (&mut one_c as *mut i32) as *mut c_void,
                        (&mut eps_c as *mut f32) as *mut c_void,
                    ],
                )?;
                self.launch_gemm(&self.output_weight, self.d_xq8, self.d_logits, 1)?;
                self.ctx.dtoh_sync(logits_b, self.d_logits)?;
                for j in 0..VOCAB {
                    logits_f[j] = f32::from_le_bytes(logits_b[j * 4..j * 4 + 4].try_into().unwrap());
                }
                Some(logits_f as &[f32])
            } else {
                None
            };
            cb(tap_idx, last_vec, pool_vec, lens_opt)
        };

        let mut prev_res: u64 = 0;
        for (li, lw) in self.layers.iter().enumerate() {
            self.ctx.launch(
                self.k.res_add_rmsnorm_quant_q8_1,
                (m as u32, 1, 1),
                (256, 1, 1),
                0,
                &mut [
                    (&self.d_p_x as *const u64) as *mut c_void,
                    (&prev_res as *const u64) as *mut c_void,
                    (&lw.attn_norm as *const u64) as *mut c_void,
                    (&self.d_p_ao as *const u64) as *mut c_void,
                    (&self.d_p_xq8 as *const u64) as *mut c_void,
                    (&mut h_i as *mut i32) as *mut c_void,
                    (&mut m_i as *mut i32) as *mut c_void,
                    (&mut eps as *mut f32) as *mut c_void,
                ],
            )?;
            let do_lens = li == 0 || li % 2 == 0 || li >= N_LAYERS - 4;
            read_state_and_lens(li, do_lens, &mut x_buf, &mut last_vec, &mut pool_vec, &mut logits_b, &mut logits_f, &mut on_layer)?;

            self.launch_gemm_batch(&lw.attn_qkv, self.d_p_xq8, self.d_p_qkv, m)?;
            if has_lora {
                for &(adapter, user_scale) in loras {
                    if let Some(proj) = adapter.layers[li].attn_qkv.as_ref() {
                        let sc = adapter.effective_scale(user_scale, proj.rank);
                        self.apply_lora_proj_buf(proj, self.d_p_ao, false, self.d_p_lora_tmp, self.d_p_qkv, m, sc)?;
                    }
                }
            }
            if lw.attn_gate.ggml_type == GgmlType::BF16 {
                self.ctx.launch(
                    self.k.gate_proj_sigmoid_bf16,
                    (4, m as u32, 1),
                    (128, 1, 1),
                    0,
                    &mut [
                        (&lw.attn_gate.ptr as *const u64) as *mut c_void,
                        (&self.d_p_ao as *const u64) as *mut c_void,
                        (&self.d_p_gate as *const u64) as *mut c_void,
                        (&mut h_i as *mut i32) as *mut c_void,
                        (&mut nh_i as *mut i32) as *mut c_void,
                        (&mut m_i as *mut i32) as *mut c_void,
                    ],
                )?;
            } else {
                self.launch_gemm_batch(&lw.attn_gate, self.d_p_xq8, self.d_p_gate, m)?;
                let mut gate_n = (m * N_HEADS) as i32;
                self.ctx.launch(
                    self.k.sigmoid_inplace_f32,
                    ((gate_n as u32).div_ceil(128), 1, 1),
                    (128, 1, 1),
                    0,
                    &mut [
                        (&self.d_p_gate as *const u64) as *mut c_void,
                        (&mut gate_n as *mut i32) as *mut c_void,
                    ],
                )?;
            }
            let mut cap_i = lw.cache_cap as i32;
            let mut sl_i = if lw.is_sliding { 1i32 } else { 0i32 };
            let mut rdim_i = lw.rope_dim;
            let mut rtheta = lw.rope_theta;
            self.ctx.launch(
                self.k.rope_kv_write_f16,
                (20, m as u32, 1),
                (256, 1, 1),
                0,
                &mut [
                    (&self.d_p_qkv as *const u64) as *mut c_void,
                    (&lw.k_cache as *const u64) as *mut c_void,
                    (&lw.v_cache as *const u64) as *mut c_void,
                    (&self.d_pos as *const u64) as *mut c_void,
                    (&mut m_i as *mut i32) as *mut c_void,
                    (&mut cap_i as *mut i32) as *mut c_void,
                    (&mut sl_i as *mut i32) as *mut c_void,
                    (&mut rdim_i as *mut i32) as *mut c_void,
                    (&mut rtheta as *mut f32) as *mut c_void,
                ],
            )?;
            self.ctx.launch(
                self.k.attn_gqa_gated_quant_q8_1,
                (4, m as u32, 1),
                (128, 1, 1),
                0,
                &mut [
                    (&self.d_p_qkv as *const u64) as *mut c_void,
                    (&lw.k_cache as *const u64) as *mut c_void,
                    (&lw.v_cache as *const u64) as *mut c_void,
                    (&self.d_p_gate as *const u64) as *mut c_void,
                    (&self.d_p_ao_q8 as *const u64) as *mut c_void,
                    (&self.d_pos as *const u64) as *mut c_void,
                    (&mut m_i as *mut i32) as *mut c_void,
                    (&mut cap_i as *mut i32) as *mut c_void,
                    (&mut sl_i as *mut i32) as *mut c_void,
                    (&mut win_i as *mut i32) as *mut c_void,
                ],
            )?;
            self.launch_gemm_batch(&lw.attn_out, self.d_p_ao_q8, self.d_p_ao, m)?;
            if has_lora {
                for &(adapter, user_scale) in loras {
                    if let Some(proj) = adapter.layers[li].attn_output.as_ref() {
                        let sc = adapter.effective_scale(user_scale, proj.rank);
                        self.apply_lora_proj_buf(proj, self.d_p_ao_q8, true, self.d_p_lora_tmp, self.d_p_ao, m, sc)?;
                    }
                }
            }
            let ffn_norm_out = if has_lora { self.d_p_norm } else { null_u64 };
            self.ctx.launch(
                self.k.res_add_rmsnorm_quant_q8_1,
                (m as u32, 1, 1),
                (256, 1, 1),
                0,
                &mut [
                    (&self.d_p_x as *const u64) as *mut c_void,
                    (&self.d_p_ao as *const u64) as *mut c_void,
                    (&lw.ffn_norm as *const u64) as *mut c_void,
                    (&ffn_norm_out as *const u64) as *mut c_void,
                    (&self.d_p_xq8 as *const u64) as *mut c_void,
                    (&mut h_i as *mut i32) as *mut c_void,
                    (&mut m_i as *mut i32) as *mut c_void,
                    (&mut eps as *mut f32) as *mut c_void,
                ],
            )?;
            self.launch_gemm_batch(&lw.ffn_gate, self.d_p_xq8, self.d_p_fg, m)?;
            if has_lora {
                for &(adapter, user_scale) in loras {
                    if let Some(proj) = adapter.layers[li].ffn_gate.as_ref() {
                        let sc = adapter.effective_scale(user_scale, proj.rank);
                        self.apply_lora_proj_buf(proj, self.d_p_norm, false, self.d_p_lora_tmp, self.d_p_fg, m, sc)?;
                    }
                }
            }
            self.launch_gemm_batch(&lw.ffn_up, self.d_p_xq8, self.d_p_fu, m)?;
            if has_lora {
                for &(adapter, user_scale) in loras {
                    if let Some(proj) = adapter.layers[li].ffn_up.as_ref() {
                        let sc = adapter.effective_scale(user_scale, proj.rank);
                        self.apply_lora_proj_buf(proj, self.d_p_norm, false, self.d_p_lora_tmp, self.d_p_fu, m, sc)?;
                    }
                }
            }
            self.ctx.launch(
                self.k.geglu_tanh_quant_q8_1,
                ((((m * (FFN / 32)) as u32) + 3) / 4, 1, 1),
                (128, 1, 1),
                0,
                &mut [
                    (&self.d_p_fg as *const u64) as *mut c_void,
                    (&self.d_p_fu as *const u64) as *mut c_void,
                    (&self.d_p_fq8 as *const u64) as *mut c_void,
                    (&mut ffn_i as *mut i32) as *mut c_void,
                    (&mut m_i as *mut i32) as *mut c_void,
                ],
            )?;
            self.launch_gemm_batch(&lw.ffn_down, self.d_p_fq8, self.d_p_fd, m)?;
            if has_lora {
                for &(adapter, user_scale) in loras {
                    if let Some(proj) = adapter.layers[li].ffn_down.as_ref() {
                        let sc = adapter.effective_scale(user_scale, proj.rank);
                        self.apply_lora_proj_buf(proj, self.d_p_fq8, true, self.d_p_lora_tmp, self.d_p_fd, m, sc)?;
                    }
                }
            }
            prev_res = self.d_p_fd;
        }
        self.ctx.launch(
            self.k.res_add_rmsnorm_quant_q8_1,
            (m as u32, 1, 1),
            (256, 1, 1),
            0,
            &mut [
                (&self.d_p_x as *const u64) as *mut c_void,
                (&prev_res as *const u64) as *mut c_void,
                (&self.output_norm as *const u64) as *mut c_void,
                (&null_u64 as *const u64) as *mut c_void,
                (&self.d_p_xq8 as *const u64) as *mut c_void,
                (&mut h_i as *mut i32) as *mut c_void,
                (&mut m_i as *mut i32) as *mut c_void,
                (&mut eps as *mut f32) as *mut c_void,
            ],
        )?;
        read_state_and_lens(N_LAYERS, true, &mut x_buf, &mut last_vec, &mut pool_vec, &mut logits_b, &mut logits_f, &mut on_layer)
    }

}
