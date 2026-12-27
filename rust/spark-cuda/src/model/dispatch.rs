use std::ffi::c_void;

use super::*;

impl SparkTargetEngine {
    pub(super) fn launch_gemm(&self, w: &QuantTensor, x_q8: CuDevicePtr, y: CuDevicePtr, m: usize) -> Result<(), String> {
        if w.ggml_type == GgmlType::Q4K && m >= 3 && w.mma_qs != 0 {
            let n_tiles = (w.n_out / 16) as u32;
            let (func, grid, block) = if w.n_out >= 10240 {
                (self.k.q4k_mma_2t2w, (n_tiles.div_ceil(2), 1, 1), (128, 1, 1))
            } else if w.k_in >= 10240 {
                (self.k.q4k_mma_sk8, (n_tiles, 1, 1), (256, 1, 1))
            } else {
                (self.k.q4k_mma_sk4, (n_tiles, 1, 1), (128, 1, 1))
            };
            let mut n_i = w.n_out as i32;
            let mut k_i = w.k_in as i32;
            let mut m_i = m as i32;
            return self.ctx.launch(func, grid, block, 0, &mut [
                (&w.mma_qs as *const u64) as *mut c_void,
                (&w.mma_hdr as *const u64) as *mut c_void,
                (&x_q8 as *const u64) as *mut c_void,
                (&y as *const u64) as *mut c_void,
                (&mut n_i as *mut i32) as *mut c_void,
                (&mut k_i as *mut i32) as *mut c_void,
                (&mut m_i as *mut i32) as *mut c_void,
            ]);
        }
        if w.ggml_type == GgmlType::Q8_0 && m >= 3 && w.mma_qs != 0 {
            let n_tiles = (w.n_out / 16) as u32;
            let mut n_i = w.n_out as i32;
            let mut k_i = w.k_in as i32;
            let mut m_i = m as i32;
            return self.ctx.launch(self.k.q80_mma_sk8, (n_tiles, 1, 1), (256, 1, 1), 0, &mut [
                (&w.mma_qs as *const u64) as *mut c_void,
                (&w.mma_hdr as *const u64) as *mut c_void,
                (&x_q8 as *const u64) as *mut c_void,
                (&y as *const u64) as *mut c_void,
                (&mut n_i as *mut i32) as *mut c_void,
                (&mut k_i as *mut i32) as *mut c_void,
                (&mut m_i as *mut i32) as *mut c_void,
            ]);
        }
        let (func, rpw) = match (w.ggml_type, m) {
            (GgmlType::Q4K, 1) => (self.k.q4k_m1, 2u32),
            (GgmlType::Q4K, 2) => (self.k.q4k_m2, 2u32),
            (GgmlType::Q4K, 3..=4) => (self.k.q4k_m4, 1u32),
            (GgmlType::Q4K, _) => (self.k.q4k_m8, 1u32),
            (GgmlType::Q6K, 1) => (self.k.q6k_m1, 2u32),
            (GgmlType::Q6K, 2) => (self.k.q6k_m2, 2u32),
            (GgmlType::Q6K, 3..=4) => (self.k.q6k_m4, 1u32),
            (GgmlType::Q6K, _) => (self.k.q6k_m8, 1u32),
            (GgmlType::Q8_0, 1) => (self.k.q80_m1, 2u32),
            (GgmlType::Q8_0, 2) => (self.k.q80_m2, 2u32),
            (GgmlType::Q8_0, 3..=4) => (self.k.q80_m4, 1u32),
            (GgmlType::Q8_0, _) => (self.k.q80_m8, 1u32),
            (GgmlType::Q4_0, 1) => (self.k.q40_m1, 2u32),
            (GgmlType::Q4_0, 2) => (self.k.q40_m2, 2u32),
            (GgmlType::Q4_0, 3..=4) => (self.k.q40_m4, 1u32),
            (GgmlType::Q4_0, _) => (self.k.q40_m8, 1u32),
            _ => return Err(format!("unsupported gemm type {:?}", w.ggml_type)),
        };
        let warps_per_cta: u32 = 4;
        let grid = (w.n_out as u32).div_ceil(warps_per_cta * rpw);
        let mut n_i = w.n_out as i32;
        let mut k_i = w.k_in as i32;
        let mut m_i = m as i32;
        self.ctx.launch(func, (grid, 1, 1), (warps_per_cta * 32, 1, 1), 0, &mut [
            (&w.ptr as *const u64) as *mut c_void,
            (&x_q8 as *const u64) as *mut c_void,
            (&y as *const u64) as *mut c_void,
            (&mut n_i as *mut i32) as *mut c_void,
            (&mut k_i as *mut i32) as *mut c_void,
            (&mut m_i as *mut i32) as *mut c_void,
        ])
    }

