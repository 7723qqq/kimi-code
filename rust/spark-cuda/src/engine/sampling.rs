use std::collections::HashSet;
use std::ffi::c_void;
use std::time::Instant;

use super::*;

pub(super) fn detect_loop(toks: &[i32]) -> bool {
    let n = toks.len();
    if n < 48 {
        return false;
    }
    let win_start = n.saturating_sub(512);
    let pat16 = &toks[n - 16..n];
    let mut hits16 = 0usize;
    let mut i = win_start;
    while i + 16 <= n - 16 {
        if &toks[i..i + 16] == pat16 {
            hits16 += 1;
            if hits16 >= 2 {
                return true;
            }
            i += 16;
        } else {
            i += 1;
        }
    }
    if n >= 64 {
        let w2 = n.saturating_sub(1024);
        let pat32 = &toks[n - 32..n];
        let mut j = w2;
        while j + 32 <= n - 32 {
            if &toks[j..j + 32] == pat32 {
                return true;
            }
            j += 1;
        }
    }
    for p in 1..=6 {
        if n >= p * 8 {
            let mut same = true;
            for k in 0..(p * 7) {
                if toks[n - 1 - k] != toks[n - 1 - k - p] {
                    same = false;
                    break;
                }
            }
            if same {
                return true;
            }
        }
    }
    false
}


impl SparkEngine {
    pub(super) fn next_seed(&mut self) -> u64 {
        self.rng_state = self
            .rng_state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.rng_state
    }

    pub(super) fn next_u01(&mut self) -> f32 {
        let x = self.next_seed();
        ((x >> 40) as f32) * (1.0f32 / 16777216.0f32)
    }


    pub(super) fn emit_utf8_stream<F: FnMut(StreamChunk)>(
        byte_acc: &[u8],
        emitted_bytes: &mut usize,
        t_start: &Instant,
        tok: u32,
        acc: u32,
        on_chunk: &mut F,
    ) {
        if *emitted_bytes >= byte_acc.len() {
            return;
        }
        let tail = &byte_acc[*emitted_bytes..];
        let valid_len = match std::str::from_utf8(tail) {
            Ok(s) => s.len(),
            Err(err) => err.valid_up_to(),
        };
        if valid_len > 0 {
            let chunk_text = String::from_utf8_lossy(&tail[..valid_len]).into_owned();
            *emitted_bytes += valid_len;
            on_chunk(StreamChunk {
                t_ms: t_start.elapsed().as_secs_f64() * 1000.0,
                tok,
                acc,
                text: chunk_text,
            });
        }
    }


