use super::*;

pub fn softmax_scaled_f64(logits: &[f64], temp_scale: f64) -> Vec<f64> {
    let scale = if temp_scale > 0.0 && temp_scale.is_finite() {
        temp_scale
    } else {
        1.0
    };
    let max_l = logits
        .iter()
        .copied()
        .fold(f64::NEG_INFINITY, f64::max)
        / scale;
    let exps: Vec<f64> = logits.iter().map(|v| ((*v / scale) - max_l).exp()).collect();
    let sum: f64 = exps.iter().sum();
    if sum <= 0.0 || !sum.is_finite() {
        let u = 1.0 / (logits.len().max(1) as f64);
        return vec![u; logits.len()];
    }
    exps.into_iter().map(|e| e / sum).collect()
}


impl SparkEngine {
    pub(super) fn read_logits_row(&self, row_idx: usize) -> Result<Vec<f32>, String> {
        let mut row_b = vec![0u8; VOCAB * 4];
        self.tgt
            .ctx
            .dtoh_sync(&mut row_b, self.tgt.d_logits + (row_idx * VOCAB * 4) as u64)?;
        Ok(row_b
            .chunks_exact(4)
            .map(|c| f32::from_le_bytes(c.try_into().unwrap()))
            .collect())
    }


    pub fn logits(&mut self, prompt: &str) -> Result<Vec<f32>, String> {
        self.tgt.ctx.set_current()?;
        self.calls = self.calls.saturating_add(1);
        let prompt_ids = self.encode(prompt)?;
        if prompt_ids.is_empty() {
            return Err("empty prompt".into());
        }
        let max_in = self.max_ctx.saturating_sub(1);
        let ids = truncate_preserving_system(&prompt_ids, max_in, DEFAULT_EOS_ID);
        let (_, last_m, _, _) = self.prefill_cached(&ids, false)?;
        self.read_logits_row(last_m - 1)
    }

    pub fn decide_candidates(
        &mut self,
        prompt: &str,
        candidates: &[String],
        temp_scale: f64,
    ) -> Result<(Vec<f32>, Vec<f64>, usize, f64), String> {
        let prompt_ids = self.encode(prompt)?;
        self.decide_candidates_ids(prompt_ids, candidates, temp_scale)
    }

