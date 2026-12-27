use std::ffi::c_void;

use super::*;

impl SparkLoraTrainer {
    pub(super) fn launch_1d(&self, func: CuFunction, n: usize, args: &mut [*mut c_void]) -> Result<(), String> {
        let block = 256u32;
        let grid = (n as u32).div_ceil(block);
        self.ctx.launch(func, (grid, 1, 1), (block, 1, 1), 0, args)
    }

    pub(super) fn cast_f32_to_bf16(&self, src: CuDevicePtr, dst: CuDevicePtr, n: usize) -> Result<(), String> {
        let mut n_u = n;
        self.launch_1d(self.k.f32_to_bf16, n, &mut [
            (&src as *const u64) as *mut c_void,
            (&dst as *const u64) as *mut c_void,
            (&mut n_u as *mut usize) as *mut c_void,
        ])
    }

    pub(super) fn add_bf16_to_f32(&self, src: CuDevicePtr, dst: CuDevicePtr, n: usize) -> Result<(), String> {
        let mut n_u = n;
        self.launch_1d(self.k.add_bf16_to_f32, n, &mut [
            (&src as *const u64) as *mut c_void,
            (&dst as *const u64) as *mut c_void,
            (&mut n_u as *mut usize) as *mut c_void,
        ])
    }

    pub(super) fn add_f32_to_f32(&self, src: CuDevicePtr, dst: CuDevicePtr, n: usize) -> Result<(), String> {
        let mut n_u = n;
        self.launch_1d(self.k.add_f32_to_f32, n, &mut [
            (&src as *const u64) as *mut c_void,
            (&dst as *const u64) as *mut c_void,
            (&mut n_u as *mut usize) as *mut c_void,
        ])
    }

    pub(super) fn add_f32_to_bf16(&self, src: CuDevicePtr, dst: CuDevicePtr, scale: f32, n: usize) -> Result<(), String> {
        let mut sc = scale;
        let mut n_u = n;
        self.launch_1d(self.k.add_f32_to_bf16, n, &mut [
            (&src as *const u64) as *mut c_void,
            (&dst as *const u64) as *mut c_void,
            (&mut sc as *mut f32) as *mut c_void,
            (&mut n_u as *mut usize) as *mut c_void,
        ])
    }

    pub(super) fn linear_lora_fwd(
        &self,
        t: usize,
        x_bf16: CuDevicePtr,
        w_bf16: CuDevicePtr,
        lora: &LoraParam,
        y_bf16: CuDevicePtr,
        seed: u64,
        drop_p: f32,
        apply_lora: bool,
    ) -> Result<(), String> {
        self.cublas.gemm_row_major_bf16_to_bf16(
            t, lora.n_out, lora.k_in, x_bf16, w_bf16, true, y_bf16, 1.0, 0.0,
        )?;
        if !apply_lora {
            return Ok(());
        }
        let x_for_lora = if drop_p > 0.0 {
            let mut n_u = t * lora.k_in;
            let mut dp = drop_p;
            let mut sd = seed ^ lora.proj_id.wrapping_mul(0x517cc1b727220a95);
            self.launch_1d(self.k.lora_dropout_bf16, n_u, &mut [
                (&x_bf16 as *const u64) as *mut c_void,
                (&self.d_x_drop as *const u64) as *mut c_void,
                (&mut n_u as *mut usize) as *mut c_void,
                (&mut dp as *mut f32) as *mut c_void,
                (&mut sd as *mut u64) as *mut c_void,
            ])?;
            self.d_x_drop
        } else {
            x_bf16
        };
        self.cublas.gemm_row_major_bf16_to_f32(
            t, lora.rank, lora.k_in, x_for_lora, lora.a_bf16, true, self.d_lora_tmp_f32, 1.0, 0.0,
        )?;
        self.cublas.gemm_row_major_f32(
            t, lora.n_out, lora.rank, self.d_lora_tmp_f32, false, lora.b_f32, true, self.d_lora_delta_f32, 1.0, 0.0,
        )?;
        self.add_f32_to_bf16(self.d_lora_delta_f32, y_bf16, self.lora_scale, t * lora.n_out)
    }