    pub(super) fn fetch_target_top_p(
        &self,
        m: usize,
        temp: f32,
        top_p: f32,
    ) -> Result<(Vec<f32>, Vec<Vec<(i32, f32)>>), String> {
        let mut v_i = VOCAB as i32;
        let mut m_i = m as i32;
        let mut np_i = 256i32;
        let mut inv_temp = 1.0f32 / temp.max(0.05);
        let mut max_c = MAX_COMPACT as i32;
        let mut min_off = (1e-4f32).ln();

        self.tgt.ctx.zero_async(self.d_comp_cnt, m * 4)?;
        self.tgt.ctx.launch(
            self.f_lse_s1,
            (256, m as u32, 1),
            (256, 1, 1),
            0,
            &mut [
                (&self.tgt.d_logits as *const u64) as *mut c_void,
                (&self.d_t_pm as *const u64) as *mut c_void,
                (&self.d_t_pl as *const u64) as *mut c_void,
                (&mut v_i as *mut i32) as *mut c_void,
                (&mut m_i as *mut i32) as *mut c_void,
                (&mut inv_temp as *mut f32) as *mut c_void,
            ],
        )?;
        self.tgt.ctx.launch(
            self.f_lse_s2,
            (m as u32, 1, 1),
            (32, 1, 1),
            0,
            &mut [
                (&self.d_t_pm as *const u64) as *mut c_void,
                (&self.d_t_pl as *const u64) as *mut c_void,
                (&self.d_t_lse as *const u64) as *mut c_void,
                (&mut np_i as *mut i32) as *mut c_void,
                (&mut m_i as *mut i32) as *mut c_void,
            ],
        )?;
        self.tgt.ctx.launch(
            self.f_compact_gt,
            (256, m as u32, 1),
            (256, 1, 1),
            0,
            &mut [
                (&self.tgt.d_logits as *const u64) as *mut c_void,
                (&self.d_t_lse as *const u64) as *mut c_void,
                (&self.d_comp_ids as *const u64) as *mut c_void,
                (&self.d_comp_pr as *const u64) as *mut c_void,
                (&self.d_comp_cnt as *const u64) as *mut c_void,
                (&mut v_i as *mut i32) as *mut c_void,
                (&mut m_i as *mut i32) as *mut c_void,
                (&mut max_c as *mut i32) as *mut c_void,
                (&mut inv_temp as *mut f32) as *mut c_void,
                (&mut min_off as *mut f32) as *mut c_void,
            ],
        )?;

        let mut lses = vec![0f32; m];
        let mut cnts = vec![0usize; m];
        let use_pinned = !self.h_io.is_null() && m <= 8;
        if use_pinned {
            unsafe {
                let lse_p = self.h_io.add(EH_OFF_LSE);
                let cnt_p = self.h_io.add(EH_OFF_CNT);
                self.tgt.ctx.dtoh_async_raw(lse_p, self.d_t_lse, m * 4)?;
                self.tgt.ctx.dtoh_async_raw(cnt_p, self.d_comp_cnt, m * 4)?;
                self.tgt.ctx.sync()?;
                std::ptr::copy_nonoverlapping(lse_p, lses.as_mut_ptr().cast::<u8>(), m * 4);
                let mut raw_cnts = [0i32; 8];
                std::ptr::copy_nonoverlapping(cnt_p, raw_cnts.as_mut_ptr().cast::<u8>(), m * 4);
                for i in 0..m {
                    cnts[i] = raw_cnts[i].max(0) as usize;
                }
            }
            let mut any_queued = false;
            for i in 0..m {
                let cnt = cnts[i];
                if cnt <= MAX_COMPACT && cnt > 0 {
                    let off = i * MAX_COMPACT * 4;
                    let bytes = cnt * 4;
                    unsafe {
                        self.tgt.ctx.dtoh_async_raw(
                            self.h_io.add(EH_OFF_IDS + off),
                            self.d_comp_ids + off as u64,
                            bytes,
                        )?;
                        self.tgt.ctx.dtoh_async_raw(
                            self.h_io.add(EH_OFF_PR + off),
                            self.d_comp_pr + off as u64,
                            bytes,
                        )?;
                    }
                    any_queued = true;
                }
            }
            if any_queued {
                self.tgt.ctx.sync()?;
            }
        } else {
            let mut lse_b = vec![0u8; m * 4];
            let mut cnt_b = vec![0u8; m * 4];
            self.tgt.ctx.dtoh_sync(&mut lse_b, self.d_t_lse)?;
            self.tgt.ctx.dtoh_sync(&mut cnt_b, self.d_comp_cnt)?;
            for i in 0..m {
                lses[i] = f32::from_le_bytes(lse_b[i * 4..i * 4 + 4].try_into().unwrap());
                cnts[i] = i32::from_le_bytes(cnt_b[i * 4..i * 4 + 4].try_into().unwrap()).max(0) as usize;
            }
        }

        let mut out = Vec::with_capacity(m);
        for i in 0..m {
            let cnt = cnts[i];
            let mut items: Vec<(i32, f32)> = Vec::new();
            let mut sum_p = 0.0f32;
            if cnt <= MAX_COMPACT && cnt > 0 {
                let off = i * MAX_COMPACT * 4;
                items.reserve(cnt);
                if use_pinned {
                    unsafe {
                        let ids_ptr = self.h_io.add(EH_OFF_IDS + off).cast::<i32>();
                        let pr_ptr = self.h_io.add(EH_OFF_PR + off).cast::<f32>();
                        for k in 0..cnt {
                            let id = std::ptr::read_unaligned(ids_ptr.add(k));
                            let p = std::ptr::read_unaligned(pr_ptr.add(k));
                            sum_p += p;
                            items.push((id, p));
                        }
                    }
                } else {
                    let mut ib = vec![0u8; cnt * 4];
                    let mut pb = vec![0u8; cnt * 4];
                    self.tgt.ctx.dtoh_sync(&mut ib, self.d_comp_ids + off as u64)?;
                    self.tgt.ctx.dtoh_sync(&mut pb, self.d_comp_pr + off as u64)?;
                    for k in 0..cnt {
                        let id = i32::from_le_bytes(ib[k * 4..k * 4 + 4].try_into().unwrap());
                        let p = f32::from_le_bytes(pb[k * 4..k * 4 + 4].try_into().unwrap());
                        sum_p += p;
                        items.push((id, p));
                    }
                }
            }
            if cnt > MAX_COMPACT || sum_p < top_p {
                let row = self.read_logits_row(i)?;
                let lse = lses[i];
                items.clear();
                items.reserve(1024);
                for (id, &lv) in row.iter().enumerate() {
                    let p = (lv * inv_temp - lse).exp();
                    if p >= 1e-6 || top_p >= 0.9999 {
                        items.push((id as i32, p));
                    }
                }
            }
            items.sort_unstable_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
            if top_p < 0.9999 {
                let mut cum = 0.0f32;
                let mut keep = 0usize;
                for &(_, p) in &items {
                    cum += p;
                    keep += 1;
                    if cum >= top_p {
                        break;
                    }
                }
                items.truncate(keep.max(1));
                let inv_s = 1.0f32 / cum.max(1e-12);
                for pair in &mut items {
                    pair.1 *= inv_s;
                }
            } else {
                let s: f32 = items.iter().map(|x| x.1).sum();
                if s > 0.0 {
                    let inv_s = 1.0f32 / s;
                    for pair in &mut items {
                        pair.1 *= inv_s;
                    }
                }
            }
            out.push(items);
        }
        Ok((lses, out))
    }

