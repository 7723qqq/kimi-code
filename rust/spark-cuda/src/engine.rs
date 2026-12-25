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

pub struct SparkEngine {
    pub tgt: SparkTargetEngine,
    pub dft: DSparkDraftEngine,
    tokenizer: Tokenizer,
    f_sample_gumbel: CuFunction,
    f_repeat_pen: CuFunction,
    d_recent: CuDevicePtr,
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
        let d_recent = tgt.ctx.alloc(512 * 4)?;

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

        Ok(Self {
            tgt,
            dft,
            tokenizer,
            f_sample_gumbel,
            f_repeat_pen,
            d_recent,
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
            if escape_remaining > 0 || opts.temperature > 0.01 {
                let tv = Instant::now();
                let temp = if escape_remaining > 0 { opts.escape_temp } else { opts.temperature };
                let pen = if escape_remaining > 0 { opts.repeat_penalty } else { 1.0 };
                self.tgt.set_pos(pos)?;
                self.tgt.embed_tokens(&[anchor])?;
                self.tgt.ctx.launch_graph(g1_cap)?;
                let tt = self.sample_stochastic_m1(&out_ids, temp, pen)?;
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
                if escape_remaining > 0 {
                    escape_remaining -= 1;
                }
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
        self.tgt.ctx.free(self.d_recent);
        self.dft.destroy(&self.tgt);
    }
}