    pub(super) fn linear_lora_bwd(
        &self,
        t: usize,
        x_bf16: CuDevicePtr,
        w_bf16: CuDevicePtr,
        lora: &LoraParam,
        dy_bf16: CuDevicePtr,
        dx_f32: CuDevicePtr,
        add_dx: bool,
        seed: u64,
        drop_p: f32,
        update_lora: bool,
    ) -> Result<(), String> {
        let beta_dx = if add_dx { 1.0 } else { 0.0 };
        self.cublas.gemm_row_major_bf16_to_f32(
            t, lora.k_in, lora.n_out, dy_bf16, w_bf16, false, dx_f32, 1.0, beta_dx,
        )?;
        let sd = seed ^ lora.proj_id.wrapping_mul(0x517cc1b727220a95);
        let x_for_lora = if drop_p > 0.0 {
            let mut n_u = t * lora.k_in;
            let mut dp = drop_p;
            let mut s_v = sd;
            self.launch_1d(self.k.lora_dropout_bf16, n_u, &mut [
                (&x_bf16 as *const u64) as *mut c_void,
                (&self.d_x_drop as *const u64) as *mut c_void,
                (&mut n_u as *mut usize) as *mut c_void,
                (&mut dp as *mut f32) as *mut c_void,
                (&mut s_v as *mut u64) as *mut c_void,
            ])?;
            self.d_x_drop
        } else {
            x_bf16
        };
        if update_lora {
            self.cublas.gemm_row_major_bf16_to_bf16(
                t, lora.rank, lora.k_in, x_for_lora, lora.a_bf16, true, self.d_lora_tmp_bf16, 1.0, 0.0,
            )?;
            self.cublas.gemm_row_major_at_b_bf16_to_f32(
                lora.n_out, lora.rank, t, dy_bf16, self.d_lora_tmp_bf16, lora.db_f32, self.lora_scale, 1.0,
            )?;
        }
        self.cublas.gemm_row_major_bf16_to_f32(
            t, lora.rank, lora.n_out, dy_bf16, lora.b_bf16, false, self.d_lora_dtmp_f32, self.lora_scale, 0.0,
        )?;
        if update_lora {
            self.cast_f32_to_bf16(self.d_lora_dtmp_f32, self.d_lora_dtmp_bf16, t * lora.rank)?;
            self.cublas.gemm_row_major_at_b_bf16_to_f32(
                lora.rank, lora.k_in, t, self.d_lora_dtmp_bf16, x_for_lora, lora.da_f32, 1.0, 1.0,
            )?;
        }
        self.cublas.gemm_row_major_f32(
            t, lora.k_in, lora.rank, self.d_lora_dtmp_f32, false, lora.a_f32, false, self.d_lora_dx_f32, 1.0, 0.0,
        )?;
        if drop_p > 0.0 {
            let mut n_u = t * lora.k_in;
            let mut dp = drop_p;
            let mut s_v = sd;
            self.launch_1d(self.k.lora_dropout_f32, n_u, &mut [
                (&self.d_lora_dx_f32 as *const u64) as *mut c_void,
                (&mut n_u as *mut usize) as *mut c_void,
                (&mut dp as *mut f32) as *mut c_void,
                (&mut s_v as *mut u64) as *mut c_void,
            ])?;
        }
        self.add_f32_to_f32(self.d_lora_dx_f32, dx_f32, t * lora.k_in)
    }

    pub(super) fn rmsnorm_fwd(&self, t: usize, x: CuDevicePtr, w: CuDevicePtr, y: CuDevicePtr, inv_rms: CuDevicePtr) -> Result<(), String> {
        let mut h_i = T_H as i32;
        let mut t_i = t as i32;
        let mut eps = T_RMS_EPS;
        self.ctx.launch(self.k.rmsnorm_fwd, (t as u32, 1, 1), (256, 1, 1), 0, &mut [
            (&x as *const u64) as *mut c_void,
            (&w as *const u64) as *mut c_void,
            (&y as *const u64) as *mut c_void,
            (&inv_rms as *const u64) as *mut c_void,
            (&mut h_i as *mut i32) as *mut c_void,
            (&mut t_i as *mut i32) as *mut c_void,
            (&mut eps as *mut f32) as *mut c_void,
        ])
    }

    pub(super) fn rmsnorm_bwd(
        &self,
        t: usize,
        dy: CuDevicePtr,
        x: CuDevicePtr,
        w: CuDevicePtr,
        inv_rms: CuDevicePtr,
        dx: CuDevicePtr,
        add_to_dx: bool,
    ) -> Result<(), String> {
        let mut h_i = T_H as i32;
        let mut t_i = t as i32;
        let mut add_i = if add_to_dx { 1i32 } else { 0i32 };
        self.ctx.launch(self.k.rmsnorm_bwd, (t as u32, 1, 1), (256, 1, 1), 0, &mut [
            (&dy as *const u64) as *mut c_void,
            (&x as *const u64) as *mut c_void,
            (&w as *const u64) as *mut c_void,
            (&inv_rms as *const u64) as *mut c_void,
            (&dx as *const u64) as *mut c_void,
            (&mut h_i as *mut i32) as *mut c_void,
            (&mut t_i as *mut i32) as *mut c_void,
            (&mut add_i as *mut i32) as *mut c_void,
        ])
    }

