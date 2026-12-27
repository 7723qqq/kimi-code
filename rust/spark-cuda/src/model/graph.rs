use std::ffi::c_void;

use super::*;

impl SparkTargetEngine {
    pub fn forward_graph_body(&self, m: usize, capture_dspark: bool, compute_logits: bool) -> Result<(), String> {
        self.forward_graph_body_with_loras(m, capture_dspark, compute_logits, &[])
    }

    pub fn forward_graph_body_with_loras(
        &self,
        m: usize,
        capture_dspark: bool,
        compute_logits: bool,
        loras: &[(&LoraAdapter, f32)],
    ) -> Result<(), String> {
        self.forward_graph_body_modular(m, capture_dspark, compute_logits, loras, None)
    }

    pub fn forward_graph_body_modular(
        &self,
        m: usize,
        capture_dspark: bool,
        compute_logits: bool,
        loras: &[(&LoraAdapter, f32)],
        active_vocab: Option<(CuDevicePtr, usize)>,
    ) -> Result<(), String> {
        if self.nv.is_some() {
            if loras.iter().any(|(_, s)| s.abs() > 1e-12) || active_vocab.is_some() {
                return Err("LoRA and active_vocab are not supported on the opt-in NVFP4 backend".to_string());
            }
            return self.forward_nv_graph_body(m, capture_dspark, compute_logits);
        }
        let has_lora = loras.iter().any(|(_, s)| s.abs() > 1e-12);
        let mut h_i = H as i32;
        let mut ffn_i = FFN as i32;
        let mut nh_i = N_HEADS as i32;
        let mut m_i = m as i32;
        let mut eps = EPS;
        let _mh_i = (m * H) as i32;
        let mut win_i = SLIDING_WINDOW as i32;

        let null_u64: u64 = 0;
        let mut prev_res: u64 = 0;
        // Caller already placed embeddings into d_x
        for (li, lw) in self.layers.iter().enumerate() {
            // Fused previous FFN residual + this layer's attn RMSNorm + Q8_1!
            self.ctx.launch(
                self.k.res_add_rmsnorm_quant_q8_1,
                (m as u32, 1, 1),
                (256, 1, 1),
                0,
                &mut [
                    (&self.d_x as *const u64) as *mut c_void,
                    (&prev_res as *const u64) as *mut c_void,
                    (&lw.attn_norm as *const u64) as *mut c_void,
                    (&self.d_ao as *const u64) as *mut c_void,
                    (&self.d_xq8 as *const u64) as *mut c_void,
                    (&mut h_i as *mut i32) as *mut c_void,
                    (&mut m_i as *mut i32) as *mut c_void,
                    (&mut eps as *mut f32) as *mut c_void,
                ],
            )?;
            if capture_dspark {
                if let Some(slot) = TARGET_DSPARK_LAYERS.iter().position(|&x| x == li) {
                    let mut slot_i = slot as i32;
                    self.ctx.launch(
                        self.k.copy_layer_inp,
                        ((H as u32).div_ceil(256), m as u32, 1),
                        (256, 1, 1),
                        0,
                        &mut [
                            (&self.d_x as *const u64) as *mut c_void,
                            (&self.d_layer_inp as *const u64) as *mut c_void,
                            (&mut h_i as *mut i32) as *mut c_void,
                            (&mut m_i as *mut i32) as *mut c_void,
                            (&mut slot_i as *mut i32) as *mut c_void,
                        ],
                    )?;
                }
            }
            // QKV [M, 6144] + tiny gate [M, 16]
            self.launch_gemm(&lw.attn_qkv, self.d_xq8, self.d_qkv, m)?;
            if has_lora {
                for &(adapter, user_scale) in loras {
                    if let Some(proj) = adapter.layers[li].attn_qkv.as_ref() {
                        let sc = adapter.effective_scale(user_scale, proj.rank);
                        let route = if li < LANG_EARLY_END { adapter.route_early_id } else { 0 };
                        self.apply_lora_proj_buf_routed(proj, self.d_ao, false, self.d_lora_tmp, self.d_qkv, m, sc, self.d_tok_lang, route)?;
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
                        (&self.d_ao as *const u64) as *mut c_void,
                        (&self.d_gate as *const u64) as *mut c_void,
                        (&mut h_i as *mut i32) as *mut c_void,
                        (&mut nh_i as *mut i32) as *mut c_void,
                        (&mut m_i as *mut i32) as *mut c_void,
                    ],
                )?;
            } else {
                self.launch_gemm(&lw.attn_gate, self.d_xq8, self.d_gate, m)?;
                let mut gate_n = (m * N_HEADS) as i32;
                self.ctx.launch(
                    self.k.sigmoid_inplace_f32,
                    ((gate_n as u32).div_ceil(128), 1, 1),
                    (128, 1, 1),
                    0,
                    &mut [
                        (&self.d_gate as *const u64) as *mut c_void,
                        (&mut gate_n as *mut i32) as *mut c_void,
                    ],
                )?;
            }
            // Partial RoPE + KV write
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
                    (&self.d_qkv as *const u64) as *mut c_void,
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
            // Split-K FlashDecoding GQA (8 splits x 16 heads x M CTAs — saturates ALL 66 SMs!)
            let mut stride_i = QKV_DIM as i32;
            let mut causal_i = 1i32;
            self.ctx.launch(
                self.k.attn_splitk_part,
                (N_HEADS as u32, 8, m as u32),
                (32, 1, 1),
                0,
                &mut [
                    (&self.d_qkv as *const u64) as *mut c_void,
                    (&lw.k_cache as *const u64) as *mut c_void,
                    (&lw.v_cache as *const u64) as *mut c_void,
                    (&self.d_attn_pacc as *const u64) as *mut c_void,
                    (&self.d_attn_pm as *const u64) as *mut c_void,
                    (&self.d_attn_pl as *const u64) as *mut c_void,
                    (&self.d_pos as *const u64) as *mut c_void,
                    (&mut m_i as *mut i32) as *mut c_void,
                    (&mut cap_i as *mut i32) as *mut c_void,
                    (&mut sl_i as *mut i32) as *mut c_void,
                    (&mut win_i as *mut i32) as *mut c_void,
                    (&mut stride_i as *mut i32) as *mut c_void,
                    (&mut causal_i as *mut i32) as *mut c_void,
                ],
            )?;
            self.ctx.launch(
                self.k.attn_splitk_merge,
                (N_HEADS as u32, m as u32, 1),
                (32, 1, 1),
                0,
                &mut [
                    (&self.d_attn_pacc as *const u64) as *mut c_void,
                    (&self.d_attn_pm as *const u64) as *mut c_void,
                    (&self.d_attn_pl as *const u64) as *mut c_void,
                    (&self.d_gate as *const u64) as *mut c_void,
                    (&self.d_ao_q8 as *const u64) as *mut c_void,
                    (&mut m_i as *mut i32) as *mut c_void,
                ],
            )?;
            // Out proj -> fused attn residual + FFN RMSNorm + Q8_1!
            self.launch_gemm(&lw.attn_out, self.d_ao_q8, self.d_ao, m)?;
            if has_lora {
                for &(adapter, user_scale) in loras {
                    if let Some(proj) = adapter.layers[li].attn_output.as_ref() {
                        let sc = adapter.effective_scale(user_scale, proj.rank);
                        let route = if li < LANG_EARLY_END { adapter.route_early_id } else { 0 };
                        self.apply_lora_proj_buf_routed(proj, self.d_ao_q8, true, self.d_lora_tmp, self.d_ao, m, sc, self.d_tok_lang, route)?;
                    }
                }
            }
            let ffn_norm_out = if has_lora { self.d_norm_f32 } else { null_u64 };
            self.ctx.launch(
                self.k.res_add_rmsnorm_quant_q8_1,
                (m as u32, 1, 1),
                (256, 1, 1),
                0,
                &mut [
                    (&self.d_x as *const u64) as *mut c_void,
                    (&self.d_ao as *const u64) as *mut c_void,
                    (&lw.ffn_norm as *const u64) as *mut c_void,
                    (&ffn_norm_out as *const u64) as *mut c_void,
                    (&self.d_xq8 as *const u64) as *mut c_void,
                    (&mut h_i as *mut i32) as *mut c_void,
                    (&mut m_i as *mut i32) as *mut c_void,
                    (&mut eps as *mut f32) as *mut c_void,
                ],
            )?;
            if m == 1 && !has_lora {
                // Fused FFN gate + up + exact GELU + Q8_1 (wins on M=1 -> 153.55 t/s!)
                self.ctx.launch(
                    self.k.fused_ffn_q4k_m1,
                    ((FFN / 32) as u32, 1, 1),
                    (256, 1, 1),
                    0,
                    &mut [
                        (&lw.ffn_gate.ptr as *const u64) as *mut c_void,
                        (&lw.ffn_up.ptr as *const u64) as *mut c_void,
                        (&self.d_xq8 as *const u64) as *mut c_void,
                        (&self.d_fq8 as *const u64) as *mut c_void,
                        (&mut ffn_i as *mut i32) as *mut c_void,
                        (&mut h_i as *mut i32) as *mut c_void,
                        (&mut m_i as *mut i32) as *mut c_void,
                    ],
                )?;
            } else {
                // Unfused FFN wins on M=4/8 and is required for LoRA injection on gate/up!
                self.launch_gemm(&lw.ffn_gate, self.d_xq8, self.d_fg, m)?;
                if has_lora {
                    for &(adapter, user_scale) in loras {
                        if let Some(proj) = adapter.layers[li].ffn_gate.as_ref() {
                            let sc = adapter.effective_scale(user_scale, proj.rank);
                            let route = if li < LANG_EARLY_END { adapter.route_early_id } else { 0 };
                            self.apply_lora_proj_buf_routed(proj, self.d_norm_f32, false, self.d_lora_tmp, self.d_fg, m, sc, self.d_tok_lang, route)?;
                        }
                    }
                }
                self.launch_gemm(&lw.ffn_up, self.d_xq8, self.d_fu, m)?;
                if has_lora {
                    for &(adapter, user_scale) in loras {
                        if let Some(proj) = adapter.layers[li].ffn_up.as_ref() {
                            let sc = adapter.effective_scale(user_scale, proj.rank);
                            let route = if li < LANG_EARLY_END { adapter.route_early_id } else { 0 };
                            self.apply_lora_proj_buf_routed(proj, self.d_norm_f32, false, self.d_lora_tmp, self.d_fu, m, sc, self.d_tok_lang, route)?;
                        }
                    }
                }
                self.ctx.launch(
                    self.k.geglu_tanh_quant_q8_1,
                    ((((m * (FFN / 32)) as u32) + 3) / 4, 1, 1),
                    (128, 1, 1),
                    0,
                    &mut [
                        (&self.d_fg as *const u64) as *mut c_void,
                        (&self.d_fu as *const u64) as *mut c_void,
                        (&self.d_fq8 as *const u64) as *mut c_void,
                        (&mut ffn_i as *mut i32) as *mut c_void,
                        (&mut m_i as *mut i32) as *mut c_void,
                    ],
                )?;
            }
            self.launch_gemm(&lw.ffn_down, self.d_fq8, self.d_fd, m)?;
            if has_lora {
                for &(adapter, user_scale) in loras {
                    if let Some(proj) = adapter.layers[li].ffn_down.as_ref() {
                        let sc = adapter.effective_scale(user_scale, proj.rank);
                        let route = if li < LANG_EARLY_END { adapter.route_early_id } else { 0 };
                        self.apply_lora_proj_buf_routed(proj, self.d_fq8, true, self.d_lora_tmp, self.d_fd, m, sc, self.d_tok_lang, route)?;
                    }
                }
            }
            prev_res = self.d_fd;
        }

        if compute_logits {
            self.ctx.launch(
                self.k.res_add_rmsnorm_quant_q8_1,
                (m as u32, 1, 1),
                (256, 1, 1),
                0,
                &mut [
                    (&self.d_x as *const u64) as *mut c_void,
                    (&prev_res as *const u64) as *mut c_void,
                    (&self.output_norm as *const u64) as *mut c_void,
                    (&null_u64 as *const u64) as *mut c_void,
                    (&self.d_xq8 as *const u64) as *mut c_void,
                    (&mut h_i as *mut i32) as *mut c_void,
                    (&mut m_i as *mut i32) as *mut c_void,
                    (&mut eps as *mut f32) as *mut c_void,
                ],
            )?;
            if let Some((d_active, v_sub)) = active_vocab {
                let mut v_i = v_sub as i32;
                let mut k_i = H as i32;
                let mut nparts_i = 256i32;
                self.ctx.launch(
                    self.k.q80_m8_subset_2t,
                    ((v_sub as u32).div_ceil(4), 1, 1),
                    (128, 1, 1),
                    0,
                    &mut [
                        (&self.output_weight.ptr as *const u64) as *mut c_void,
                        (&self.d_xq8 as *const u64) as *mut c_void,
                        (&d_active as *const u64) as *mut c_void,
                        (&self.d_logits as *const u64) as *mut c_void,
                        (&mut v_i as *mut i32) as *mut c_void,
                        (&mut k_i as *mut i32) as *mut c_void,
                        (&mut m_i as *mut i32) as *mut c_void,
                    ],
                )?;
                self.ctx.launch(
                    self.k.argmax_s1_mapped,
                    (256, m as u32, 1),
                    (256, 1, 1),
                    0,
                    &mut [
                        (&self.d_logits as *const u64) as *mut c_void,
                        (&d_active as *const u64) as *mut c_void,
                        (&self.d_part_val as *const u64) as *mut c_void,
                        (&self.d_part_idx as *const u64) as *mut c_void,
                        (&mut v_i as *mut i32) as *mut c_void,
                        (&mut m_i as *mut i32) as *mut c_void,
                    ],
                )?;
                self.ctx.launch(
                    self.k.argmax_s2,
                    (m as u32, 1, 1),
                    (32, 1, 1),
                    0,
                    &mut [
                        (&self.d_part_val as *const u64) as *mut c_void,
                        (&self.d_part_idx as *const u64) as *mut c_void,
                        (&self.d_out_tok as *const u64) as *mut c_void,
                        (&mut nparts_i as *mut i32) as *mut c_void,
                        (&mut m_i as *mut i32) as *mut c_void,
                    ],
                )?;
            } else {
                self.launch_gemm(&self.output_weight, self.d_xq8, self.d_logits, m)?;
                let mut v_i = VOCAB as i32;
                let mut nparts_i = 256i32;
                self.ctx.launch(
                    self.k.argmax_s1,
                    (256, m as u32, 1),
                    (256, 1, 1),
                    0,
                    &mut [
                        (&self.d_logits as *const u64) as *mut c_void,
                        (&self.d_part_val as *const u64) as *mut c_void,
                        (&self.d_part_idx as *const u64) as *mut c_void,
                        (&mut v_i as *mut i32) as *mut c_void,
                        (&mut m_i as *mut i32) as *mut c_void,
                    ],
                )?;
                self.ctx.launch(
                    self.k.argmax_s2,
                    (m as u32, 1, 1),
                    (32, 1, 1),
                    0,
                    &mut [
                        (&self.d_part_val as *const u64) as *mut c_void,
                        (&self.d_part_idx as *const u64) as *mut c_void,
                        (&self.d_out_tok as *const u64) as *mut c_void,
                        (&mut nparts_i as *mut i32) as *mut c_void,
                        (&mut m_i as *mut i32) as *mut c_void,
                    ],
                )?;
            }
        }
        Ok(())
    }


