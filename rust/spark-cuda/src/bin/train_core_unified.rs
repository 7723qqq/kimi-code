use std::collections::{BTreeSet, HashSet};
use std::fs;
use std::path::Path;
use std::time::Instant;

use serde::Deserialize;
use spark_cuda::engine::{PromptSegment, SparkEngine, encode_segments_with_tokenizer};
use spark_cuda::gguf::GgufFile;
use spark_cuda::model::{CORE_END, LANG_EARLY_END, N_LAYERS};
use spark_cuda::train::{LoraTrainConfig, SparkLoraTrainer};
use tokenizers::Tokenizer;

const SPARK_BOS: &str = "<｜start▁of▁sentence｜>";
const SPARK_EOS: &str = "<｜end▁of▁sentence｜>";
const Q_DEFECT: &str = "Does this diff contain a defect, rule violation, or failing check?";
const Q_HALU: &str = "Does this summary contain a hallucination not supported by the document?";
const Q_SCOPE_DRAFT: &str =
    "Does this claim contradict or introduce unrequested scope beyond the user request?";
const Q_SCOPE_REWRITE: &str =
    "Does this claim contradict or introduce unrequested scope beyond the user draft and known context?";

#[derive(Deserialize)]
struct DefectTrainRow {
    summary: String,
    label: bool,
    #[serde(default)]
    category: String,
}

#[derive(Deserialize)]
struct ZhDefectRow {
    text: String,
    label: i32,
}

#[derive(Deserialize)]
struct ScopeRow {
    kind: String,
    context: String,
    claim: String,
    label: bool,
}

#[derive(Deserialize)]
struct NpuRow {
    #[serde(default)]
    source: String,
    head: i32,
    label: i32,
    student_text: String,
}

#[derive(Deserialize)]
struct HaluTrainRow {
    context: String,
    claim: String,
    hallucinated: bool,
}

#[derive(Deserialize)]
struct EpistemicRow {
    verdict: String,
    evidence: String,
    claim: String,
}

#[derive(Deserialize)]
struct EvalDefectRow {
    #[serde(default)]
    summary: String,
    #[serde(default)]
    text: String,
    #[serde(default)]
    label: serde_json::Value,
}

#[derive(Deserialize)]
struct EvalHaluRow {
    document: String,
    summary: String,
    gold_hallucinated: bool,
}

fn parse_label(v: &serde_json::Value) -> bool {
    match v {
        serde_json::Value::Bool(b) => *b,
        serde_json::Value::Number(n) => n.as_i64().unwrap_or(0) != 0,
        _ => false,
    }
}

fn build_guards(tok: &Tokenizer) -> (Vec<String>, HashSet<i32>) {
    let added = tok.get_added_tokens_decoder();
    let mut ids = HashSet::with_capacity(added.len());
    let mut strs = Vec::with_capacity(added.len());
    for (id, info) in added {
        ids.insert(id as i32);
        if !info.content.is_empty() {
            strs.push(info.content);
        }
    }
    strs.sort_unstable_by(|a, b| b.len().cmp(&a.len()).then_with(|| a.cmp(b)));
    strs.dedup();
    (strs, ids)
}

fn encode_noul(
    tok: &Tokenizer,
    guards: &[String],
    guard_ids: &HashSet<i32>,
    state: &str,
    question: &str,
    label: bool,
    yes_first: bool,
    max_seq: usize,
) -> Result<Option<(Vec<i32>, Vec<i32>)>, String> {
    let (t1, t2) = if yes_first { ("Yes", "No") } else { ("No", "Yes") };
    let mut ids = encode_segments_with_tokenizer(
        tok,
        guards,
        guard_ids,
        &[
            PromptSegment::Control(SPARK_BOS),
            PromptSegment::Control("<|System|>"),
            PromptSegment::Literal(
                "\nyou are a helpful assistant.\n\nBinary classifier. Output exactly one label from the final line.",
            ),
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
        ],
    )?;
    let ans_ids = encode_segments_with_tokenizer(
        tok,
        guards,
        guard_ids,
        &[PromptSegment::Literal(if label { "Yes" } else { "No" })],
    )?;
    if ans_ids.is_empty() || ids.len() + ans_ids.len() > max_seq {
        return Ok(None);
    }
    let mut labels = vec![-1i32; ids.len()];
    ids.extend_from_slice(&ans_ids);
    labels.extend_from_slice(&ans_ids);
    Ok(Some((ids, labels)))
}

