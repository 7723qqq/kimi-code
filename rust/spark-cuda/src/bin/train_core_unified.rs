use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::time::Instant;

use serde::Deserialize;
use spark_cuda::engine::{PromptSegment, SparkEngine, encode_segments_with_tokenizer};
use spark_cuda::gguf::{GgmlType, GgufFile, GgufValue};
use spark_cuda::model::{CORE_END, LANG_EARLY_END, N_LAYERS};
use spark_cuda::train::{
    LoraTrainConfig, SparkLoraTrainer, T_FFN, T_H, T_Q_DIM, T_QKV_DIM, T_VOCAB,
};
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

const CORE_RANK: usize = 16;
const CORE_ALPHA: f32 = 32.0;
const MAX_SEQ: usize = 768;
const CORE_PROJECTIONS: [(&str, usize, usize); 5] = [
    ("attn_qkv", T_H, T_QKV_DIM),
    ("attn_output", T_Q_DIM, T_H),
    ("ffn_gate", T_H, T_FFN),
    ("ffn_up", T_H, T_FFN),
    ("ffn_down", T_FFN, T_H),
];

fn core_mask() -> [bool; N_LAYERS] {
    let mut mask = [false; N_LAYERS];
    mask[LANG_EARLY_END..CORE_END].fill(true);
    mask
}

// The trainer accepts partial adapters and copies each tensor into fixed-size buffers.
fn check_core_only_gguf(path: &Path, label: &str) -> Result<(), String> {
    let mut gguf = GgufFile::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let layers = CORE_END - LANG_EARLY_END;
    let expected = layers * CORE_PROJECTIONS.len() * 2;
    if gguf.tensors.len() != expected {
        return Err(format!("{label}: expected {expected} core tensors, got {}", gguf.tensors.len()));
    }
    if !matches!(gguf.kv.get("adapter.lora.alpha"), Some(GgufValue::F64(a)) if *a == f64::from(CORE_ALPHA)) {
        return Err(format!("{label}: expected adapter.lora.alpha={CORE_ALPHA}"));
    }
    for layer in LANG_EARLY_END..CORE_END {
        for (proj, input, output) in CORE_PROJECTIONS {
            for (side, dims) in [("a", [input, CORE_RANK]), ("b", [CORE_RANK, output])] {
                let name = format!("blk.{layer}.{proj}.weight.lora_{side}");
                let info = gguf.tensors.get(&name).ok_or_else(|| format!("{label}: missing {name}"))?;
                if info.ggml_type != GgmlType::F16 || info.dims != dims {
                    return Err(format!("{label}: expected F16 {dims:?} for {name}"));
                }
                let (_, bytes) = gguf.read_tensor_bytes(&name).map_err(|e| format!("{label}: {name}: {e}"))?;
                if bytes.chunks_exact(2).any(|b| !half::f16::from_le_bytes([b[0], b[1]]).is_finite()) {
                    return Err(format!("{label}: non-finite values in {name}"));
                }
            }
        }
    }
    println!("SPARSE_CHECK {label}: core_layers={layers}/{layers} lang_leaked_tensors=0 total_tensors={expected}");
    Ok(())
}

fn create_candidate(output: &Path, save: impl FnOnce(&Path) -> Result<(), String>) -> Result<(), String> {
    if output.extension().is_none_or(|ext| ext != "gguf") {
        return Err("--output must be a new .gguf file".into());
    }
    match output.symlink_metadata() {
        Ok(_) => return Err(format!("refusing to overwrite {}", output.display())),
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        Err(e) => return Err(format!("inspect {}: {e}", output.display())),
    }
    if let Some(parent) = output.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent).map_err(|e| format!("create {}: {e}", parent.display()))?;
    }
    // save_gguf truncates its path. Stage privately, then link without replacing a racing writer.
    let stage = output.with_extension(format!("{}.tmp", std::process::id()));
    fs::create_dir(&stage).map_err(|e| format!("create {}: {e}", stage.display()))?;
    let temp = stage.join("candidate.gguf");
    let result = save(&temp)
        .and_then(|()| check_core_only_gguf(&temp, "candidate"))
        .and_then(|()| fs::hard_link(&temp, output).map_err(|e| format!("create {}: {e}", output.display())));
    if let Err(e) = fs::remove_file(&temp) && e.kind() != ErrorKind::NotFound {
        eprintln!("cleanup {}: {e}", temp.display());
    }
    if let Err(e) = fs::remove_dir(&stage) {
        eprintln!("cleanup {}: {e}", stage.display());
    }
    result?;
    println!("SAVED_GGUF {}", output.display());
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