    pub(super) fn sample_from_dist(&mut self, dist: &[(i32, f32)]) -> i32 {
        let u = self.next_u01();
        let mut cum = 0.0f32;
        for &(id, p) in dist {
            cum += p;
            if u <= cum {
                return id;
            }
        }
        dist.last().map(|x| x.0).unwrap_or(DEFAULT_EOS_ID)
    }

    pub(super) fn sample_stochastic_m1(&mut self, recent: &[i32], temp: f32, penalty: f32) -> Result<i32, String> {
        let mut v_i = VOCAB as i32;
        if penalty > 1.001 && !recent.is_empty() {
            let mut seen = HashSet::with_capacity(recent.len());
            let mut uniq: Vec<i32> = Vec::with_capacity(recent.len().min(256));
            for &t in recent.iter().rev().take(256) {
                if seen.insert(t) {
                    uniq.push(t);
                }
            }
            let bytes: Vec<u8> = uniq.iter().flat_map(|x| x.to_le_bytes()).collect();
            self.tgt.ctx.htod_async(self.d_recent, &bytes)?;
            let mut n_r = uniq.len() as i32;
            let mut pen = penalty;
            self.tgt.ctx.launch(
                self.f_repeat_pen,
                ((uniq.len() as u32).div_ceil(128), 1, 1),
                (128, 1, 1),
                0,
                &mut [
                    (&self.tgt.d_logits as *const u64) as *mut c_void,
                    (&self.d_recent as *const u64) as *mut c_void,
                    (&mut n_r as *mut i32) as *mut c_void,
                    (&mut pen as *mut f32) as *mut c_void,
                    (&mut v_i as *mut i32) as *mut c_void,
                ],
            )?;
        }
        let mut inv_temp = 1.0f32 / temp.max(0.05);
        let mut seed = self.next_seed();
        let mut np_i = 256i32;
        let mut one_i = 1i32;
        self.tgt.ctx.launch(
            self.f_sample_gumbel,
            (256, 1, 1),
            (256, 1, 1),
            0,
            &mut [
                (&self.tgt.d_logits as *const u64) as *mut c_void,
                (&self.tgt.d_part_val as *const u64) as *mut c_void,
                (&self.tgt.d_part_idx as *const u64) as *mut c_void,
                (&mut v_i as *mut i32) as *mut c_void,
                (&mut inv_temp as *mut f32) as *mut c_void,
                (&mut seed as *mut u64) as *mut c_void,
            ],
        )?;
        self.tgt.ctx.launch(
            self.tgt.k.argmax_s2,
            (1, 1, 1),
            (32, 1, 1),
            0,
            &mut [
                (&self.tgt.d_part_val as *const u64) as *mut c_void,
                (&self.tgt.d_part_idx as *const u64) as *mut c_void,
                (&self.tgt.d_out_tok as *const u64) as *mut c_void,
                (&mut np_i as *mut i32) as *mut c_void,
                (&mut one_i as *mut i32) as *mut c_void,
            ],
        )?;
        Ok(self.tgt.read_tokens(1)?[0])
    }

}