    pub fn capture_m1_self_loop_graph(&mut self) -> Result<(), String> {
        let mut h_i = H as i32;
        let mut delta = 1i32;
        let exec = self.ctx.capture_graph(|| {
            self.forward_graph_body(1, false, true)?;
            self.ctx.launch(
                self.k.inc_pos,
                (1, 1, 1),
                (1, 1, 1),
                0,
                &mut [
                    (&self.d_pos as *const u64) as *mut c_void,
                    (&mut delta as *mut i32) as *mut c_void,
                ],
            )?;
            if let Some(nv) = &self.nv {
                if nv.embd.mma_qs != 0 {
                    self.ctx.launch(
                        nv.k.copy_embd_next_mma,
                        ((H as u32).div_ceil(256), 1, 1),
                        (256, 1, 1),
                        0,
                        &mut [
                            (&nv.embd.mma_qs as *const u64) as *mut c_void,
                            (&nv.embd.mma_e4 as *const u64) as *mut c_void,
                            (&self.d_out_tok as *const u64) as *mut c_void,
                            (&self.d_x as *const u64) as *mut c_void,
                            (&mut h_i as *mut i32) as *mut c_void,
                            (&nv.embd.g_w as *const f32) as *mut c_void,
                        ],
                    )
                } else {
                    self.ctx.launch(
                        nv.k.copy_embd_next,
                        ((H as u32).div_ceil(256), 1, 1),
                        (256, 1, 1),
                        0,
                        &mut [
                            (&nv.embd.fp4_rm as *const u64) as *mut c_void,
                            (&nv.embd.e4_rm as *const u64) as *mut c_void,
                            (&self.d_out_tok as *const u64) as *mut c_void,
                            (&self.d_x as *const u64) as *mut c_void,
                            (&mut h_i as *mut i32) as *mut c_void,
                            (&nv.embd.g_w as *const f32) as *mut c_void,
                        ],
                    )
                }
            } else {
                self.ctx.launch(
                    self.k.copy_embd_next_bf16,
                    ((H as u32).div_ceil(256), 1, 1),
                    (256, 1, 1),
                    0,
                    &mut [
                        (&self.token_embd as *const u64) as *mut c_void,
                        (&self.d_out_tok as *const u64) as *mut c_void,
                        (&self.d_x as *const u64) as *mut c_void,
                        (&mut h_i as *mut i32) as *mut c_void,
                    ],
                )
            }
        })?;
        self.graph_m1 = Some(exec);
        Ok(())
    }

    pub fn capture_m1_cap_graph(&mut self) -> Result<(), String> {
        let exec = self.ctx.capture_graph(|| {
            self.forward_graph_body(1, true, true)
        })?;
        self.graph_m1_cap = Some(exec);
        Ok(())
    }

    pub fn capture_m2_verify_graph(&mut self) -> Result<(), String> {
        let exec = self.ctx.capture_graph(|| {
            self.forward_graph_body(2, true, true)
        })?;
        self.graph_m2 = Some(exec);
        Ok(())
    }

    pub fn capture_m4_verify_graph(&mut self) -> Result<(), String> {
        let exec = self.ctx.capture_graph(|| {
            self.forward_graph_body(4, true, true)
        })?;
        self.graph_m4 = Some(exec);
        Ok(())
    }

    pub fn capture_m8_verify_graph(&mut self) -> Result<(), String> {
        let exec = self.ctx.capture_graph(|| {
            self.forward_graph_body(8, true, true)
        })?;
        self.graph_m8 = Some(exec);
        Ok(())
    }
}
