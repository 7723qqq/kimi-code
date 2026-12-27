use std::ffi::c_void;

use super::*;

impl SparkTargetEngine {
    pub fn forward_prefill_with_loras(
        &self,
        ids: &[i32],
        pos: i32,
        capture_dspark: bool,
        compute_last_logits: bool,
        loras: &[(&LoraAdapter, f32)],
    ) -> Result<(), String> {
        let m = ids.len();
        if m == 0 || m > MAX_PREFILL_M {
            return Err(format!("invalid prefill batch size {m} (max {MAX_PREFILL_M})"));
        }
        let has_lora = loras.iter().any(|(_, s)| s.abs() > 1e-12);
        if self.nv.is_some() {
            if has_lora {
                return Err("LoRA is not supported on the opt-in NVFP4 backend".to_string());
            }
            return self.forward_nv_prefill(ids, pos, capture_dspark, compute_last_logits);
        }
        self.set_pos(pos)?;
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
            if capture_dspark
                && let Some(slot) = TARGET_DSPARK_LAYERS.iter().position(|&x| x == li)
            {
                let mut slot_i = slot as i32;
                self.ctx.launch(
                    self.k.copy_layer_inp,
                    ((H as u32).div_ceil(256), m as u32, 1),
                    (256, 1, 1),
                    0,
                    &mut [
                        (&self.d_p_x as *const u64) as *mut c_void,
                        (&self.d_p_layer_inp as *const u64) as *mut c_void,
                        (&mut h_i as *mut i32) as *mut c_void,
                        (&mut m_i as *mut i32) as *mut c_void,
                        (&mut slot_i as *mut i32) as *mut c_void,
                    ],
                )?;
            }
            self.launch_gemm_batch(&lw.attn_qkv, self.d_p_xq8, self.d_p_qkv, m)?;
            if has_lora {
                for &(adapter, user_scale) in loras {
                    if let Some(proj) = adapter.layers[li].attn_qkv.as_ref() {
                        let sc = adapter.effective_scale(user_scale, proj.rank);
                        let route = if li < LANG_EARLY_END { adapter.route_early_id } else { 0 };
                        self.apply_lora_proj_buf_routed(
                            proj,
                            self.d_p_ao,
                            false,
                            self.d_p_lora_tmp,
                            self.d_p_qkv,
                            m,
                            sc,
                            self.d_p_tok_lang,
                            route,
                        )?;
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
                        let route = if li < LANG_EARLY_END { adapter.route_early_id } else { 0 };
                        self.apply_lora_proj_buf_routed(
                            proj,
                            self.d_p_ao_q8,
                            true,
                            self.d_p_lora_tmp,
                            self.d_p_ao,
                            m,
                            sc,
                            self.d_p_tok_lang,
                            route,
                        )?;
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
                        let route = if li < LANG_EARLY_END { adapter.route_early_id } else { 0 };
                        self.apply_lora_proj_buf_routed(
                            proj,
                            self.d_p_norm,
                            false,
                            self.d_p_lora_tmp,
                            self.d_p_fg,
                            m,
                            sc,
                            self.d_p_tok_lang,
                            route,
                        )?;
                    }
                }
            }
            self.launch_gemm_batch(&lw.ffn_up, self.d_p_xq8, self.d_p_fu, m)?;
            if has_lora {
                for &(adapter, user_scale) in loras {
                    if let Some(proj) = adapter.layers[li].ffn_up.as_ref() {
                        let sc = adapter.effective_scale(user_scale, proj.rank);
                        let route = if li < LANG_EARLY_END { adapter.route_early_id } else { 0 };
                        self.apply_lora_proj_buf_routed(
                            proj,
                            self.d_p_norm,
                            false,
                            self.d_p_lora_tmp,
                            self.d_p_fu,
                            m,
                            sc,
                            self.d_p_tok_lang,
                            route,
                        )?;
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
                        let route = if li < LANG_EARLY_END { adapter.route_early_id } else { 0 };
                        self.apply_lora_proj_buf_routed(
                            proj,
                            self.d_p_fq8,
                            true,
                            self.d_p_lora_tmp,
                            self.d_p_fd,
                            m,
                            sc,
                            self.d_p_tok_lang,
                            route,
                        )?;
                    }
                }
            }
            prev_res = self.d_p_fd;
        }

        if compute_last_logits {
            let last_x = self.d_p_x + ((m - 1) * H * 4) as u64;
            let last_res = prev_res + ((m - 1) * H * 4) as u64;
            let mut one_i = 1i32;
            self.ctx.launch(
                self.k.res_add_rmsnorm_quant_q8_1,
                (1, 1, 1),
                (256, 1, 1),
                0,
                &mut [
                    (&last_x as *const u64) as *mut c_void,
                    (&last_res as *const u64) as *mut c_void,
                    (&self.output_norm as *const u64) as *mut c_void,
                    (&null_u64 as *const u64) as *mut c_void,
                    (&self.d_xq8 as *const u64) as *mut c_void,
                    (&mut h_i as *mut i32) as *mut c_void,
                    (&mut one_i as *mut i32) as *mut c_void,
                    (&mut eps as *mut f32) as *mut c_void,
                ],
            )?;
            self.launch_gemm(&self.output_weight, self.d_xq8, self.d_logits, 1)?;
            let mut v_i = VOCAB as i32;
            let mut nparts_i = 256i32;
            self.ctx.launch(
                self.k.argmax_s1,
                (256, 1, 1),
                (256, 1, 1),
                0,
                &mut [
                    (&self.d_logits as *const u64) as *mut c_void,
                    (&self.d_part_val as *const u64) as *mut c_void,
                    (&self.d_part_idx as *const u64) as *mut c_void,
                    (&mut v_i as *mut i32) as *mut c_void,
                    (&mut one_i as *mut i32) as *mut c_void,
                ],
            )?;
            self.ctx.launch(
                self.k.argmax_s2,
                (1, 1, 1),
                (32, 1, 1),
                0,
                &mut [
                    (&self.d_part_val as *const u64) as *mut c_void,
                    (&self.d_part_idx as *const u64) as *mut c_void,
                    (&self.d_out_tok as *const u64) as *mut c_void,
                    (&mut nparts_i as *mut i32) as *mut c_void,
                    (&mut one_i as *mut i32) as *mut c_void,
                ],
            )?;
        }
        Ok(())
    }

}