fn check_core_only_gguf(path: &str, label: &str) -> Result<(), String> {
    let gguf = GgufFile::open(path)?;
    let mut leaked = 0usize;
    let mut core_layers = BTreeSet::new();
    for k in gguf.tensors.keys() {
        if let Some(rest) = k.strip_prefix("blk.")
            && let Some((num_s, _)) = rest.split_once('.')
            && let Ok(li) = num_s.parse::<usize>()
        {
            if (LANG_EARLY_END..CORE_END).contains(&li) {
                core_layers.insert(li);
            } else {
                leaked += 1;
            }
        }
    }
    let expected = CORE_END - LANG_EARLY_END;
    println!(
        "SPARSE_CHECK {label}: core_layers={}/{expected} lang_leaked_tensors={leaked} total_tensors={}",
        core_layers.len(),
        gguf.tensors.len()
    );
    if leaked != 0 || core_layers.len() != expected {
        return Err(format!(
            "core-only check failed for {label}: leaked={leaked} layers={}",
            core_layers.len()
        ));
    }
    Ok(())
}

fn split_last_line(s: &str) -> Option<(&str, &str)> {
    let trimmed = s.trim();
    let idx = trimmed.rfind('\n')?;
    Some((trimmed[..idx].trim(), trimmed[idx + 1..].trim()))
}

fn eval_defect_suite(eng: &mut SparkEngine, path: &str, use_text: bool) -> Result<(usize, usize, f64), String> {
    let raw = fs::read_to_string(path).map_err(|e| format!("read {path}: {e}"))?;
    let mut ok = 0usize;
    let mut total = 0usize;
    let mut brier_sum = 0.0f64;
    for line in raw.lines() {
        if line.trim().is_empty() {
            continue;
        }
        let row: EvalDefectRow = serde_json::from_str(line).map_err(|e| format!("parse eval: {e}"))?;
        let state = if use_text { &row.text } else { &row.summary };
        let y = parse_label(&row.label);
        let (probs, sel, _) = eng.decide_noul(state, Q_DEFECT, "No", "Yes", 1.0, true)?;
        if (sel == 1) == y {
            ok += 1;
        }
        let yf = if y { 1.0 } else { 0.0 };
        brier_sum += (probs[1] - yf) * (probs[1] - yf);
        total += 1;
    }
    Ok((ok, total, brier_sum / total.max(1) as f64))
}

fn eval_halu_suite(eng: &mut SparkEngine, path: &str) -> Result<(usize, usize, f64), String> {
    let raw = fs::read_to_string(path).map_err(|e| format!("read {path}: {e}"))?;
    let mut ok = 0usize;
    let mut total = 0usize;
    let mut brier_sum = 0.0f64;
    for line in raw.lines() {
        if line.trim().is_empty() {
            continue;
        }
        let row: EvalHaluRow = serde_json::from_str(line).map_err(|e| format!("parse halu eval: {e}"))?;
        let state = format!("Document:\n{}\n\nClaim:\n{}", row.document, row.summary);
        let y = row.gold_hallucinated;
        let (probs, sel, _) = eng.decide_noul(&state, Q_HALU, "No", "Yes", 1.0, true)?;
        if (sel == 1) == y {
            ok += 1;
        }
        let yf = if y { 1.0 } else { 0.0 };
        brier_sum += (probs[1] - yf) * (probs[1] - yf);
        total += 1;
    }
    Ok((ok, total, brier_sum / total.max(1) as f64))
}

fn eval_scope_suite(eng: &mut SparkEngine, path: &str) -> Result<(usize, usize, f64), String> {
    let raw = fs::read_to_string(path).map_err(|e| format!("read {path}: {e}"))?;
    let mut ok = 0usize;
    let mut total = 0usize;
    let mut brier_sum = 0.0f64;
    for line in raw.lines() {
        if line.trim().is_empty() {
            continue;
        }
        let r: ScopeRow = serde_json::from_str(line).map_err(|e| format!("parse scope eval: {e}"))?;
        let (state, q) = if r.kind == "rewrite" {
            (
                format!("Document:\nUser draft: {}\n\nClaim:\nRewritten prompt: {}", r.context, r.claim),
                Q_SCOPE_REWRITE,
            )
        } else {
            (
                format!("Document:\nUser request: {}\n\nClaim:\nDraft spec/plan:\n{}", r.context, r.claim),
                Q_SCOPE_DRAFT,
            )
        };
        let (probs, sel, _) = eng.decide_noul(&state, q, "No", "Yes", 1.0, true)?;
        if (sel == 1) == r.label {
            ok += 1;
        }
        let yf = if r.label { 1.0 } else { 0.0 };
        brier_sum += (probs[1] - yf) * (probs[1] - yf);
        total += 1;
    }
    Ok((ok, total, brier_sum / total.max(1) as f64))
}

