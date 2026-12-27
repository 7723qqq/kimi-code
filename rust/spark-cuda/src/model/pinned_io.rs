use std::ffi::c_void;

use super::*;

impl SparkTargetEngine {
    pub fn set_pos(&self, pos: i32) -> Result<(), String> {
        if !self.h_io.is_null() {
            let slot = self.h_pos_slot.get();
            self.h_pos_slot.set((slot + 1) & (H_POS_SLOTS - 1));
            unsafe {
                let dst = self.h_io.add(H_OFF_POS + slot * 4);
                std::ptr::copy_nonoverlapping(pos.to_le_bytes().as_ptr(), dst, 4);
                return self.ctx.htod_async_raw(self.d_pos, dst, 4);
            }
        }
        self.ctx.htod_sync(self.d_pos, &pos.to_le_bytes())
    }

    pub fn clear_kv(&self) -> Result<(), String> {
        if let Some(nv) = &self.nv
            && nv.use_nvfp4_kv
        {
            for nl in &nv.layers {
                self.ctx.zero_async(nl.k_fp4, nl.kv_fp4_bytes)?;
                self.ctx.zero_async(nl.k_e4, nl.kv_e4_bytes)?;
                self.ctx.zero_async(nl.k_gs, nl.kv_gs_bytes)?;
                self.ctx.zero_async(nl.v_fp4, nl.kv_fp4_bytes)?;
                self.ctx.zero_async(nl.v_e4, nl.kv_e4_bytes)?;
                self.ctx.zero_async(nl.v_gs, nl.kv_gs_bytes)?;
            }
            return self.set_pos(0);
        }
        for lw in &self.layers {
            let b = lw.cache_cap * KV_DIM * 2;
            self.ctx.zero_async(lw.k_cache, b)?;
            self.ctx.zero_async(lw.v_cache, b)?;
        }
        self.set_pos(0)
    }

    pub fn embed_tokens(&self, ids: &[i32]) -> Result<(), String> {
        let m = ids.len();
        let m_bytes = m * 4;
        if !self.h_io.is_null() && m <= H_EMBED_MAX_TOK {
            let slot = self.h_embed_slot.get();
            self.h_embed_slot.set((slot + 1) & (H_EMBED_SLOTS - 1));
            unsafe {
                let dst = self.h_io.add(H_OFF_EMBED + slot * H_EMBED_MAX_TOK * 4);
                std::ptr::copy_nonoverlapping(ids.as_ptr().cast::<u8>(), dst, m_bytes);
                self.ctx.htod_async_raw(self.d_ids, dst, m_bytes)?;
            }
        } else {
            let id_bytes: Vec<u8> = ids.iter().flat_map(|x| x.to_le_bytes()).collect();
            self.ctx.htod_async(self.d_ids, &id_bytes)?;
        }
        let mut h_i = H as i32;
        let mut m_i = m as i32;
        if let Some(nv) = &self.nv {
            if nv.embd.mma_qs != 0 {
                return self.ctx.launch(
                    nv.k.embd_lookup_mma,
                    ((H as u32).div_ceil(256), m as u32, 1),
                    (256, 1, 1),
                    0,
                    &mut [
                        (&nv.embd.mma_qs as *const u64) as *mut c_void,
                        (&nv.embd.mma_e4 as *const u64) as *mut c_void,
                        (&self.d_ids as *const u64) as *mut c_void,
                        (&self.d_x as *const u64) as *mut c_void,
                        (&mut h_i as *mut i32) as *mut c_void,
                        (&mut m_i as *mut i32) as *mut c_void,
                        (&nv.embd.g_w as *const f32) as *mut c_void,
                    ],
                );
            }
            return self.ctx.launch(
                nv.k.embd_lookup,
                ((H as u32).div_ceil(256), m as u32, 1),
                (256, 1, 1),
                0,
                &mut [
                    (&nv.embd.fp4_rm as *const u64) as *mut c_void,
                    (&nv.embd.e4_rm as *const u64) as *mut c_void,
                    (&self.d_ids as *const u64) as *mut c_void,
                    (&self.d_x as *const u64) as *mut c_void,
                    (&mut h_i as *mut i32) as *mut c_void,
                    (&mut m_i as *mut i32) as *mut c_void,
                    (&nv.embd.g_w as *const f32) as *mut c_void,
                ],
            );
        }
        self.ctx.launch(
            self.k.embd_lookup_bf16,
            ((H as u32).div_ceil(256), m as u32, 1),
            (256, 1, 1),
            0,
            &mut [
                (&self.token_embd as *const u64) as *mut c_void,
                (&self.d_ids as *const u64) as *mut c_void,
                (&self.d_x as *const u64) as *mut c_void,
                (&mut h_i as *mut i32) as *mut c_void,
                (&mut m_i as *mut i32) as *mut c_void,
            ],
        )
    }

    pub fn read_tokens(&self, m: usize) -> Result<Vec<i32>, String> {
        if !self.h_io.is_null() && m <= H_READ_TOK_MAX {
            let bytes = m * 4;
            unsafe {
                let dst = self.h_io.add(H_OFF_READ_TOK);
                self.ctx.dtoh_async_raw(dst, self.d_out_tok, bytes)?;
                self.ctx.sync()?;
                let mut out = vec![0i32; m];
                std::ptr::copy_nonoverlapping(dst, out.as_mut_ptr().cast::<u8>(), bytes);
                return Ok(out);
            }
        }
        let mut buf = vec![0u8; m * 4];
        self.ctx.dtoh_sync(&mut buf, self.d_out_tok)?;
        Ok(buf.chunks_exact(4).map(|c| i32::from_le_bytes(c.try_into().unwrap())).collect())
    }


    pub fn read_final_norm_rows(
        &self,
        from_prefill: bool,
        row_indices: &[usize],
    ) -> Result<Vec<Vec<f32>>, String> {
        if row_indices.is_empty() {
            return Ok(Vec::new());
        }
        let (base_x, base_res) = if from_prefill {
            (self.d_p_x, self.d_p_fd)
        } else {
            (self.d_x, self.d_fd)
        };
        let mut cache: std::collections::HashMap<usize, Vec<f32>> = std::collections::HashMap::new();
        let mut h_i = H as i32;
        let mut one_i = 1i32;
        let mut eps = EPS;
        for &r in row_indices {
            if cache.contains_key(&r) {
                continue;
            }
            let xr = base_x + (r * H * 4) as u64;
            let rr = base_res + (r * H * 4) as u64;
            self.ctx.launch(
                self.k.res_add_rmsnorm_quant_q8_1,
                (1, 1, 1),
                (256, 1, 1),
                0,
                &mut [
                    (&xr as *const u64) as *mut c_void,
                    (&rr as *const u64) as *mut c_void,
                    (&self.output_norm as *const u64) as *mut c_void,
                    (&self.d_norm_f32 as *const u64) as *mut c_void,
                    (&self.d_xq8 as *const u64) as *mut c_void,
                    (&mut h_i as *mut i32) as *mut c_void,
                    (&mut one_i as *mut i32) as *mut c_void,
                    (&mut eps as *mut f32) as *mut c_void,
                ],
            )?;
            let mut buf = vec![0u8; H * 4];
            self.ctx.dtoh_sync(&mut buf, self.d_norm_f32)?;
            let row = buf
                .chunks_exact(4)
                .map(|c| f32::from_le_bytes(c.try_into().unwrap()))
                .collect();
            cache.insert(r, row);
        }
        Ok(row_indices.iter().map(|r| cache[r].clone()).collect())
    }

}