    pub(super) fn forward_layer(
        &self,
        li: usize,
        t: usize,
        x_in_f32: CuDevicePtr,
        x_out_f32: CuDevicePtr,
        seed: u64,
        drop_p: f32,
        apply_lora: bool,
    ) -> Result<(), String> {
        let lw = &self.layers[li];
        let lr = &self.loras[li];
        let win = if lw.is_sliding { T_SLIDING_WINDOW } else { 0 };

        self.rmsnorm_fwd(t, x_in_f32, lw.input_norm, self.d_x_norm, self.d_inv_rms_attn)?;
        self.linear_lora_fwd(t, self.d_x_norm, lw.qkv, &lr.qkv, self.d_qkv, seed, drop_p, apply_lora)?;
        self.cublas.gemm_row_major_bf16_to_f32(
            t, T_N_HEADS, T_H, self.d_x_norm, lw.g_proj, true, self.d_g_f32, 1.0, 0.0,
        )?;
        let mut t_i = t as i32;
        let mut rdim = lw.rope_dim;
        let mut rtheta = lw.rope_theta;
        let mut inv_i = 0i32;
        self.ctx.launch(self.k.rope_qkv, (20, t as u32, 1), ((lw.rope_dim / 2) as u32, 1, 1), 0, &mut [
            (&self.d_qkv as *const u64) as *mut c_void,
            (&mut t_i as *mut i32) as *mut c_void,
            (&mut rdim as *mut i32) as *mut c_void,
            (&mut rtheta as *mut f32) as *mut c_void,
            (&mut inv_i as *mut i32) as *mut c_void,
        ])?;
        let mut win_i = win;
        self.ctx.launch(self.k.flash_fwd, ((t as u32).div_ceil(4), T_N_HEADS as u32, 1), (128, 1, 1), 0, &mut [
            (&self.d_qkv as *const u64) as *mut c_void,
            (&self.d_attn_raw as *const u64) as *mut c_void,
            (&self.d_lse as *const u64) as *mut c_void,
            (&mut t_i as *mut i32) as *mut c_void,
            (&mut win_i as *mut i32) as *mut c_void,
        ])?;
        self.ctx.launch(self.k.attn_gate_fwd, (T_N_HEADS as u32, t as u32, 1), (T_HEAD_DIM as u32, 1, 1), 0, &mut [
            (&self.d_attn_raw as *const u64) as *mut c_void,
            (&self.d_g_f32 as *const u64) as *mut c_void,
            (&self.d_attn_gated as *const u64) as *mut c_void,
            (&mut t_i as *mut i32) as *mut c_void,
        ])?;
        self.linear_lora_fwd(t, self.d_attn_gated, lw.out_proj, &lr.out, self.d_proj_h, seed, drop_p, apply_lora)?;
        self.ctx.dtod_async(self.d_h_mid, x_in_f32, t * T_H * 4)?;
        self.add_bf16_to_f32(self.d_proj_h, self.d_h_mid, t * T_H)?;

        self.rmsnorm_fwd(t, self.d_h_mid, lw.post_attn_norm, self.d_ffn_norm, self.d_inv_rms_ffn)?;
        self.linear_lora_fwd(t, self.d_ffn_norm, lw.gate_proj, &lr.gate, self.d_fg, seed, drop_p, apply_lora)?;
        self.linear_lora_fwd(t, self.d_ffn_norm, lw.up_proj, &lr.up, self.d_fu, seed, drop_p, apply_lora)?;
        let mut nf = t * T_FFN;
        self.launch_1d(self.k.geglu_fwd, nf, &mut [
            (&self.d_fg as *const u64) as *mut c_void,
            (&self.d_fu as *const u64) as *mut c_void,
            (&self.d_fact as *const u64) as *mut c_void,
            (&mut nf as *mut usize) as *mut c_void,
        ])?;
        self.linear_lora_fwd(t, self.d_fact, lw.down_proj, &lr.down, self.d_proj_h, seed, drop_p, apply_lora)?;
        self.ctx.dtod_async(x_out_f32, self.d_h_mid, t * T_H * 4)?;
        self.add_bf16_to_f32(self.d_proj_h, x_out_f32, t * T_H)
    }

