use std::path::Path;

use half::f16;
use tokenizers::Tokenizer;

use crate::engine::{PromptSegment, build_added_token_guards, encode_segments_with_tokenizer, softmax_scaled_f64};
use crate::gguf::{GgmlType, GgufFile, GgufValue};
use crate::gguf_writer::write_pointer_head_gguf;

const SPARK_BOS: &str = "<｜start▁of▁sentence｜>";
const SPARK_EOS: &str = "<｜end▁of▁sentence｜>";

#[derive(Clone, Debug)]
pub struct EncodedPointerPrompt {
    pub ids: Vec<i32>,
    pub opt_positions: Vec<usize>,
    pub decide_position: usize,
}

fn sanitize_pointer_field(input: &str) -> String {
    input
        .replace("<opt>", "[opt]")
        .replace("</opt>", "[/opt]")
        .replace("<decide>", "[decide]")
}

fn encode_piece(tokenizer: &Tokenizer, text: &str) -> Result<Vec<i32>, String> {
    let enc = tokenizer
        .encode(text, false)
        .map_err(|e| format!("pointer tokenize failed: {e}"))?;
    Ok(enc.get_ids().iter().map(|&id| id as i32).collect())
}

pub fn encode_pointer_prompt(
    tokenizer: &Tokenizer,
    state: &str,
    question: &str,
    options: &[String],
    max_seq_len: usize,
) -> Result<EncodedPointerPrompt, String> {
    if options.len() < 2 {
        return Err("pointer head requires at least 2 options".into());
    }
    let (guards, guard_ids) = build_added_token_guards(tokenizer);
    let sys_ids = encode_segments_with_tokenizer(
        tokenizer,
        &guards,
        &guard_ids,
        &[
            PromptSegment::Control(SPARK_BOS),
            PromptSegment::Control("<|System|>"),
            PromptSegment::Literal("\nyou are a helpful assistant.\n\nSelect the best option for the question."),
            PromptSegment::Control(SPARK_EOS),
            PromptSegment::Control(SPARK_BOS),
            PromptSegment::Control("<|User|>"),
        ],
    )?;
    let state_clean = sanitize_pointer_field(state);
    let state_ids = encode_segments_with_tokenizer(
        tokenizer,
        &guards,
        &guard_ids,
        &[PromptSegment::Literal(&state_clean)],
    )?;

    let mut suffix_ids = Vec::new();
    let q_header = format!("\n{}\n", sanitize_pointer_field(question));
    suffix_ids.extend_from_slice(&encode_segments_with_tokenizer(
        tokenizer,
        &guards,
        &guard_ids,
        &[PromptSegment::Literal(&q_header)],
    )?);

    let mut rel_opt_positions = Vec::with_capacity(options.len());
    for opt in options {
        let opt_txt = format!("<opt>{}</opt>", sanitize_pointer_field(opt));
        let toks = encode_segments_with_tokenizer(
            tokenizer,
            &guards,
            &guard_ids,
            &[PromptSegment::Literal(&opt_txt)],
        )?;
        if toks.is_empty() {
            return Err("pointer option tokenized empty".into());
        }
        suffix_ids.extend_from_slice(&toks);
        rel_opt_positions.push(suffix_ids.len() - 1);
        suffix_ids.extend_from_slice(&encode_piece(tokenizer, "\n")?);
    }
    let dec_toks = encode_piece(tokenizer, "<decide>")?;
    if dec_toks.is_empty() {
        return Err("<decide> tokenized empty".into());
    }
    suffix_ids.extend_from_slice(&dec_toks);
    let rel_decide_pos = suffix_ids.len() - 1;
    let tail_ids = encode_segments_with_tokenizer(
        tokenizer,
        &guards,
        &guard_ids,
        &[
            PromptSegment::Control(SPARK_EOS),
            PromptSegment::Control(SPARK_BOS),
            PromptSegment::Control("<|Bot|>"),
            PromptSegment::Control("</think>"),
        ],
    )?;
    suffix_ids.extend_from_slice(&tail_ids);

    let fixed_len = sys_ids.len() + suffix_ids.len();
    if fixed_len > max_seq_len {
        return Err(format!(
            "pointer prompt fixed segments ({fixed_len} toks) exceed max_seq_len ({max_seq_len})"
        ));
    }
    let allowed_state = max_seq_len - fixed_len;
    let kept_state: &[i32] = if state_ids.len() > allowed_state {
        &state_ids[state_ids.len() - allowed_state..]
    } else {
        &state_ids
    };

    let prefix_len = sys_ids.len() + kept_state.len();
    let mut ids = Vec::with_capacity(prefix_len + suffix_ids.len());
    ids.extend_from_slice(&sys_ids);
    ids.extend_from_slice(kept_state);
    ids.extend_from_slice(&suffix_ids);

    let opt_positions = rel_opt_positions.into_iter().map(|p| prefix_len + p).collect();
    let decide_position = prefix_len + rel_decide_pos;
    Ok(EncodedPointerPrompt {
        ids,
        opt_positions,
        decide_position,
    })
}