const USAGE: &str = "train_core_unified --feedback <verified.jsonl> --bench-dir <dir> --output <new.gguf> [--init-lora <core.gguf>] [--lr <rate>]\n\
    Supply balanced, independently verified defect corrections and replay together (max 128 rows).\n\
    Legacy: train_core_unified [unified|halu]";
const MAX_FEEDBACK_ROWS: usize = 128;
const MAX_FEEDBACK_BYTES: u64 = 2 * 1024 * 1024;

type TrainPair = (Vec<i32>, Vec<i32>);

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct FeedbackRow {
    summary: String,
    label: bool,
    verified: bool,
}

struct FeedbackOptions {
    feedback: PathBuf,
    hf_dir: PathBuf,
    init_lora: PathBuf,
    output: PathBuf,
    lr: f32,
}

fn feedback_options(args: &[&str]) -> Result<FeedbackOptions, String> {
    let mut flags = HashMap::new();
    for pair in args.chunks(2) {
        let [flag, value] = pair else {
            return Err(format!("missing value for {}\n{USAGE}", pair[0]));
        };
        if !matches!(*flag, "--feedback" | "--bench-dir" | "--output" | "--init-lora" | "--lr") {
            return Err(format!("unknown option {flag}\n{USAGE}"));
        }
        if value.trim().is_empty() || value.starts_with("--") {
            return Err(format!("missing value for {flag}"));
        }
        if flags.insert(*flag, *value).is_some() {
            return Err(format!("duplicate option {flag}"));
        }
    }
    let required = |key: &str| {
        flags.get(key).map(PathBuf::from).ok_or_else(|| format!("missing {key}\n{USAGE}"))
    };
    let models = required("--bench-dir")?.join("models");
    let lr = flags.get("--lr").map_or(Ok(3e-5), |s| s.parse::<f32>())
        .map_err(|e| format!("invalid --lr: {e}"))?;
    if !(lr > 0.0 && lr <= 1e-4) {
        return Err("--lr must be in (0, 1e-4]".into());
    }
    Ok(FeedbackOptions {
        feedback: required("--feedback")?,
        hf_dir: models.join("Spark-X2.6-4B-HF"),
        init_lora: flags.get("--init-lora").map(PathBuf::from)
            .unwrap_or_else(|| models.join("loras/modular/task_core_unified.gguf")),
        output: required("--output")?,
        lr,
    })
}

fn parse_feedback(raw: &str) -> Result<Vec<(usize, FeedbackRow)>, String> {
    let mut seen = HashMap::new();
    let mut pos = Vec::new();
    let mut neg = Vec::new();
    for (i, line) in raw.trim_start_matches('\u{feff}').lines().enumerate() {
        let n = i + 1;
        if n > MAX_FEEDBACK_ROWS {
            return Err(format!("feedback exceeds {MAX_FEEDBACK_ROWS} rows"));
        }
        if !line.trim_start().starts_with('{') {
            return Err(format!("feedback line {n}: expected a JSON object"));
        }
        let row: FeedbackRow = serde_json::from_str(line)
            .map_err(|e| format!("feedback line {n}: {e}"))?;
        if !row.verified {
            return Err(format!("feedback line {n}: verified must be true"));
        }
        let key = row.summary.trim().replace("\r\n", "\n");
        if key.is_empty() {
            return Err(format!("feedback line {n}: empty summary"));
        }
        if let Some((prev, label)) = seen.insert(key, (n, row.label)) {
            let reason = if label == row.label { "duplicate summary" } else { "conflicting labels" };
            return Err(format!("feedback lines {prev} and {n}: {reason}"));
        }
        if row.label {
            pos.push((n, row));
        } else {
            neg.push((n, row));
        }
    }
    if pos.is_empty() || pos.len() != neg.len() {
        return Err(format!("expected nonempty balanced feedback: positive={} negative={}", pos.len(), neg.len()));
    }
    Ok(pos.into_iter().zip(neg).flat_map(|(p, n)| [p, n]).collect())
}