    pub fn ensure_lora_tmp_capacity(&mut self, needed_rank: usize) -> Result<(), String> {
        if needed_rank > self.lora_tmp_rank {
            let next = needed_rank.next_power_of_two();
            let new_ptr = self.ctx.alloc(self.max_m * next * 4)?;
            self.ctx.free(self.d_lora_tmp);
            self.d_lora_tmp = new_ptr;
            self.lora_tmp_rank = next;
        }
        if needed_rank > self.p_lora_tmp_rank {
            let next = needed_rank.next_power_of_two();
            let new_ptr = self.ctx.alloc(MAX_PREFILL_M * next * 4)?;
            self.ctx.free(self.d_p_lora_tmp);
            self.d_p_lora_tmp = new_ptr;
            self.p_lora_tmp_rank = next;
        }
        Ok(())
    }

    pub(super) fn apply_lora_proj_buf(
        &self,
        proj: &LoraProjection,
        x_ptr: CuDevicePtr,
        from_q81: bool,
        tmp_ptr: CuDevicePtr,
        y_ptr: CuDevicePtr,
        m: usize,
        scale: f32,
    ) -> Result<(), String> {
        if scale.abs() <= 1e-12 {
            return Ok(());
        }
        let mut k_i = proj.k_in as i32;
        let mut r_i = proj.rank as i32;
        let mut n_i = proj.n_out as i32;
        let mut m_i = m as i32;
        let mut sc = scale;
        let a_fn = if from_q81 { self.k.lora_a_q81 } else { self.k.lora_a_f32 };
        self.ctx.launch(
            a_fn,
            (proj.rank as u32, m as u32, 1),
            (256, 1, 1),
            0,
            &mut [
                (&x_ptr as *const u64) as *mut c_void,
                (&proj.a_f16 as *const u64) as *mut c_void,
                (&tmp_ptr as *const u64) as *mut c_void,
                (&mut k_i as *mut i32) as *mut c_void,
                (&mut r_i as *mut i32) as *mut c_void,
                (&mut m_i as *mut i32) as *mut c_void,
            ],
        )?;
        self.ctx.launch(
            self.k.lora_b_add,
            ((proj.n_out as u32).div_ceil(256), m as u32, 1),
            (256, 1, 1),
            0,
            &mut [
                (&tmp_ptr as *const u64) as *mut c_void,
                (&proj.b_f16 as *const u64) as *mut c_void,
                (&y_ptr as *const u64) as *mut c_void,
                (&mut n_i as *mut i32) as *mut c_void,
                (&mut r_i as *mut i32) as *mut c_void,
                (&mut m_i as *mut i32) as *mut c_void,
                (&mut sc as *mut f32) as *mut c_void,
            ],
        )
    }

    pub(super) fn apply_lora_proj_buf_routed(
        &self,
        proj: &LoraProjection,
        x_ptr: CuDevicePtr,
        from_q81: bool,
        tmp_ptr: CuDevicePtr,
        y_ptr: CuDevicePtr,
        m: usize,
        scale: f32,
        tok_lang_ptr: CuDevicePtr,
        target_lang: i32,
    ) -> Result<(), String> {
        if scale.abs() <= 1e-12 {
            return Ok(());
        }
        if target_lang == 0 || tok_lang_ptr == 0 {
            return self.apply_lora_proj_buf(proj, x_ptr, from_q81, tmp_ptr, y_ptr, m, scale);
        }
        let mut k_i = proj.k_in as i32;
        let mut r_i = proj.rank as i32;
        let mut n_i = proj.n_out as i32;
        let mut m_i = m as i32;
        let mut t_lang = target_lang;
        let mut sc = scale;
        let a_fn = if from_q81 { self.k.lora_a_q81 } else { self.k.lora_a_f32 };
        self.ctx.launch(
            a_fn,
            (proj.rank as u32, m as u32, 1),
            (256, 1, 1),
            0,
            &mut [
                (&x_ptr as *const u64) as *mut c_void,
                (&proj.a_f16 as *const u64) as *mut c_void,
                (&tmp_ptr as *const u64) as *mut c_void,
                (&mut k_i as *mut i32) as *mut c_void,
                (&mut r_i as *mut i32) as *mut c_void,
                (&mut m_i as *mut i32) as *mut c_void,
            ],
        )?;
        self.ctx.launch(
            self.k.lora_b_add_routed,
            ((proj.n_out as u32).div_ceil(256), m as u32, 1),
            (256, 1, 1),
            0,
            &mut [
                (&tmp_ptr as *const u64) as *mut c_void,
                (&proj.b_f16 as *const u64) as *mut c_void,
                (&y_ptr as *const u64) as *mut c_void,
                (&tok_lang_ptr as *const u64) as *mut c_void,
                (&mut t_lang as *mut i32) as *mut c_void,
                (&mut n_i as *mut i32) as *mut c_void,
                (&mut r_i as *mut i32) as *mut c_void,
                (&mut m_i as *mut i32) as *mut c_void,
                (&mut sc as *mut f32) as *mut c_void,
            ],
        )
    }