fn read_gguf_u64(gguf: &GgufFile, key: &str) -> Option<usize> {
    match gguf.kv.get(key) {
        Some(GgufValue::U64(v)) => Some(*v as usize),
        Some(GgufValue::I64(v)) if *v >= 0 => Some(*v as usize),
        _ => None,
    }
}

fn read_gguf_f32(gguf: &GgufFile, key: &str) -> Option<f32> {
    match gguf.kv.get(key) {
        Some(GgufValue::F64(v)) => Some(*v as f32),
        Some(GgufValue::U64(v)) => Some(*v as f32),
        Some(GgufValue::I64(v)) => Some(*v as f32),
        _ => None,
    }
}

fn decode_f32_tensor(ggml_type: GgmlType, raw: &[u8]) -> Result<Vec<f32>, String> {
    match ggml_type {
        GgmlType::F32 => Ok(raw
            .chunks_exact(4)
            .map(|c| f32::from_le_bytes(c.try_into().unwrap()))
            .collect()),
        GgmlType::F16 => Ok(raw
            .chunks_exact(2)
            .map(|c| f16::from_bits(u16::from_le_bytes(c.try_into().unwrap())).to_f32())
            .collect()),
        other => Err(format!("unsupported pointer head tensor dtype: {other:?}")),
    }
}

#[derive(Clone, Debug)]
pub struct PointerHead {
    pub hidden_size: usize,
    pub proj_dim: usize,
    pub temperature: f32,
    pub wq: Vec<f32>, // [proj_dim, hidden_size]
    pub wk: Vec<f32>, // [proj_dim, hidden_size]
}

impl PointerHead {
    pub fn load<P: AsRef<Path>>(path: P, expected_hidden: usize) -> Result<Self, String> {
        let mut gguf = GgufFile::open(path)?;
        if let Some(GgufValue::Str(ty)) = gguf.kv.get("general.type")
            && ty != "pointer_head"
        {
            return Err(format!("unexpected GGUF general.type='{ty}', expected 'pointer_head'"));
        }
        let (info_q, raw_q) = gguf.read_tensor_bytes("pointer.wq.weight")?;
        let (info_k, raw_k) = gguf.read_tensor_bytes("pointer.wk.weight")?;
        if info_q.dims.len() != 2 || info_k.dims.len() != 2 || info_q.dims != info_k.dims {
            return Err(format!(
                "pointer head tensor dims mismatch: wq={:?} wk={:?}",
                info_q.dims, info_k.dims
            ));
        }
        let hidden_size = info_q.dims[0];
        let proj_dim = info_q.dims[1];
        if hidden_size != expected_hidden || proj_dim == 0 {
            return Err(format!(
                "pointer head shape [{hidden_size}, {proj_dim}] incompatible with hidden_size={expected_hidden}"
            ));
        }
        if let Some(meta_h) = read_gguf_u64(&gguf, "pointer.hidden_size")
            && meta_h != hidden_size
        {
            return Err(format!("pointer.hidden_size {meta_h} != tensor dim {hidden_size}"));
        }
        if let Some(meta_d) = read_gguf_u64(&gguf, "pointer.proj_dim")
            && meta_d != proj_dim
        {
            return Err(format!("pointer.proj_dim {meta_d} != tensor dim {proj_dim}"));
        }
        let temperature = read_gguf_f32(&gguf, "pointer.temperature").unwrap_or(1.0);
        if !temperature.is_finite() || temperature <= 0.0 {
            return Err(format!("invalid pointer.temperature: {temperature}"));
        }
        let wq = decode_f32_tensor(info_q.ggml_type, &raw_q)?;
        let wk = decode_f32_tensor(info_k.ggml_type, &raw_k)?;
        if wq.iter().chain(wk.iter()).any(|v| !v.is_finite()) {
            return Err("pointer head contains non-finite weights".into());
        }
        Ok(Self {
            hidden_size,
            proj_dim,
            temperature,
            wq,
            wk,
        })
    }