fn encode_feedback(tok: &Tokenizer, rows: &[(usize, FeedbackRow)]) -> Result<Vec<TrainPair>, String> {
    let (guards, guard_ids) = build_guards(tok);
    let mut train_set = Vec::with_capacity(rows.len());
    for (i, (line, row)) in rows.iter().enumerate() {
        let yes_first = (i / 2) % 2 == 0;
        let (ids, labels) = encode_noul(
            tok, &guards, &guard_ids, &row.summary, Q_DEFECT, row.label, yes_first, MAX_SEQ,
        )?
        .ok_or_else(|| format!("feedback line {line}: empty answer or more than {MAX_SEQ} tokens"))?;
        if ids.iter().any(|&id| id as usize >= T_VOCAB) || labels.iter().filter(|&&id| id >= 0).count() != 1 {
            return Err(format!("feedback line {line}: incompatible Spark tokenizer"));
        }
        train_set.push((ids, labels));
    }
    Ok(train_set)
}

fn train_feedback(opts: FeedbackOptions) -> Result<(), String> {
    let mut raw = String::new();
    fs::File::open(&opts.feedback)
        .and_then(|f| f.take(MAX_FEEDBACK_BYTES + 1).read_to_string(&mut raw))
        .map_err(|e| format!("read {}: {e}", opts.feedback.display()))?;
    if raw.len() as u64 > MAX_FEEDBACK_BYTES {
        return Err(format!("feedback exceeds {MAX_FEEDBACK_BYTES} bytes"));
    }
    let rows = parse_feedback(&raw)?;
    let tok = Tokenizer::from_file(opts.hf_dir.join("tokenizer.json"))
        .map_err(|e| format!("load tokenizer: {e}"))?;
    let train_set = encode_feedback(&tok, &rows)?;
    println!(
        "mode=feedback rows={} lr={:.1e} init_lora={}",
        rows.len(), opts.lr, opts.init_lora.display()
    );
    train_core(&opts.hf_dir, Some(&opts.init_lora), &opts.output, &train_set, opts.lr, 1)
}

// Validate and load the same snapshot even if the source is swapped during GPU initialization.
fn snapshot_core(source: &Path, temp: &Path) -> Result<(), String> {
    let input = fs::File::open(source).map_err(|e| format!("open {}: {e}", source.display()))?;
    let mut snapshot = fs::File::create_new(temp).map_err(|e| format!("create snapshot: {e}"))?;
    let limit = 16 * 1024 * 1024;
    let size = std::io::copy(&mut input.take(limit + 1), &mut snapshot)
        .map_err(|e| format!("snapshot {}: {e}", source.display()))?;
    drop(snapshot);
    if size > limit {
        return Err("expected a core-only adapter of at most 16 MiB".into());
    }
    check_core_only_gguf(temp, "init_lora")
}

fn train_core(
    hf_dir: &Path,
    init_lora: Option<&Path>,
    output: &Path,
    train_set: &[TrainPair],
    lr: f32,
    epochs: usize,
) -> Result<(), String> {
    let max_len = train_set.iter().map(|(ids, _)| ids.len()).max().ok_or("empty training set")?;
    let train = |temp: &Path| {
        let cfg = LoraTrainConfig {
            rank: CORE_RANK,
            alpha: CORE_ALPHA,
            dropout: 0.05,
            max_seq_len: if init_lora.is_some() { max_len.max(64) } else { MAX_SEQ },
            seed: 2026,
        };
        if let Some(init) = init_lora {
            snapshot_core(init, temp)?;
        }
        let mut trainer = SparkLoraTrainer::new(hf_dir, cfg)?;
        trainer.set_active_layers(core_mask());
        if init_lora.is_some() {
            trainer.load_lora_weights_from_gguf(temp)?;
            fs::remove_file(temp).map_err(|e| format!("remove staging snapshot: {e}"))?;
        }
        let grad_accum = 8;
        let steps = train_set.len().div_ceil(grad_accum);
        let total_steps = (train_set.len() * epochs).div_ceil(grad_accum);
        println!(
            "Training Core-only (blk.{LANG_EARLY_END}..={}, params={}, max_len={max_len}, steps={})",
            CORE_END - 1, trainer.num_trainable_params(), steps * epochs
        );
        for ep in 0..epochs {
            let t_ep = Instant::now();
            let mut loss_sum = 0.0f64;
            let mut gnorm_sum = 0.0f64;
            for (step, batch) in train_set.chunks(grad_accum).enumerate() {
                trainer.zero_grads()?;
                for (offset, (ids, labels)) in batch.iter().enumerate() {
                    let i = step * grad_accum + offset;
                    let (loss, valid) = trainer.forward_backward_sample(
                        ids,
                        labels,
                        1.0 / grad_accum as f32,
                        true,
                        0x9e3779b9u64 ^ ((ep as u64) << 16) ^ (i as u64),
                    )?;
                    if !loss.is_finite() || valid == 0 {
                        return Err(format!("invalid training loss or missing target at sample {}", i + 1));
                    }
                    loss_sum += f64::from(loss);
                }
                let frac = ((ep * steps + step + 1) as f32 / total_steps as f32).min(1.0);
                let cur_lr = lr * (0.1 + 0.45 * (1.0 + (std::f32::consts::PI * frac).cos()));
                let gnorm = trainer.step_adamw(cur_lr, 0.01, 1.0)?;
                if !gnorm.is_finite() {
                    return Err(format!("non-finite gradient norm at step {}", step + 1));
                }
                gnorm_sum += f64::from(gnorm);
            }
            println!(
                "  epoch {}/{epochs}: ce={:.4} gnorm={:.3} elapsed={:.1}s",
                ep + 1,
                loss_sum / train_set.len() as f64,
                gnorm_sum / steps as f64,
                t_ep.elapsed().as_secs_f64()
            );
        }
        trainer.save_gguf(temp)
    };
    if init_lora.is_some() {
        create_candidate(output, train)
    } else {
        train(output)?;
        check_core_only_gguf(output, "core")
    }
}

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let mode = match args.as_slice() {
        [] | ["unified"] => "unified",
        ["halu"] => "halu",
        ["--help"] | ["-h"] => {
            println!("{USAGE}");
            return Ok(());
        }
        _ => return train_feedback(feedback_options(&args)?),
    };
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

    let max_seq = MAX_SEQ;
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

    train_core(Path::new(hf_dir), None, Path::new(&out_path), &train_set, lr, epochs)?;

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

