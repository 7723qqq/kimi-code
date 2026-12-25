use std::collections::HashSet;
use std::ffi::c_void;
use std::path::Path;
use std::time::Instant;

use tokenizers::Tokenizer;

use crate::cuda::{CuDevicePtr, CuFunction};
use crate::dspark::{BLOCK_SIZE, DSparkDraftEngine};
use crate::model::{SparkTargetEngine, VOCAB};

pub const DEFAULT_EOS_ID: i32 = 1;

#[derive(Clone, Debug)]
pub struct GenerateOptions {
    pub max_tokens: usize,
    pub temperature: f32,
    pub top_p: f32,
    pub conf_thresh: f32,
    pub loop_escape: bool,
    pub escape_temp: f32,
    pub escape_burst: usize,
    pub repeat_penalty: f32,
    pub stop_strings: Vec<String>,
}

impl Default for GenerateOptions {
    fn default() -> Self {
        Self {
            max_tokens: 16384,
            temperature: 0.0,
            top_p: 0.95,
            conf_thresh: 0.40,
            loop_escape: true,
            escape_temp: 0.85,
            escape_burst: 64,
            repeat_penalty: 1.08,
            stop_strings: vec!["<｜end▁of▁sentence｜>".to_string()],
        }
    }
}

#[derive(Clone, Debug)]
pub struct GenerateResult {
    pub text: String,
    pub tokens: usize,
    pub wall_ms: f64,
    pub tps: f64,
    pub stop_reason: String,
    pub steps: usize,
    pub drafted: usize,
    pub accepted: usize,
    pub m4_steps: usize,
    pub loop_escapes: usize,
    pub draft_ms: f64,
    pub verify_ms: f64,
    pub inject_ms: f64,
    pub prefill_ms: f64,
}