    pub fn save<P: AsRef<Path>>(&self, path: P) -> Result<(), String> {
        write_pointer_head_gguf(
            path,
            self.hidden_size,
            self.proj_dim,
            self.temperature,
            &self.wq,
            &self.wk,
        )
    }

    pub fn score_raw(&self, h_decide: &[f32], h_opts: &[Vec<f32>]) -> Result<Vec<f32>, String> {
        if h_decide.len() != self.hidden_size {
            return Err(format!("h_decide len {} != {}", h_decide.len(), self.hidden_size));
        }
        if h_opts.is_empty() {
            return Err("pointer head requires at least 1 option".into());
        }
        let d = self.proj_dim;
        let h = self.hidden_size;
        let scale = 1.0f64 / (d as f64).sqrt();
        let mut q = vec![0.0f64; d];
        for r in 0..d {
            let row = &self.wq[r * h..(r + 1) * h];
            let mut acc = 0.0f64;
            for c in 0..h {
                acc += (row[c] as f64) * (h_decide[c] as f64);
            }
            q[r] = acc;
        }
        let mut scores = Vec::with_capacity(h_opts.len());
        for opt_h in h_opts {
            if opt_h.len() != h {
                return Err(format!("h_opt len {} != {h}", opt_h.len()));
            }
            let mut dot = 0.0f64;
            for r in 0..d {
                let row = &self.wk[r * h..(r + 1) * h];
                let mut k_r = 0.0f64;
                for c in 0..h {
                    k_r += (row[c] as f64) * (opt_h[c] as f64);
                }
                dot += q[r] * k_r;
            }
            scores.push((dot * scale) as f32);
        }
        Ok(scores)
    }

    pub fn decide(
        &self,
        h_decide: &[f32],
        h_opts: &[Vec<f32>],
        temp_override: Option<f64>,
    ) -> Result<(Vec<f32>, Vec<f64>, usize, f64), String> {
        let scores = self.score_raw(h_decide, h_opts)?;
        let temp = temp_override.unwrap_or(self.temperature as f64);
        let scores_f64: Vec<f64> = scores.iter().map(|&s| s as f64).collect();
        let probs = softmax_scaled_f64(&scores_f64, temp);
        let mut selected = 0usize;
        for (i, &p) in probs.iter().enumerate().skip(1) {
            if p > probs[selected] {
                selected = i;
            }
        }
        let confidence = probs[selected];
        Ok((scores, probs, selected, confidence))
    }
}

pub struct PointerHeadTrainer {
    pub head: PointerHead,
    pub dwq: Vec<f32>,
    pub dwk: Vec<f32>,
    mwq: Vec<f32>,
    vwq: Vec<f32>,
    mwk: Vec<f32>,
    vwk: Vec<f32>,
    adam_step: u64,
}

impl PointerHeadTrainer {
    pub fn new(hidden_size: usize, proj_dim: usize, seed: u64) -> Self {
        let n = hidden_size * proj_dim;
        let bound = (1.0f32 / (hidden_size as f32)).sqrt();
        let mut state = seed.wrapping_add(0x9e3779b97f4a7c15);
        let mut next_sym = || -> f32 {
            state = state.wrapping_add(0x9e3779b97f4a7c15);
            let mut z = state;
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
            z ^= z >> 31;
            let u = ((z >> 40) as f32) * (1.0 / 16777216.0);
            (u * 2.0 - 1.0) * bound
        };
        let wq: Vec<f32> = (0..n).map(|_| next_sym()).collect();
        let wk: Vec<f32> = (0..n).map(|_| next_sym()).collect();
        Self {
            head: PointerHead {
                hidden_size,
                proj_dim,
                temperature: 1.0,
                wq,
                wk,
            },
            dwq: vec![0.0; n],
            dwk: vec![0.0; n],
            mwq: vec![0.0; n],
            vwq: vec![0.0; n],
            mwk: vec![0.0; n],
            vwk: vec![0.0; n],
            adam_step: 0,
        }
    }