    pub fn decide_candidates_segments(
        &mut self,
        segments: &[PromptSegment<'_>],
        candidates: &[String],
        temp_scale: f64,
    ) -> Result<(Vec<f32>, Vec<f64>, usize, f64), String> {
        let prompt_ids = self.encode_segments(segments)?;
        self.decide_candidates_ids(prompt_ids, candidates, temp_scale)
    }

    pub(super) fn decide_candidates_ids(
        &mut self,
        prompt_ids: Vec<i32>,
        candidates: &[String],
        temp_scale: f64,
    ) -> Result<(Vec<f32>, Vec<f64>, usize, f64), String> {
        if candidates.is_empty() {
            return Err("No candidate tokens provided".into());
        }
        let mut cand_ids = Vec::with_capacity(candidates.len());
        for cand in candidates {
            let toks = self.encode(cand)?;
            let id = *toks
                .last()
                .ok_or_else(|| format!("Candidate token '{cand}' tokenized empty"))?;
            if (id as usize) >= VOCAB || id < 0 {
                return Err("Candidate token ID out of vocabulary range".into());
            }
            cand_ids.push(id as usize);
        }
        self.tgt.ctx.set_current()?;
        self.calls = self.calls.saturating_add(1);
        if prompt_ids.is_empty() {
            return Err("empty prompt".into());
        }
        let max_in = self.max_ctx.saturating_sub(1);
        let ids = truncate_preserving_system(&prompt_ids, max_in, DEFAULT_EOS_ID);
        let (_, last_m, _, _) = self.prefill_cached(&ids, false)?;
        let row_base = self.tgt.d_logits + ((last_m - 1) * VOCAB * 4) as u64;
        let mut selected_logits = Vec::with_capacity(cand_ids.len());
        let mut buf = [0u8; 4];
        for id in cand_ids {
            self.tgt.ctx.dtoh_sync(&mut buf, row_base + (id * 4) as u64)?;
            selected_logits.push(f32::from_le_bytes(buf));
        }
        let logits_f64: Vec<f64> = selected_logits.iter().map(|&v| f64::from(v)).collect();
        let probs = softmax_scaled_f64(&logits_f64, temp_scale);
        let mut best_idx = 0usize;
        for (idx, &p) in probs.iter().enumerate().skip(1) {
            if p > probs[best_idx] {
                best_idx = idx;
            }
        }
        let conf = probs[best_idx];
        Ok((selected_logits, probs, best_idx, conf))
    }


    pub fn decide_pointer(
        &mut self,
        head_name: &str,
        state: &str,
        question: &str,
        options: &[String],
    ) -> Result<(Vec<f32>, Vec<f64>, usize, f64, f32), String> {
        if !self.pointer_heads.contains_key(head_name) {
            return Err(format!("Pointer head not loaded: {head_name}"));
        }
        self.tgt.ctx.set_current()?;
        self.calls = self.calls.saturating_add(1);
        let max_in = self.max_ctx.saturating_sub(1);
        let enc = encode_pointer_prompt(&self.tokenizer, state, question, options, max_in)?;
        let mut need_rows = enc.opt_positions.clone();
        need_rows.push(enc.decide_position);
        let (mut rows, _, _) = self.prefill_cached_collect_norm_rows(&enc.ids, &need_rows)?;
        let h_decide = rows.pop().ok_or("missing decide hidden state")?;
        let head = self.pointer_heads.get(head_name).unwrap();
        let (scores, probs, selected, conf) = head.decide(&h_decide, &rows, None)?;
        Ok((scores, probs, selected, conf, head.temperature))
    }

    pub fn decide_noul(
        &mut self,
        state: &str,
        question: &str,
        false_label: &str,
        true_label: &str,
        temp_scale: f64,
        debias: bool,
    ) -> Result<(Vec<f64>, usize, f64), String> {
        let fmt_prompt_ids = |eng: &Self, t1: &str, t2: &str| {
            eng.encode_segments(&[
                PromptSegment::Control(SPARK_BOS),
                PromptSegment::Control("<|System|>"),
                PromptSegment::Literal("\nyou are a helpful assistant.\n\nBinary classifier. Output exactly one label from the final line."),
                PromptSegment::Control(SPARK_EOS),
                PromptSegment::Control(SPARK_BOS),
                PromptSegment::Control("<|User|>"),
                PromptSegment::Literal(state),
                PromptSegment::Literal("\n"),
                PromptSegment::Literal(question),
                PromptSegment::Literal("\nAnswer "),
                PromptSegment::Literal(t1),
                PromptSegment::Literal(" or "),
                PromptSegment::Literal(t2),
                PromptSegment::Literal("."),
                PromptSegment::Control(SPARK_EOS),
                PromptSegment::Control(SPARK_BOS),
                PromptSegment::Control("<|Bot|>"),
                PromptSegment::Control("</think>"),
            ])
        };
        let p_fwd_ids = fmt_prompt_ids(self, true_label, false_label)?;
        let cands = [false_label.to_string(), true_label.to_string()];
        let (logits_fwd, probs_fwd, _, _) =
            self.decide_candidates_ids(p_fwd_ids, &cands, temp_scale)?;
        if !debias {
            let sel = if probs_fwd[1] >= probs_fwd[0] { 1 } else { 0 };
            let conf = probs_fwd[sel];
            return Ok((probs_fwd, sel, conf));
        }
        let p_rev_ids = fmt_prompt_ids(self, false_label, true_label)?;
        let (logits_rev, _, _, _) = self.decide_candidates_ids(p_rev_ids, &cands, temp_scale)?;
        let avg_logits = [
            0.5 * (f64::from(logits_fwd[0]) + f64::from(logits_rev[0])),
            0.5 * (f64::from(logits_fwd[1]) + f64::from(logits_rev[1])),
        ];
        let probs = softmax_scaled_f64(&avg_logits, temp_scale);
        let sel = if probs[1] >= probs[0] { 1 } else { 0 };
        let conf = probs[sel];
        Ok((probs, sel, conf))
    }

}