#[cfg(test)]
mod tests {
    use super::*;
    use spark_cuda::gguf_writer::{GgufTensorF16, write_lora_gguf};
    use tokenizers::models::bpe::BPE;

    const POS: &str = r#"{"summary":"check failed","label":true,"verified":true}"#;
    const NEG: &str = r#"{"summary":"check passed","label":false,"verified":true}"#;

    #[test]
    fn feedback_options_require_explicit_paths_and_bound_lr() {
        let mut args = vec!["--output", "new.gguf", "--bench-dir", "bench", "--feedback", "train.jsonl"];
        let opts = feedback_options(&args).unwrap();
        assert_eq!(opts.hf_dir, Path::new("bench/models/Spark-X2.6-4B-HF"));
        assert_eq!(opts.init_lora, Path::new("bench/models/loras/modular/task_core_unified.gguf"));
        assert!(feedback_options(&args[2..]).is_err());
        assert!(feedback_options(&args[..4]).is_err());
        assert!(feedback_options(&args[..5]).is_err());
        for extra in [["--output", "other.gguf"], ["--force", "1"], ["--lr", "NaN"], ["--lr", "0"], ["--lr", "0.01"]] {
            assert!(feedback_options(&[&args[..], &extra].concat()).is_err());
        }
        args.extend(["--init-lora", "previous.gguf", "--lr", "1e-5"]);
        let opts = feedback_options(&args).unwrap();
        assert_eq!(opts.init_lora, Path::new("previous.gguf"));
        assert_eq!(opts.lr, 1e-5);
    }

    #[test]
    fn invalid_feedback_rejects_the_whole_input() {
        for bad in [
            r#"{"summary":"x","label":true}"#,
            r#"{"summary":"x","label":true,"verified":false}"#,
            r#"{"summary":"x","label":true,"verified":"true"}"#,
            r#"{"summary":"x","label":1,"verified":true}"#,
            r#"{"summary":" \t ","label":true,"verified":true}"#,
            r#"{"summary":"x","label":true,"verified":true,"question":"other"}"#,
            r#"["x",true,true]"#,
            "{",
        ] {
            let err = parse_feedback(&format!("{NEG}\n{bad}")).unwrap_err();
            assert!(err.contains("line 2"), "{err}");
        }
        assert!(parse_feedback("").is_err());
        assert!(parse_feedback(POS).is_err());
        let duplicate = POS.replace("check failed", "  check failed  ");
        let err = parse_feedback(&format!("{POS}\n{duplicate}")).unwrap_err();
        assert!(err.contains("duplicate summary"));
        let conflict = NEG.replace("passed", "failed");
        let err = parse_feedback(&format!("{POS}\n{conflict}")).unwrap_err();
        assert!(err.contains("conflicting labels"));
    }