    pub fn zero_grads(&mut self) {
        self.dwq.fill(0.0);
        self.dwk.fill(0.0);
    }

    pub fn forward_backward(
        &mut self,
        h_decide: &[f32],
        h_opts: &[Vec<f32>],
        target_idx: usize,
        loss_scale: f32,
    ) -> Result<(f32, Vec<f32>, Vec<f32>, Vec<Vec<f32>>), String> {
        let h = self.head.hidden_size;
        let d = self.head.proj_dim;
        if h_decide.len() != h || target_idx >= h_opts.len() {
            return Err("invalid pointer head forward_backward inputs".into());
        }
        let scale = 1.0f64 / (d as f64).sqrt();
        let mut q = vec![0.0f64; d];
        for r in 0..d {
            let row = &self.head.wq[r * h..(r + 1) * h];
            let mut acc = 0.0f64;
            for c in 0..h {
                acc += (row[c] as f64) * (h_decide[c] as f64);
            }
            q[r] = acc;
        }
        let mut keys = Vec::with_capacity(h_opts.len());
        let mut scores = Vec::with_capacity(h_opts.len());
        for opt_h in h_opts {
            if opt_h.len() != h {
                return Err(format!("h_opt len {} != {h}", opt_h.len()));
            }
            let mut k_vec = vec![0.0f64; d];
            let mut dot = 0.0f64;
            for r in 0..d {
                let row = &self.head.wk[r * h..(r + 1) * h];
                let mut acc = 0.0f64;
                for c in 0..h {
                    acc += (row[c] as f64) * (opt_h[c] as f64);
                }
                k_vec[r] = acc;
                dot += q[r] * acc;
            }
            keys.push(k_vec);
            scores.push(dot * scale);
        }
        let max_s = scores.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let sum_e: f64 = scores.iter().map(|s| (s - max_s).exp()).sum();
        let lse = max_s + sum_e.ln();
        let loss = (lse - scores[target_idx]) as f32;
        let scores_f32: Vec<f32> = scores.iter().map(|&s| s as f32).collect();

        if loss_scale == 0.0 {
            return Ok((loss, scores_f32, vec![0.0; h], vec![vec![0.0; h]; h_opts.len()]));
        }

        let ls = loss_scale as f64;
        let mut d_q = vec![0.0f64; d];
        let mut d_h_opts = Vec::with_capacity(h_opts.len());
        for (j, (opt_h, k_vec)) in h_opts.iter().zip(keys.iter()).enumerate() {
            let p_j = (scores[j] - lse).exp();
            let d_s = ls * (p_j - if j == target_idx { 1.0 } else { 0.0 });
            let d_s_sc = d_s * scale;
            let mut d_h_opt = vec![0.0f32; h];
            for r in 0..d {
                d_q[r] += d_s_sc * k_vec[r];
                let d_k_r = d_s_sc * q[r];
                let w_row = &self.head.wk[r * h..(r + 1) * h];
                let dw_row = &mut self.dwk[r * h..(r + 1) * h];
                for c in 0..h {
                    dw_row[c] += (d_k_r * (opt_h[c] as f64)) as f32;
                    d_h_opt[c] += (d_k_r * (w_row[c] as f64)) as f32;
                }
            }
            d_h_opts.push(d_h_opt);
        }

        let mut d_h_decide = vec![0.0f32; h];
        for r in 0..d {
            let dq_r = d_q[r];
            let w_row = &self.head.wq[r * h..(r + 1) * h];
            let dw_row = &mut self.dwq[r * h..(r + 1) * h];
            for c in 0..h {
                dw_row[c] += (dq_r * (h_decide[c] as f64)) as f32;
                d_h_decide[c] += (dq_r * (w_row[c] as f64)) as f32;
            }
        }
        Ok((loss, scores_f32, d_h_decide, d_h_opts))
    }