fn detect_loop(toks: &[i32]) -> bool {
    let n = toks.len();
    if n < 48 {
        return false;
    }
    // Check 1: any 16-gram ending at tail appears >= 2 more times in last 512 tokens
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
    // Check 2: any 32-gram ending at tail already occurred in last 1024 tokens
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
    // Check 3: single-period / tiny-period repetition (e.g. A B A B ... x 12)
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

const MAX_COMPACT: usize = 2048;

pub struct SparkEngine {
    pub tgt: SparkTargetEngine,
    pub dft: DSparkDraftEngine,
    tokenizer: Tokenizer,
    f_sample_gumbel: CuFunction,
    f_repeat_pen: CuFunction,
    f_lse_s1: CuFunction,
    f_lse_s2: CuFunction,
    f_compact_gt: CuFunction,
    d_recent: CuDevicePtr,
    d_t_pm: CuDevicePtr,      // [8, 256]
    d_t_pl: CuDevicePtr,      // [8, 256]
    d_t_lse: CuDevicePtr,     // [8]
    d_comp_ids: CuDevicePtr,  // [8, MAX_COMPACT]
    d_comp_pr: CuDevicePtr,   // [8, MAX_COMPACT]
    d_comp_cnt: CuDevicePtr,  // [8]
    rng_state: u64,
    pub max_ctx: usize,
    pub calls: u64,
}

unsafe impl Send for SparkEngine {}

impl SparkEngine {
    pub fn load<P: AsRef<Path>>(
        target_gguf: P,
        draft_gguf: P,
        tokenizer_json: P,
        max_ctx: usize,
    ) -> Result<Self, String> {
        let tokenizer = Tokenizer::from_file(tokenizer_json.as_ref())
            .map_err(|e| format!("failed to load tokenizer: {e}"))?;
        let mut tgt = SparkTargetEngine::load(target_gguf, max_ctx)?;
        let mut dft = DSparkDraftEngine::load(&tgt, draft_gguf)?;
        let f_sample_gumbel = tgt.ctx.get_fn(tgt.module, "sample_gumbel_stage1")?;
        let f_repeat_pen = tgt.ctx.get_fn(tgt.module, "repeat_penalty_f32")?;
        let f_lse_s1 = tgt.ctx.get_fn(tgt.module, "logits_lse_s1")?;
        let f_lse_s2 = tgt.ctx.get_fn(tgt.module, "logits_lse_s2")?;
        let f_compact_gt = tgt.ctx.get_fn(tgt.module, "logits_compact_prob_gt")?;
        let d_recent = tgt.ctx.alloc(512 * 4)?;
        let d_t_pm = tgt.ctx.alloc(8 * 256 * 4)?;
        let d_t_pl = tgt.ctx.alloc(8 * 256 * 4)?;
        let d_t_lse = tgt.ctx.alloc(8 * 4)?;
        let d_comp_ids = tgt.ctx.alloc(8 * MAX_COMPACT * 4)?;
        let d_comp_pr = tgt.ctx.alloc(8 * MAX_COMPACT * 4)?;
        let d_comp_cnt = tgt.ctx.alloc(8 * 4)?;

        tgt.clear_kv()?;
        dft.clear_kv(&tgt)?;
        tgt.embed_tokens(&[0])?;
        tgt.capture_m1_self_loop_graph()?;
        tgt.capture_m1_cap_graph()?;
        tgt.embed_tokens(&[0, 1, 2, 3])?;
        tgt.capture_m4_verify_graph()?;
        tgt.embed_tokens(&[0, 1, 2, 3, 4, 5, 6, 7])?;
        tgt.capture_m8_verify_graph()?;
        dft.set_draft_inputs(&tgt, 0, 0)?;
        dft.capture_draft_graph(&tgt)?;
        dft.capture_draft_sample_graph(&tgt)?;

        Ok(Self {
            tgt,
            dft,
            tokenizer,
            f_sample_gumbel,
            f_repeat_pen,
            f_lse_s1,
            f_lse_s2,
            f_compact_gt,
            d_recent,
            d_t_pm,
            d_t_pl,
            d_t_lse,
            d_comp_ids,
            d_comp_pr,
            d_comp_cnt,
            rng_state: 0x517cc1b727220a95u64,
            max_ctx,
            calls: 0,
        })
    }

    fn next_seed(&mut self) -> u64 {
        self.rng_state = self
            .rng_state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.rng_state
    }

    fn next_u01(&mut self) -> f32 {
        let x = self.next_seed();
        ((x >> 40) as f32) * (1.0f32 / 16777216.0f32)
    }

    fn fetch_target_top_p(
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
        // Fast threshold: p >= 1e-4 (ln(1e-4) = -9.21034); rare fallback reads full row if sum < top_p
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

        let mut lse_b = vec![0u8; m * 4];
        let mut cnt_b = vec![0u8; m * 4];
        self.tgt.ctx.dtoh_sync(&mut lse_b, self.d_t_lse)?;
        self.tgt.ctx.dtoh_sync(&mut cnt_b, self.d_comp_cnt)?;
        let lses: Vec<f32> = lse_b.chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect();
        let cnts: Vec<usize> = cnt_b.chunks_exact(4).map(|c| i32::from_le_bytes(c.try_into().unwrap()).max(0) as usize).collect();

        let mut out = Vec::with_capacity(m);
        for i in 0..m {
            let cnt = cnts[i];
            let mut items: Vec<(i32, f32)> = Vec::new();
            let mut sum_p = 0.0f32;
            if cnt <= MAX_COMPACT && cnt > 0 {
                let mut ib = vec![0u8; cnt * 4];
                let mut pb = vec![0u8; cnt * 4];
                let off = (i * MAX_COMPACT * 4) as u64;
                self.tgt.ctx.dtoh_sync(&mut ib, self.d_comp_ids + off)?;
                self.tgt.ctx.dtoh_sync(&mut pb, self.d_comp_pr + off)?;
                items.reserve(cnt);
                for k in 0..cnt {
                    let id = i32::from_le_bytes(ib[k * 4..k * 4 + 4].try_into().unwrap());
                    let p = f32::from_le_bytes(pb[k * 4..k * 4 + 4].try_into().unwrap());
                    sum_p += p;
                    items.push((id, p));
                }
            }
            if cnt > MAX_COMPACT || sum_p < top_p {
                // Rare exact fallback: read full 131072 logit row (512 KB)
                let mut row_b = vec![0u8; VOCAB * 4];
                self.tgt.ctx.dtoh_sync(&mut row_b, self.tgt.d_logits + (i * VOCAB * 4) as u64)?;
                let lse = lses[i];
                items.clear();
                items.reserve(1024);
                for (id, c) in row_b.chunks_exact(4).enumerate() {
                    let lv = f32::from_le_bytes(c.try_into().unwrap());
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

    fn sample_from_dist(&mut self, dist: &[(i32, f32)]) -> i32 {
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

    fn sample_stochastic_m1(&mut self, recent: &[i32], temp: f32, penalty: f32) -> Result<i32, String> {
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

    pub fn encode(&self, text: &str) -> Result<Vec<i32>, String> {
        let enc = self
            .tokenizer
            .encode(text, false)
            .map_err(|e| format!("tokenize failed: {e}"))?;
        Ok(enc.get_ids().iter().map(|&x| x as i32).collect())
    }

    pub fn decode(&self, ids: &[i32]) -> Result<String, String> {
        let u: Vec<u32> = ids.iter().filter(|&&x| x >= 0).map(|&x| x as u32).collect();
        self.tokenizer
            .decode(&u, false)
            .map_err(|e| format!("detokenize failed: {e}"))
    }

    pub fn generate(&mut self, prompt: &str, opts: &GenerateOptions) -> Result<GenerateResult, String> {
        self.tgt.ctx.set_current()?;
        self.calls += 1;
        let prompt_ids = self.encode(prompt)?;
        if prompt_ids.is_empty() {
            return Err("empty prompt".into());
        }
        let max_in = self.max_ctx.saturating_sub(opts.max_tokens.min(self.max_ctx) + 16);
        let ids = if prompt_ids.len() > max_in && max_in > 0 {
            &prompt_ids[prompt_ids.len() - max_in..]
        } else {
            &prompt_ids[..]
        };
        let max_new = opts
            .max_tokens
            .min(self.max_ctx.saturating_sub(ids.len() + BLOCK_SIZE + 2))
            .max(1);

        let t_prefill = Instant::now();
        self.tgt.clear_kv()?;
        self.dft.clear_kv(&self.tgt)?;
        let mut pos = 0i32;
        let mut first_tok = 0i32;
        for chunk in ids.chunks(BLOCK_SIZE + 1) {
            let m = chunk.len();
            self.tgt.set_pos(pos)?;
            self.tgt.embed_tokens(chunk)?;
            self.tgt.forward_graph_body(m, true, true)?;
            let toks = self.tgt.read_tokens(m)?;
            first_tok = toks[m - 1];
            self.dft.inject_ctx(&self.tgt, pos, m)?;
            self.tgt.ctx.sync()?;
            pos += m as i32;
        }
        let prefill_ms = t_prefill.elapsed().as_secs_f64() * 1000.0;

        let g1_cap = self.tgt.graph_m1_cap.ok_or("missing m1_cap graph")?;
        let g4 = self.tgt.graph_m4.ok_or("missing m4 graph")?;
        let g8 = self.tgt.graph_m8.ok_or("missing m8 graph")?;
        let gd = self.dft.graph_draft.ok_or("missing draft graph")?;
        let gd_sample = self.dft.graph_draft_sample.ok_or("missing draft sample graph")?;
        let use_spec_sample = opts.temperature > 0.01;
        let top_p = opts.top_p.clamp(0.01, 1.0);

        let mut out_ids: Vec<i32> = Vec::with_capacity(max_new.min(4096));
        let mut stop_reason = "limit".to_string();
        if first_tok == DEFAULT_EOS_ID {
            stop_reason = "eos".to_string();
        } else {
            out_ids.push(first_tok);
        }

        let mut anchor = first_tok;
        let mut steps = 0usize;
        let mut drafted = 0usize;
        let mut accepted = 0usize;
        let mut m4_steps = 0usize;
        let mut loop_escapes = 0usize;
        let mut escape_remaining = 0usize;
        let mut last_escape_len = 0usize;
        let mut draft_ms = 0.0f64;
        let mut verify_ms = 0.0f64;
        let mut inject_ms = 0.0f64;

        let t_wall = Instant::now();
        while stop_reason == "limit"
            && out_ids.len() < max_new
            && (pos as usize) + BLOCK_SIZE + 2 < self.max_ctx
        {
            if escape_remaining > 0 {
                let tv = Instant::now();
                self.tgt.set_pos(pos)?;
                self.tgt.embed_tokens(&[anchor])?;
                self.tgt.ctx.launch_graph(g1_cap)?;
                let tt = self.sample_stochastic_m1(&out_ids, opts.escape_temp, opts.repeat_penalty)?;
                verify_ms += tv.elapsed().as_secs_f64() * 1000.0;
                steps += 1;
                if tt == DEFAULT_EOS_ID {
                    stop_reason = "eos".to_string();
                    break;
                }
                out_ids.push(tt);
                let ti = Instant::now();
                self.dft.inject_ctx(&self.tgt, pos, 1)?;
                self.tgt.ctx.sync()?;
                inject_ms += ti.elapsed().as_secs_f64() * 1000.0;
                pos += 1;
                anchor = tt;
                escape_remaining -= 1;
                continue;
            }

            if use_spec_sample {
                // Exact lossless speculative rejection sampling (temp > 0 + exact top_p!)
                let inv_temp = 1.0f32 / opts.temperature.max(0.05);
                steps += 1;
                let td = Instant::now();
                let seed = self.next_seed();
                self.dft.set_sample_params(&self.tgt, inv_temp, seed)?;
                self.dft.set_draft_inputs(&self.tgt, pos, anchor)?;
                self.tgt.ctx.launch_graph(gd_sample)?;
                let (draft_toks, confs, d_lses, d_lx) = self.dft.read_draft_sample_outputs(&self.tgt)?;
                draft_ms += td.elapsed().as_secs_f64() * 1000.0;

                let p012 = confs[0] * confs[1] * confs[2];
                let k_ver = if opts.conf_thresh > 0.0 && p012 < opts.conf_thresh {
                    m4_steps += 1;
                    3usize
                } else {
                    BLOCK_SIZE
                };
                drafted += k_ver;

                let tv = Instant::now();
                self.tgt.set_pos(pos)?;
                if k_ver == 3 {
                    let ver_in = [anchor, draft_toks[0], draft_toks[1], draft_toks[2]];
                    self.tgt.embed_tokens(&ver_in)?;
                    self.tgt.ctx.launch_graph(g4)?;
                } else {
                    let mut ver_in = [0i32; BLOCK_SIZE + 1];
                    ver_in[0] = anchor;
                    ver_in[1..].copy_from_slice(&draft_toks);
                    self.tgt.embed_tokens(&ver_in)?;
                    self.tgt.ctx.launch_graph(g8)?;
                }
                let (_, tgt_dists) = self.fetch_target_top_p(k_ver + 1, opts.temperature, top_p)?;
                verify_ms += tv.elapsed().as_secs_f64() * 1000.0;

                let mut n_acc = 1usize;
                let mut next_anchor = DEFAULT_EOS_ID;
                let mut done = false;
                for i in 0..=k_ver {
                    let p_dist = &tgt_dists[i];
                    if i == k_ver {
                        // All k_ver draft tokens accepted -> sample bonus token from p_{k_ver}
                        let bonus = self.sample_from_dist(p_dist);
                        if bonus == DEFAULT_EOS_ID {
                            stop_reason = "eos".to_string();
                            done = true;
                            break;
                        }
                        out_ids.push(bonus);
                        n_acc = k_ver + 1;
                        next_anchor = bonus;
                        break;
                    }
                    let x = draft_toks[i];
                    let p_x = p_dist.iter().find(|&&(id, _)| id == x).map(|&(_, p)| p).unwrap_or(0.0);
                    let q_x = (d_lx[i] * inv_temp - d_lses[i]).exp().max(1e-30);
                    let u = self.next_u01();
                    if u * q_x < p_x {
                        accepted += 1;
                        if x == DEFAULT_EOS_ID {
                            stop_reason = "eos".to_string();
                            done = true;
                            break;
                        }
                        out_ids.push(x);
                        if out_ids.len() >= max_new {
                            done = true;
                            break;
                        }
                        n_acc = i + 2;
                        continue;
                    }
                    // Reject at slot i -> resample from norm(max(0, p_i - q_i))!
                    let cand_ids: Vec<i32> = p_dist.iter().map(|&(id, _)| id).collect();
                    let d_cand_logits = self.dft.eval_markov_at_ids(&self.tgt, i, &cand_ids)?;
                    let mut resid: Vec<(i32, f32)> = Vec::with_capacity(p_dist.len());
                    let mut r_sum = 0.0f32;
                    for (k, &(id, p_v)) in p_dist.iter().enumerate() {
                        let q_v = if k < d_cand_logits.len() {
                            (d_cand_logits[k] * inv_temp - d_lses[i]).exp()
                        } else {
                            0.0
                        };
                        let w = (p_v - q_v).max(0.0);
                        if w > 0.0 {
                            r_sum += w;
                            resid.push((id, w));
                        }
                    }
                    let x_new = if r_sum > 1e-12 {
                        let inv_r = 1.0f32 / r_sum;
                        for pair in &mut resid {
                            pair.1 *= inv_r;
                        }
                        self.sample_from_dist(&resid)
                    } else {
                        self.sample_from_dist(p_dist)
                    };
                    if x_new == DEFAULT_EOS_ID {
                        stop_reason = "eos".to_string();
                        done = true;
                        break;
                    }
                    out_ids.push(x_new);
                    n_acc = i + 1;
                    next_anchor = x_new;
                    break;
                }
                if done {
                    break;
                }
                let ti = Instant::now();
                self.dft.inject_ctx(&self.tgt, pos, n_acc)?;
                self.tgt.ctx.sync()?;
                inject_ms += ti.elapsed().as_secs_f64() * 1000.0;
                pos += n_acc as i32;
                anchor = next_anchor;
                continue;
            }

            // Fast DSpark greedy path with 2-tier confidence-scheduled M=4 / M=8 verification!
            steps += 1;
            let td = Instant::now();
            self.dft.set_draft_inputs(&self.tgt, pos, anchor)?;
            self.tgt.ctx.launch_graph(gd)?;
            let (draft_toks, confs) = self.dft.read_draft_toks_and_confs(&self.tgt)?;
            draft_ms += td.elapsed().as_secs_f64() * 1000.0;

            let p012 = confs[0] * confs[1] * confs[2];
            let k_ver = if opts.conf_thresh > 0.0 && p012 < opts.conf_thresh {
                m4_steps += 1;
                3usize
            } else {
                BLOCK_SIZE
            };
            drafted += k_ver;

            let tv = Instant::now();
            self.tgt.set_pos(pos)?;
            if k_ver == 3 {
                let ver_in = [anchor, draft_toks[0], draft_toks[1], draft_toks[2]];
                self.tgt.embed_tokens(&ver_in)?;
                self.tgt.ctx.launch_graph(g4)?;
            } else {
                let mut ver_in = [0i32; BLOCK_SIZE + 1];
                ver_in[0] = anchor;
                ver_in[1..].copy_from_slice(&draft_toks);
                self.tgt.embed_tokens(&ver_in)?;
                self.tgt.ctx.launch_graph(g8)?;
            }
            let tgt_toks = self.tgt.read_tokens(k_ver + 1)?;
            verify_ms += tv.elapsed().as_secs_f64() * 1000.0;

            let mut n_acc = 1usize;
            let mut next_anchor = tgt_toks[0];
            let mut done = false;
            for i in 0..=k_ver {
                let tt = tgt_toks[i];
                if tt == DEFAULT_EOS_ID {
                    stop_reason = "eos".to_string();
                    done = true;
                    break;
                }
                out_ids.push(tt);
                if out_ids.len() >= max_new {
                    done = true;
                    break;
                }
                if i < k_ver && tt == draft_toks[i] {
                    accepted += 1;
                    n_acc = i + 2;
                    continue;
                }
                n_acc = i + 1;
                next_anchor = tt;
                break;
            }
            if done {
                break;
            }
            let ti = Instant::now();
            self.dft.inject_ctx(&self.tgt, pos, n_acc)?;
            self.tgt.ctx.sync()?;
            inject_ms += ti.elapsed().as_secs_f64() * 1000.0;
            pos += n_acc as i32;
            anchor = next_anchor;

            // Automatic loop escape with exponential cooldown + per-request cap!
            let cooldown = 64usize << loop_escapes.min(4);
            let max_escapes = 12usize;
            if opts.loop_escape
                && loop_escapes < max_escapes
                && out_ids.len() >= last_escape_len + cooldown
                && detect_loop(&out_ids)
            {
                loop_escapes += 1;
                escape_remaining = opts.escape_burst;
                last_escape_len = out_ids.len();
            }
        }

        let wall_ms = t_wall.elapsed().as_secs_f64() * 1000.0;
        let text = self.decode(&out_ids)?;
        let mut clean_text = text;
        for s in &opts.stop_strings {
            if let Some(idx) = clean_text.find(s) {
                clean_text.truncate(idx);
                stop_reason = "stop".to_string();
            }
        }
        Ok(GenerateResult {
            tokens: out_ids.len(),
            text: clean_text,
            wall_ms,
            tps: out_ids.len() as f64 / (wall_ms / 1000.0).max(1e-6),
            stop_reason,
            steps,
            drafted,
            accepted,
            m4_steps,
            loop_escapes,
            draft_ms,
            verify_ms,
            inject_ms,
            prefill_ms,
        })
    }
}

impl Drop for SparkEngine {
    fn drop(&mut self) {
        let _ = self.tgt.ctx.set_current();
        for p in [
            self.d_recent, self.d_t_pm, self.d_t_pl, self.d_t_lse,
            self.d_comp_ids, self.d_comp_pr, self.d_comp_cnt,
        ] {
            self.tgt.ctx.free(p);
        }
        self.dft.destroy(&self.tgt);
    }
}