    pub fn set_tok_lang(&self, routes: &[i32]) -> Result<(), String> {
        let m = routes.len().min(self.max_m);
        let bytes = m * 4;
        if !self.h_io.is_null() && m <= H_EMBED_MAX_TOK {
            let slot = self.h_lang_slot.get();
            self.h_lang_slot.set((slot + 1) & (H_EMBED_SLOTS - 1));
            unsafe {
                let dst = self.h_io.add(H_OFF_TOK_LANG + slot * H_EMBED_MAX_TOK * 4);
                std::ptr::copy_nonoverlapping(routes.as_ptr().cast::<u8>(), dst, bytes);
                return self.ctx.htod_async_raw(self.d_tok_lang, dst, bytes);
            }
        }
        let buf: Vec<u8> = routes[..m].iter().flat_map(|x| x.to_le_bytes()).collect();
        self.ctx.htod_async(self.d_tok_lang, &buf)
    }

    pub fn set_p_tok_lang(&self, routes: &[i32]) -> Result<(), String> {
        let m = routes.len().min(MAX_PREFILL_M);
        let bytes = m * 4;
        if !self.h_io.is_null() {
            let slot = self.h_p_lang_slot.get();
            self.h_p_lang_slot.set((slot + 1) & (H_PREFILL_SLOTS - 1));
            unsafe {
                let dst = self.h_io.add(H_OFF_P_TOK_LANG + slot * MAX_PREFILL_M * 4);
                std::ptr::copy_nonoverlapping(routes.as_ptr().cast::<u8>(), dst, bytes);
                return self.ctx.htod_async_raw(self.d_p_tok_lang, dst, bytes);
            }
        }
        let buf: Vec<u8> = routes[..m].iter().flat_map(|x| x.to_le_bytes()).collect();
        self.ctx.htod_async(self.d_p_tok_lang, &buf)
    }

    pub fn launch_gemm_batch(
        &self,
        w: &QuantTensor,
        x_q8: CuDevicePtr,
        y: CuDevicePtr,
        m: usize,
    ) -> Result<(), String> {
        if m <= 8 {
            return self.launch_gemm(w, x_q8, y, m);
        }
        let grid = ((m as u32).div_ceil(32), (w.n_out / 16) as u32, 1);
        let mut n_i = w.n_out as i32;
        let mut k_i = w.k_in as i32;
        let mut m_i = m as i32;
        match w.ggml_type {
            GgmlType::Q4K if w.mma_qs != 0 => self.ctx.launch(
                self.k.q4k_batch_mma,
                grid,
                (128, 1, 1),
                0,
                &mut [
                    (&w.mma_qs as *const u64) as *mut c_void,
                    (&w.mma_hdr as *const u64) as *mut c_void,
                    (&x_q8 as *const u64) as *mut c_void,
                    (&y as *const u64) as *mut c_void,
                    (&mut n_i as *mut i32) as *mut c_void,
                    (&mut k_i as *mut i32) as *mut c_void,
                    (&mut m_i as *mut i32) as *mut c_void,
                ],
            ),
            GgmlType::Q6K if w.mma_qs != 0 => self.ctx.launch(
                self.k.q6k_batch_mma,
                grid,
                (128, 1, 1),
                0,
                &mut [
                    (&w.mma_qs as *const u64) as *mut c_void,
                    (&w.mma_hdr as *const u64) as *mut c_void,
                    (&x_q8 as *const u64) as *mut c_void,
                    (&y as *const u64) as *mut c_void,
                    (&mut n_i as *mut i32) as *mut c_void,
                    (&mut k_i as *mut i32) as *mut c_void,
                    (&mut m_i as *mut i32) as *mut c_void,
                ],
            ),
            GgmlType::Q8_0 if w.mma_qs != 0 => self.ctx.launch(
                self.k.q80_batch_mma,
                grid,
                (128, 1, 1),
                0,
                &mut [
                    (&w.mma_qs as *const u64) as *mut c_void,
                    (&w.mma_hdr as *const u64) as *mut c_void,
                    (&x_q8 as *const u64) as *mut c_void,
                    (&y as *const u64) as *mut c_void,
                    (&mut n_i as *mut i32) as *mut c_void,
                    (&mut k_i as *mut i32) as *mut c_void,
                    (&mut m_i as *mut i32) as *mut c_void,
                ],
            ),
            _ => {
                let mut off = 0usize;
                let k_blocks = w.k_in / 32;
                while off < m {
                    let sub = (m - off).min(8);
                    let x_sub = x_q8 + (off * k_blocks * 40) as u64;
                    let y_sub = y + (off * w.n_out * 4) as u64;
                    self.launch_gemm(w, x_sub, y_sub, sub)?;
                    off += sub;
                }
                Ok(())
            }
        }
    }

}