    pub fn step_adamw(&mut self, lr: f32, weight_decay: f32, max_grad_norm: f32) -> f32 {
        let mut norm2 = 0.0f64;
        for &g in self.dwq.iter().chain(self.dwk.iter()) {
            norm2 += (g as f64) * (g as f64);
        }
        let gnorm = norm2.sqrt() as f32;
        let gscale = if max_grad_norm > 0.0 && gnorm > max_grad_norm {
            max_grad_norm / (gnorm + 1e-6)
        } else {
            1.0
        };
        self.adam_step += 1;
        let b1 = 0.9f32;
        let b2 = 0.999f32;
        let eps = 1e-8f32;
        let bc1_inv = 1.0f32 / (1.0f32 - b1.powi(self.adam_step as i32));
        let bc2_inv = 1.0f32 / (1.0f32 - b2.powi(self.adam_step as i32));
        for (p, g, m, v) in [
            (&mut self.head.wq, &mut self.dwq, &mut self.mwq, &mut self.vwq),
            (&mut self.head.wk, &mut self.dwk, &mut self.mwk, &mut self.vwk),
        ] {
            for i in 0..p.len() {
                let gv = g[i] * gscale;
                let mv = b1 * m[i] + (1.0 - b1) * gv;
                let vv = b2 * v[i] + (1.0 - b2) * gv * gv;
                m[i] = mv;
                v[i] = vv;
                let mut pv = p[i];
                if weight_decay > 0.0 {
                    pv *= 1.0 - lr * weight_decay;
                }
                pv -= lr * (mv * bc1_inv) / ((vv * bc2_inv).sqrt() + eps);
                p[i] = pv;
                g[i] = 0.0;
            }
        }
        gnorm
    }
}