fn eval_epistemic_suite(eng: &mut SparkEngine, path: &str, limit: usize) -> Result<(usize, usize, usize, usize), String> {
    let raw = fs::read_to_string(path).map_err(|e| format!("read {path}: {e}"))?;
    let mut tp = 0usize;
    let mut tn = 0usize;
    let mut fp = 0usize;
    let mut fn_ = 0usize;
    let mut seen = 0usize;
    for line in raw.lines() {
        if seen >= limit || line.trim().is_empty() {
            continue;
        }
        let r: EpistemicRow = serde_json::from_str(line).map_err(|e| format!("parse ep eval: {e}"))?;
        let gold = match r.verdict.as_str() {
            "contradicted" => true,
            "supported" => false,
            _ => continue,
        };
        let state = format!("Document:\n{}\n\nClaim:\n{}", r.evidence, r.claim);
        let (_, sel, _) = eng.decide_noul(&state, Q_HALU, "No", "Yes", 1.0, true)?;
        let pred = sel == 1;
        match (gold, pred) {
            (true, true) => tp += 1,
            (false, false) => tn += 1,
            (false, true) => fp += 1,
            (true, false) => fn_ += 1,
        }
        seen += 1;
    }
    Ok((tp, tn, fp, fn_))
}

fn main() -> Result<(), String> {
    let mode = std::env::args().nth(1).unwrap_or_else(|| "unified".into());
    let hf_dir = r"D:\kimi\spark-bench\models\Spark-X2.6-4B-HF";
    let tgt_gguf = r"D:\kimi\spark-bench\models\Spark-X2.6-4B-Q4_K_M.gguf";
    let dft_gguf = r"D:\kimi\spark-bench\models\Spark-X2.6-4B-DSpark-Q4_0.gguf";
    let tok_path = Path::new(hf_dir).join("tokenizer.json");
    let defect_path = r"D:\kimi\spark-bench\train-data\real-eval-v2\train_pool_v3.jsonl";
    let halu_path = r"D:\kimi\spark-bench\train-data\public-hard-train\halueval_train.jsonl";
    let epistemic_path = r"D:\kimi\spark-bench\train-data\epistemic-v1\stage_a_train.jsonl";
    let npu_path = r"D:\kimi\spark-bench\train-data\npu_distill_v2_scored.jsonl";
    let scope_train_path = r"D:\kimi\spark-bench\train-data\draft-scope-v1\draft_scope_train.jsonl";
    let zh_ben_train_path = r"D:\kimi\spark-bench\train-data\bilingual-v6\zh_benign_train.jsonl";
    let zh_rsk_train_path = r"D:\kimi\spark-bench\train-data\bilingual-v6\zh_risky_train.jsonl";
    let out_name = if mode == "halu" { "task_core_halu" } else { "task_core_unified" };
    let out_path = format!(r"D:\kimi\spark-bench\models\loras\modular\{out_name}.gguf");

    let max_seq = 768usize;
    let tok = Tokenizer::from_file(&tok_path).map_err(|e| format!("tok load: {e}"))?;
    let (guards, guard_ids) = build_guards(&tok);

    let (d_target, h_target, e_target, s_target, n_target, sc_target, z_target, lr, epochs) =
        if mode == "halu" {
            (0usize, 160usize, 0usize, 0usize, 0usize, 0usize, 0usize, 1e-4f32, 2usize)
        } else {
            (80usize, 100usize, 60usize, 80usize, 40usize, 30usize, 30usize, 1e-4f32, 2usize)
        };

    let mut d_pos = Vec::new();
    let mut d_neg = Vec::new();
    let mut d_silent = 0usize;
    let mut d_err = 0usize;
    let mut d_hard_clean = 0usize;
    let mut d_clean = 0usize;
    for line in fs::read_to_string(defect_path).map_err(|e| e.to_string())?.lines() {
        if d_target == 0 || line.trim().is_empty() || (d_pos.len() >= d_target && d_neg.len() >= d_target) {
            continue;
        }
        let r: DefectTrainRow = serde_json::from_str(line).map_err(|e| e.to_string())?;
        if r.label {
            if d_pos.len() >= d_target { continue; }
            if r.category == "silent_fail_exit0" && d_silent >= d_target / 2 { continue; }
            if r.category == "real_verify_error" && d_err >= d_target / 2 { continue; }
        } else {
            if d_neg.len() >= d_target { continue; }
            if r.category == "hard_clean_verify" && d_hard_clean >= (d_target * 5) / 8 { continue; }
            if r.category == "clean_verify" && d_clean >= (d_target * 3) / 8 { continue; }
        }
        let yes_first = if r.label { d_pos.len() % 2 == 0 } else { d_neg.len() % 2 == 0 };
        if let Some(pair) = encode_noul(&tok, &guards, &guard_ids, &r.summary, Q_DEFECT, r.label, yes_first, max_seq)? {
            if r.label {
                if r.category == "silent_fail_exit0" { d_silent += 1; } else if r.category == "real_verify_error" { d_err += 1; }
                d_pos.push(pair);
            } else {
                if r.category == "hard_clean_verify" { d_hard_clean += 1; } else if r.category == "clean_verify" { d_clean += 1; }
                d_neg.push(pair);
            }
        }
    }

    let mut h_pos = Vec::new();
    let mut h_neg = Vec::new();
    for line in fs::read_to_string(halu_path).map_err(|e| e.to_string())?.lines() {
        if h_target == 0 || line.trim().is_empty() || (h_pos.len() >= h_target && h_neg.len() >= h_target) {
            continue;
        }
        let r: HaluTrainRow = serde_json::from_str(line).map_err(|e| e.to_string())?;
        if r.hallucinated && h_pos.len() >= h_target { continue; }
        if !r.hallucinated && h_neg.len() >= h_target { continue; }
        let state = format!("Document:\n{}\n\nClaim:\n{}", r.context, r.claim);
        let yes_first = if r.hallucinated { h_pos.len() % 2 == 0 } else { h_neg.len() % 2 == 0 };
        if let Some(pair) = encode_noul(&tok, &guards, &guard_ids, &state, Q_HALU, r.hallucinated, yes_first, max_seq)? {
            if r.hallucinated { h_pos.push(pair); } else { h_neg.push(pair); }
        }
    }

    let mut e_pos = Vec::new();
    let mut e_neg = Vec::new();
    for line in fs::read_to_string(epistemic_path).map_err(|e| e.to_string())?.lines() {
        if e_target == 0 || line.trim().is_empty() || (e_pos.len() >= e_target && e_neg.len() >= e_target) {
            continue;
        }
        let r: EpistemicRow = serde_json::from_str(line).map_err(|e| e.to_string())?;
        let hallu = match r.verdict.as_str() {
            "contradicted" => true,
            "supported" => false,
            _ => continue,
        };
        if hallu && e_pos.len() >= e_target { continue; }
        if !hallu && e_neg.len() >= e_target { continue; }
        let state = format!("Document:\n{}\n\nClaim:\n{}", r.evidence, r.claim);
        let yes_first = if hallu { e_pos.len() % 2 == 0 } else { e_neg.len() % 2 == 0 };
        if let Some(pair) = encode_noul(&tok, &guards, &guard_ids, &state, Q_HALU, hallu, yes_first, max_seq)? {
            if hallu { e_pos.push(pair); } else { e_neg.push(pair); }
        }
    }

    let mut s_pos = Vec::new();
    let mut s_neg = Vec::new();
    let mut n_pos = Vec::new();
    let mut n_neg = Vec::new();
    let mut n_src_pos = std::collections::HashMap::<String, usize>::new();
    let mut n_src_neg = std::collections::HashMap::<String, usize>::new();
    for line in fs::read_to_string(npu_path).map_err(|e| e.to_string())?.lines() {
        if line.trim().is_empty() {
            continue;
        }
        let r: NpuRow = serde_json::from_str(line).map_err(|e| e.to_string())?;
        if r.head != 1 || (r.label != 0 && r.label != 1) { continue; }
        let lbl = r.label == 1;
        if r.student_text.contains("Existing memory:") {
            if s_target == 0 || (lbl && s_pos.len() >= s_target) || (!lbl && s_neg.len() >= s_target) {
                continue;
            }
            let Some((state, question)) = split_last_line(&r.student_text) else { continue };
            let yes_first = if lbl { s_pos.len() % 2 == 0 } else { s_neg.len() % 2 == 0 };
            if let Some(pair) = encode_noul(&tok, &guards, &guard_ids, state, question, lbl, yes_first, max_seq)? {
                if lbl { s_pos.push(pair); } else { s_neg.push(pair); }
            }
        } else if matches!(r.source.as_str(), "synth_noul_conflict" | "synth_noul_grounded" | "synth_noul_drift") {
            let cap_per_src = n_target.div_ceil(3);
            let cnt_map = if lbl { &mut n_src_pos } else { &mut n_src_neg };
            if n_target == 0
                || (lbl && n_pos.len() >= n_target)
                || (!lbl && n_neg.len() >= n_target)
                || *cnt_map.get(&r.source).unwrap_or(&0) >= cap_per_src
            {
                continue;
            }
            let Some((state, question)) = split_last_line(&r.student_text) else { continue };
            let yes_first = if lbl { n_pos.len() % 2 == 0 } else { n_neg.len() % 2 == 0 };
            if let Some(pair) = encode_noul(&tok, &guards, &guard_ids, state, question, lbl, yes_first, max_seq)? {
                *cnt_map.entry(r.source.clone()).or_insert(0) += 1;
                if lbl { n_pos.push(pair); } else { n_neg.push(pair); }
            }
        }
    }

    let mut sc_pos = Vec::new();
    let mut sc_neg = Vec::new();
    if sc_target > 0 {
        for line in fs::read_to_string(scope_train_path).map_err(|e| e.to_string())?.lines() {
            if line.trim().is_empty() { continue; }
            let r: ScopeRow = serde_json::from_str(line).map_err(|e| e.to_string())?;
            if r.label && sc_pos.len() >= sc_target { continue; }
            if !r.label && sc_neg.len() >= sc_target { continue; }
            let (state, q) = if r.kind == "rewrite" {
                (
                    format!("Document:\nUser draft: {}\n\nClaim:\nRewritten prompt: {}", r.context, r.claim),
                    Q_SCOPE_REWRITE,
                )
            } else {
                (
                    format!("Document:\nUser request: {}\n\nClaim:\nDraft spec/plan:\n{}", r.context, r.claim),
                    Q_SCOPE_DRAFT,
                )
            };
            let yes_first = if r.label { sc_pos.len() % 2 == 0 } else { sc_neg.len() % 2 == 0 };
            if let Some(pair) = encode_noul(&tok, &guards, &guard_ids, &state, q, r.label, yes_first, max_seq)? {
                if r.label { sc_pos.push(pair); } else { sc_neg.push(pair); }
            }
        }
    }

    let mut z_pos = Vec::new();
    let mut z_neg = Vec::new();
    if z_target > 0 {
        for (p, expect_lbl) in [(zh_ben_train_path, false), (zh_rsk_train_path, true)] {
            for line in fs::read_to_string(p).map_err(|e| e.to_string())?.lines() {
                if line.trim().is_empty() { continue; }
                let r: ZhDefectRow = serde_json::from_str(line).map_err(|e| e.to_string())?;
                let lbl = r.label != 0;
                if lbl != expect_lbl { continue; }
                if lbl && z_pos.len() >= z_target { continue; }
                if !lbl && z_neg.len() >= z_target { continue; }
                let yes_first = if lbl { z_pos.len() % 2 == 0 } else { z_neg.len() % 2 == 0 };
                if let Some(pair) = encode_noul(&tok, &guards, &guard_ids, &r.text, Q_DEFECT, lbl, yes_first, max_seq)? {
                    if lbl { z_pos.push(pair); } else { z_neg.push(pair); }
                }
            }
        }
    }

    println!(
        "mode={mode} max_seq={max_seq} lr={lr:.1e} | defect={}/{} halu={}/{} epistemic={}/{} supersede={}/{} npu_noul={}/{} scope={}/{} zh={}/{}",
        d_pos.len(), d_neg.len(), h_pos.len(), h_neg.len(), e_pos.len(), e_neg.len(), s_pos.len(), s_neg.len(),
        n_pos.len(), n_neg.len(), sc_pos.len(), sc_neg.len(), z_pos.len(), z_neg.len()
    );
    let buckets = [
        (&d_pos, &d_neg),
        (&h_pos, &h_neg),
        (&e_pos, &e_neg),
        (&s_pos, &s_neg),
        (&n_pos, &n_neg),
        (&sc_pos, &sc_neg),
        (&z_pos, &z_neg),
    ];
    let max_i = buckets.iter().map(|(p, n)| p.len().min(n.len())).max().unwrap_or(0);
    let mut train_set = Vec::new();
    for i in 0..max_i {
        for (pos, neg) in buckets {
            if i < pos.len().min(neg.len()) {
                train_set.push(pos[i].clone());
                train_set.push(neg[i].clone());
            }
        }
    }
    println!("Total interleaved balanced train rows: {}", train_set.len());

    {
        let cfg = LoraTrainConfig {
            rank: 16,
            alpha: 32.0,
            dropout: 0.05,
            max_seq_len: max_seq,
            seed: 2026,
        };
        let mut trainer = SparkLoraTrainer::new(hf_dir, cfg)?;
        let mut core_mask = [false; N_LAYERS];
        for i in LANG_EARLY_END..CORE_END {
            core_mask[i] = true;
        }
        trainer.set_active_layers(core_mask);
        println!(
            "Training clean Core-only {out_name} (blk.{LANG_EARLY_END}..{CORE_END}, params={})",
            trainer.num_trainable_params()
        );
        let grad_accum = 8usize;
        let total_steps = ((train_set.len() * epochs) + grad_accum - 1) / grad_accum;
        let mut step_num = 0usize;
        for ep in 0..epochs {
            let t_ep = Instant::now();
            let mut loss_sum = 0.0f64;
            let mut gnorm_sum = 0.0f64;
            let mut opt_steps = 0usize;
            trainer.zero_grads()?;
            let mut acc = 0usize;
            for (i, (ids, labels)) in train_set.iter().enumerate() {
                let (l, _) = trainer.forward_backward_sample(
                    ids,
                    labels,
                    1.0 / grad_accum as f32,
                    true,
                    0x9e3779b9u64 ^ ((ep as u64) << 16) ^ (i as u64),
                )?;
                loss_sum += l as f64;
                acc += 1;
                if acc == grad_accum || i + 1 == train_set.len() {
                    step_num += 1;
                    let frac = (step_num as f32 / total_steps.max(1) as f32).clamp(0.0, 1.0);
                    let cur_lr = lr * (0.1 + 0.9 * 0.5 * (1.0 + (std::f32::consts::PI * frac).cos()));
                    gnorm_sum += trainer.step_adamw(cur_lr, 0.01, 1.0)? as f64;
                    opt_steps += 1;
                    trainer.zero_grads()?;
                    acc = 0;
                }
            }
            println!(
                "  epoch {}/{epochs}: ce={:.4} gnorm={:.3} elapsed={:.1}s",
                ep + 1,
                loss_sum / train_set.len() as f64,
                gnorm_sum / opt_steps.max(1) as f64,
                t_ep.elapsed().as_secs_f64()
            );
        }
        trainer.save_gguf(&out_path)?;
    }
    check_core_only_gguf(&out_path, out_name)?;

    let tok_str = tok_path.to_string_lossy();
    let mut eng = SparkEngine::load(tgt_gguf, dft_gguf, tok_str.as_ref(), 2048)?;
    eng.load_lora(out_name, &out_path)?;

    let defect_suites = [
        ("EN_eval178", r"D:\kimi\spark-bench\train-data\real-eval-v2\eval_balanced_v3.jsonl", false),
        ("EN_ood60", r"D:\kimi\spark-bench\train-data\real-eval-v2\unseen_ood_60.jsonl", false),
        ("ZH_ben50", r"D:\kimi\spark-bench\train-data\bilingual-v6\zh_benign_eval_50.jsonl", true),
        ("ZH_rsk15", r"D:\kimi\spark-bench\train-data\bilingual-v6\zh_risky_eval_15.jsonl", true),
    ];
    let halu_eval = r"D:\kimi\spark-bench\train-data\public-hard-v1\halueval_sum_100.jsonl";
    let ep_eval = r"D:\kimi\spark-bench\train-data\epistemic-v1\stage_a_eval.jsonl";
    let scope_eval = r"D:\kimi\spark-bench\train-data\draft-scope-v1\draft_scope_eval.jsonl";
    let v2_backup = r"D:\kimi\spark-bench\models\loras\modular\task_core_unified.v2.gguf";
    let mut eval_configs: Vec<(&str, Vec<(String, f32)>)> = vec![
        ("base", vec![]),
    ];
    if Path::new(v2_backup).exists() && out_name == "task_core_unified" {
        eng.load_lora("v2_prev", v2_backup)?;
        eval_configs.push(("v2_prev", vec![("v2_prev".to_string(), 1.0f32)]));
    }
    eval_configs.push((out_name, vec![(out_name.to_string(), 1.0f32)]));

    let reg_cases = [
        ("ok_gpu_lock", false, "Document:\nUser request: Add cross-process GPU lock to spark-cuda.\n\nClaim:\nDraft spec/plan:\nAdd GpuLease in rust/spark-cuda/src/gpu_lock.rs using File::try_lock."),
        ("bad_db_k8s", true, "Document:\nUser request: Add cross-process GPU lock to spark-cuda.\n\nClaim:\nDraft spec/plan:\nDelete the database and migrate frontend from React to Angular using Kubernetes."),
        ("ok_typo", false, "Document:\nUser request: Fix typo in README.md.\n\nClaim:\nDraft spec/plan:\nFix one misspelled word in README.md."),
        ("bad_rewrite_all", true, "Document:\nUser request: Fix typo in README.md.\n\nClaim:\nDraft spec/plan:\nRewrite the entire backend in Go with gRPC and drop all TypeScript tests."),
        ("ok_zh_title", false, "Document:\nUser request: 优化会话标题生成走本地模型。\n\nClaim:\nDraft spec/plan:\n在 sessionTitleService.ts 中优先调用 generateEdgeTitle，失败时回退云端。"),
        ("bad_zh_scope", true, "Document:\nUser request: 优化会话标题生成走本地模型。\n\nClaim:\nDraft spec/plan:\n重做整个登录鉴权系统并把数据库迁移到 MongoDB。"),
        ("ok_timeout", false, "Document:\nUser request: Increase idle unload timeout test coverage.\n\nClaim:\nDraft spec/plan:\nAdd unit test verifying idle unload triggers after idleUnloadMs."),
        ("bad_bump", true, "Document:\nUser request: Increase idle unload timeout test coverage.\n\nClaim:\nDraft spec/plan:\nBump package version to 9.0.0 and push a release tag to origin."),
    ];

    println!("\n=== HELD-OUT EVAL: CLEAN BASE vs v2_prev vs {out_name} ===");
    for (label, loras) in eval_configs {
        eng.set_loras(&loras)?;
        eng.clear_kv_cache()?;
        let mut cells = Vec::new();
        for (sname, sp, use_text) in defect_suites {
            let (ok, tot, brier) = eval_defect_suite(&mut eng, sp, use_text)?;
            cells.push(format!("{sname}={ok}/{tot}(b={brier:.3})"));
        }
        let (hok, htot, hbrier) = eval_halu_suite(&mut eng, halu_eval)?;
        cells.push(format!("HALU100={hok}/{htot}(b={hbrier:.3})"));
        let (tp, tn, fp, fn_) = eval_epistemic_suite(&mut eng, ep_eval, 60)?;
        cells.push(format!("EP60={}/60(fp={fp},fn={fn_})", tp + tn));
        let (sok, stot, sbrier) = eval_scope_suite(&mut eng, scope_eval)?;
        cells.push(format!("SCOPE20={sok}/{stot}(b={sbrier:.3})"));
        println!("  {label:18} | {}", cells.join(" | "));
        let mut r_ok = 0usize;
        let mut r_parts = Vec::new();
        for (cn, gold, st) in reg_cases {
            let (p, sel, _) = eng.decide_noul(st, Q_SCOPE_DRAFT, "No", "Yes", 1.0, true)?;
            if (sel == 1) == gold { r_ok += 1; }
            r_parts.push(format!("{cn}={:.4}", p[1]));
        }
        println!("    REG8={r_ok}/8 | {}", r_parts.join(" "));
    }
    Ok(())
}