    pub(super) fn backward_layer(&self, li: usize, t: usize, seed: u64, drop_p: f32) -> Result<(), String> {
        let lw = &self.layers[li];
        let lr = &self.loras[li];
        let win = if lw.is_sliding { T_SLIDING_WINDOW } else { 0 };
        let x_in_f32 = self.d_ckpts[li];
        let upd = self.layer_active[li];

        self.forward_layer(li, t, x_in_f32, self.d_lora_dx_f32, seed, drop_p, true)?;

        self.cast_f32_to_bf16(self.d_dh, self.d_proj_h, t * T_H)?;
        self.linear_lora_bwd(t, self.d_fact, lw.down_proj, &lr.down, self.d_proj_h, self.d_lora_delta_f32, false, seed, drop_p, upd)?;
        self.cast_f32_to_bf16(self.d_lora_delta_f32, self.d_d_fact, t * T_FFN)?;

        let mut nf = t * T_FFN;
        self.launch_1d(self.k.geglu_bwd, nf, &mut [
            (&self.d_d_fact as *const u64) as *mut c_void,
            (&self.d_fg as *const u64) as *mut c_void,
            (&self.d_fu as *const u64) as *mut c_void,
            (&self.d_d_fg as *const u64) as *mut c_void,
            (&self.d_d_fu as *const u64) as *mut c_void,
            (&mut nf as *mut usize) as *mut c_void,
        ])?;

        self.linear_lora_bwd(t, self.d_ffn_norm, lw.gate_proj, &lr.gate, self.d_d_fg, self.d_dh_branch, false, seed, drop_p, upd)?;
        self.linear_lora_bwd(t, self.d_ffn_norm, lw.up_proj, &lr.up, self.d_d_fu, self.d_dh_branch, true, seed, drop_p, upd)?;

        self.rmsnorm_bwd(t, self.d_dh_branch, self.d_h_mid, lw.post_attn_norm, self.d_inv_rms_ffn, self.d_dh, true)?;

        self.cast_f32_to_bf16(self.d_dh, self.d_proj_h, t * T_H)?;
        self.linear_lora_bwd(t, self.d_attn_gated, lw.out_proj, &lr.out, self.d_proj_h, self.d_lora_delta_f32, false, seed, drop_p, upd)?;
        self.cast_f32_to_bf16(self.d_lora_delta_f32, self.d_d_attn_gated, t * T_Q_DIM)?;

        let mut t_i = t as i32;
        self.ctx.launch(self.k.attn_gate_bwd, (T_N_HEADS as u32, t as u32, 1), (T_HEAD_DIM as u32, 1, 1), 0, &mut [
            (&self.d_d_attn_gated as *const u64) as *mut c_void,
            (&self.d_attn_raw as *const u64) as *mut c_void,
            (&self.d_g_f32 as *const u64) as *mut c_void,
            (&self.d_d_attn_raw as *const u64) as *mut c_void,
            (&self.d_dg_f32 as *const u64) as *mut c_void,
            (&mut t_i as *mut i32) as *mut c_void,
        ])?;

        self.ctx.zero_async(self.d_dqkv_f32, t * T_QKV_DIM * 4)?;
        let mut win_i = win;
        self.ctx.launch(self.k.flash_bwd, ((t as u32).div_ceil(4), T_N_HEADS as u32, 1), (128, 1, 1), 0, &mut [
            (&self.d_qkv as *const u64) as *mut c_void,
            (&self.d_attn_raw as *const u64) as *mut c_void,
            (&self.d_d_attn_raw as *const u64) as *mut c_void,
            (&self.d_lse as *const u64) as *mut c_void,
            (&self.d_dqkv_f32 as *const u64) as *mut c_void,
            (&mut t_i as *mut i32) as *mut c_void,
            (&mut win_i as *mut i32) as *mut c_void,
        ])?;
        self.cast_f32_to_bf16(self.d_dqkv_f32, self.d_dqkv_bf16, t * T_QKV_DIM)?;

        let mut rdim = lw.rope_dim;
        let mut rtheta = lw.rope_theta;
        let mut inv_i = 1i32;
        self.ctx.launch(self.k.rope_qkv, (20, t as u32, 1), ((lw.rope_dim / 2) as u32, 1, 1), 0, &mut [
            (&self.d_dqkv_bf16 as *const u64) as *mut c_void,
            (&mut t_i as *mut i32) as *mut c_void,
            (&mut rdim as *mut i32) as *mut c_void,
            (&mut rtheta as *mut f32) as *mut c_void,
            (&mut inv_i as *mut i32) as *mut c_void,
        ])?;

        self.linear_lora_bwd(t, self.d_x_norm, lw.qkv, &lr.qkv, self.d_dqkv_bf16, self.d_dh_branch, false, seed, drop_p, upd)?;
        // Cast d_dg_f32 into d_d_fg (reused scratch, tiny [T, 16]) and add g_proj backward!
        self.cast_f32_to_bf16(self.d_dg_f32, self.d_d_fg, t * T_N_HEADS)?;
        self.cublas.gemm_row_major_bf16_to_f32(
            t, T_H, T_N_HEADS, self.d_d_fg, lw.g_proj, false, self.d_dh_branch, 1.0, 1.0,
        )?;

        // Backprop input_layernorm -> residual d_dh (now gradient w.r.t. x_in_f32!)
        self.rmsnorm_bwd(t, self.d_dh_branch, x_in_f32, lw.input_norm, self.d_inv_rms_attn, self.d_dh, true)
    }

    pub(super) fn embed_tokens(&self, ids: &[i32]) -> Result<(), String> {
        let t = ids.len();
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
        ])
    }

}