pub fn fit_temperature(samples: &[(Vec<f32>, usize)]) -> f32 {
    if samples.is_empty() {
        return 1.0;
    }
    let nll_at = |temp: f64| -> f64 {
        let inv_t = 1.0 / temp;
        let mut total = 0.0f64;
        for (scores, gold) in samples {
            if *gold >= scores.len() {
                continue;
            }
            let max_s = scores
                .iter()
                .map(|&s| (s as f64) * inv_t)
                .fold(f64::NEG_INFINITY, f64::max);
            let sum_e: f64 = scores.iter().map(|&s| ((s as f64) * inv_t - max_s).exp()).sum();
            total += max_s + sum_e.ln() - (scores[*gold] as f64) * inv_t;
        }
        total / (samples.len() as f64)
    };
    let lo_log = (0.1f64).ln();
    let hi_log = (10.0f64).ln();
    let steps = 40usize;
    let mut best_log = 0.0f64;
    let mut best_nll = nll_at(1.0);
    for i in 0..=steps {
        let lt = lo_log + (hi_log - lo_log) * (i as f64) / (steps as f64);
        let nll = nll_at(lt.exp());
        if nll < best_nll {
            best_nll = nll;
            best_log = lt;
        }
    }
    let delta = (hi_log - lo_log) / (steps as f64);
    let mut a = (best_log - delta).max(lo_log);
    let mut b = (best_log + delta).min(hi_log);
    let phi = 0.5 * (5.0f64.sqrt() - 1.0);
    for _ in 0..32 {
        let c = b - phi * (b - a);
        let d = a + phi * (b - a);
        if nll_at(c.exp()) < nll_at(d.exp()) {
            b = d;
        } else {
            a = c;
        }
    }
    (0.5 * (a + b)).exp().clamp(0.1, 10.0) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrips_pointer_head_gguf_and_matches_finite_diff() {
        let mut tr = PointerHeadTrainer::new(8, 4, 7);
        let h_dec = vec![0.2, -0.5, 0.9, 0.1, -0.3, 0.7, 0.4, -0.2];
        let h_opts = vec![
            vec![0.1, 0.6, -0.2, 0.4, 0.5, -0.1, 0.3, 0.2],
            vec![-0.4, 0.2, 0.8, -0.3, 0.1, 0.6, -0.5, 0.3],
            vec![0.7, -0.1, 0.3, 0.5, -0.6, 0.2, 0.1, -0.4],
        ];
        tr.zero_grads();
        let (loss, _, d_hd, d_ho) = tr.forward_backward(&h_dec, &h_opts, 1, 1.0).unwrap();
        let eps = 1e-4f32;
        for i in 0..tr.head.wq.len() {
            let orig = tr.head.wq[i];
            tr.head.wq[i] = orig + eps;
            let (lp, _, _, _) = tr.forward_backward(&h_dec, &h_opts, 1, 0.0).unwrap();
            tr.head.wq[i] = orig - eps;
            let (lm, _, _, _) = tr.forward_backward(&h_dec, &h_opts, 1, 0.0).unwrap();
            tr.head.wq[i] = orig;
            let num = (lp - lm) / (2.0 * eps);
            assert!((num - tr.dwq[i]).abs() < 2e-3, "dwq[{i}] num={num} ana={}", tr.dwq[i]);
        }
        for i in 0..tr.head.wk.len() {
            let orig = tr.head.wk[i];
            tr.head.wk[i] = orig + eps;
            let (lp, _, _, _) = tr.forward_backward(&h_dec, &h_opts, 1, 0.0).unwrap();
            tr.head.wk[i] = orig - eps;
            let (lm, _, _, _) = tr.forward_backward(&h_dec, &h_opts, 1, 0.0).unwrap();
            tr.head.wk[i] = orig;
            let num = (lp - lm) / (2.0 * eps);
            assert!((num - tr.dwk[i]).abs() < 2e-3, "dwk[{i}] num={num} ana={}", tr.dwk[i]);
        }
        for i in 0..h_dec.len() {
            let mut hp = h_dec.clone();
            let mut hm = h_dec.clone();
            hp[i] += eps;
            hm[i] -= eps;
            let (lp, _, _, _) = tr.forward_backward(&hp, &h_opts, 1, 0.0).unwrap();
            let (lm, _, _, _) = tr.forward_backward(&hm, &h_opts, 1, 0.0).unwrap();
            let num = (lp - lm) / (2.0 * eps);
            assert!((num - d_hd[i]).abs() < 2e-3, "d_hd[{i}] num={num} ana={}", d_hd[i]);
        }
        for j in 0..h_opts.len() {
            for i in 0..h_opts[j].len() {
                let mut hop = h_opts.clone();
                let mut hom = h_opts.clone();
                hop[j][i] += eps;
                hom[j][i] -= eps;
                let (lp, _, _, _) = tr.forward_backward(&h_dec, &hop, 1, 0.0).unwrap();
                let (lm, _, _, _) = tr.forward_backward(&h_dec, &hom, 1, 0.0).unwrap();
                let num = (lp - lm) / (2.0 * eps);
                assert!((num - d_ho[j][i]).abs() < 2e-3, "d_ho[{j}][{i}] num={num} ana={}", d_ho[j][i]);
            }
        }
        assert!(loss > 0.0);

        let dir = std::env::temp_dir().join(format!("kimi-ptr-test-{}.gguf", std::process::id()));
        tr.head.temperature = 2.19;
        tr.head.save(&dir).unwrap();
        let loaded = PointerHead::load(&dir, 8).unwrap();
        let _ = std::fs::remove_file(&dir);
        assert_eq!(loaded.hidden_size, 8);
        assert_eq!(loaded.proj_dim, 4);
        assert!((loaded.temperature - 2.19).abs() < 1e-6);
        assert_eq!(loaded.wq, tr.head.wq);
        assert_eq!(loaded.wk, tr.head.wk);
    }

    #[test]
    fn temperature_calibration_softens_overconfident_errors() {
        let samples = vec![
            (vec![4.0, 0.0], 0),
            (vec![0.0, 4.0], 1),
            (vec![4.0, 0.0], 1),
            (vec![0.0, 4.0], 0),
            (vec![3.5, 0.0], 0),
            (vec![3.5, 0.0], 1),
        ];
        let t = fit_temperature(&samples);
        assert!(t > 2.0, "expected T > 2.0 for overconfident errors, got {t}");
    }
}