    #[test]
    fn balanced_replay_is_interleaved_without_silent_truncation() {
        let mut data = String::new();
        for template in [NEG, POS] {
            for n in 0..64 {
                data.push_str(&template.replace("check", &format!("check {n}")));
                data.push_str("\r\n");
            }
        }
        let rows = parse_feedback(&data).unwrap();
        assert_eq!(rows.len(), 128);
        for (i, (line, row)) in rows.iter().enumerate() {
            assert_eq!(row.label, i % 2 == 0);
            assert_eq!(*line, 1 + i / 2 + if row.label { 64 } else { 0 });
        }
        data.push_str(POS);
        assert!(parse_feedback(&data).unwrap_err().contains("exceeds"));
    }

    #[test]
    fn only_the_correct_answer_is_supervised_in_both_prompt_orders() {
        let vocab = ["Y", "e", "s", "Ye", "Yes", "N", "o", "No", "X"]
            .into_iter().enumerate().map(|(i, s)| (s.to_string(), i as u32)).collect();
        let merges = [("Y", "e"), ("Ye", "s"), ("N", "o")]
            .into_iter().map(|(a, b)| (a.into(), b.into())).collect();
        let tok = Tokenizer::new(BPE::new(vocab, merges));
        let data = format!("{POS}\n{NEG}\n{}\n{}", POS.replace("check", "X"), NEG.replace("check", "X"));
        let mut rows = parse_feedback(&data).unwrap();
        let encoded = encode_feedback(&tok, &rows).unwrap();
        let expected = [[4, 7, 4], [4, 7, 7], [7, 4, 4], [7, 4, 7]];
        for ((ids, labels), answers) in encoded.iter().zip(expected) {
            let tokens: Vec<_> = ids.iter().copied().filter(|id| matches!(id, 4 | 7)).collect();
            assert_eq!(tokens, answers);
            assert_eq!(labels.last(), Some(&answers[2]));
            assert!(labels[..labels.len() - 1].iter().all(|&id| id == -1));
        }
        rows[0].1.summary = "X".repeat(MAX_SEQ);
        assert!(encode_feedback(&tok, &rows).unwrap_err().contains("line 1"));
    }

    #[test]
    fn candidate_is_validated_before_atomic_no_replace_publish() {
        let mask = core_mask();
        for (i, &active) in mask.iter().enumerate() {
            assert_eq!(active, (12..=19).contains(&i));
        }
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!(".core-test-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let output = dir.join("new.gguf");
        let mut tensors = Vec::new();
        for layer in 12..=19 {
            for (proj, k, n) in CORE_PROJECTIONS {
                for (side, dims) in [("a", [k, 16]), ("b", [16, n])] {
                    tensors.push(GgufTensorF16 {
                        name: format!("blk.{layer}.{proj}.weight.lora_{side}"),
                        dims: dims.map(|v| v as u64),
                        data_f16: vec![0; dims[0] * dims[1]],
                    });
                }
            }
        }
        let save = |path: &Path, values: &[GgufTensorF16]| write_lora_gguf(path, 32.0, values);
        assert!(create_candidate(&output, |path| save(path, &tensors[..79])).is_err());
        tensors[0].dims.swap(0, 1);
        assert!(create_candidate(&output, |path| save(path, &tensors)).is_err());
        tensors[0].dims.swap(0, 1);
        assert!(!output.exists());
        let raced = create_candidate(&output, |path| {
            fs::File::create_new(&output).unwrap();
            save(path, &tensors)
        });
        assert!(raced.is_err());
        assert_eq!(output.metadata().unwrap().len(), 0);
        assert!(create_candidate(&output, |_| panic!("must reject before training")).is_err());
        fs::remove_file(&output).unwrap();
        create_candidate(&output, |path| save(path, &tensors)).unwrap();
        assert_eq!(GgufFile::open(&output).unwrap().tensors.len(), 80);
        let snapshot = dir.join("snapshot.gguf");
        snapshot_core(&output, &snapshot).unwrap();
        assert!(snapshot_core(&output, &snapshot).is_err());
        fs::remove_file(output).unwrap();
        assert_eq!(GgufFile::open(&snapshot).unwrap().tensors.len(), 80);
        fs::remove_file(snapshot).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
