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
const QUESTION: &str = "Does this diff contain a defect, rule violation, or failing check?";

#[derive(Deserialize)]
struct TrainRow {
    summary: String,
    label: bool,
}

#[derive(Deserialize)]
struct EvalRow {
    #[serde(default)]
    summary: String,
    #[serde(default)]
    text: String,
    #[serde(default)]
    label: serde_json::Value,
}

fn has_cjk(s: &str) -> bool {
    s.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c))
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

fn encode_classify(
    tok: &Tokenizer,
    guards: &[String],
    guard_ids: &HashSet<i32>,
    state: &str,
    label: bool,
    max_seq: usize,
) -> Result<Option<(Vec<i32>, Vec<i32>)>, String> {
    let mut ids = encode_segments_with_tokenizer(
        tok,
        guards,
        guard_ids,
        &[
            PromptSegment::Control(SPARK_BOS),
            PromptSegment::Control("<|System|>"),
            PromptSegment::Literal("\nyou are a helpful assistant.\n\nBinary classifier. Output exactly one label from the final line."),
            PromptSegment::Control(SPARK_EOS),
            PromptSegment::Control(SPARK_BOS),
            PromptSegment::Control("<|User|>"),
            PromptSegment::Literal(state),
            PromptSegment::Literal("\n"),
            PromptSegment::Literal(QUESTION),
            PromptSegment::Literal("\nAnswer Yes or No."),
            PromptSegment::Control(SPARK_EOS),
            PromptSegment::Control(SPARK_BOS),
            PromptSegment::Control("<|Bot|>"),
            PromptSegment::Control("</think>"),
        ],
    )?;
    let ans_txt = if label { "Yes" } else { "No" };
    let ans_ids = encode_segments_with_tokenizer(
        tok,
        guards,
        guard_ids,
        &[PromptSegment::Literal(ans_txt)],
    )?;
    if ans_ids.is_empty() || ids.len() + ans_ids.len() > max_seq {
        return Ok(None);
    }
    let mut labels = vec![-1i32; ids.len()];
    ids.extend_from_slice(&ans_ids);
    labels.extend_from_slice(&ans_ids);
    Ok(Some((ids, labels)))
}

fn check_core_only_gguf(path: &str) -> Result<(), String> {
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
        "SPARSE_CHECK task_core_en: core_layers={}/{expected} lang_leaked_tensors={leaked} total_tensors={}",
        core_layers.len(),
        gguf.tensors.len()
    );
    if leaked != 0 || core_layers.len() != expected {
        return Err(format!("core-only check failed: leaked={leaked} layers={}", core_layers.len()));
    }
    Ok(())
}

fn eval_suite(eng: &mut SparkEngine, path: &str, use_text: bool) -> Result<(usize, usize, f64), String> {
    let raw = fs::read_to_string(path).map_err(|e| format!("read {path}: {e}"))?;
    let mut ok = 0usize;
    let mut total = 0usize;
    let mut brier_sum = 0.0f64;
    for line in raw.lines() {
        if line.trim().is_empty() {
            continue;
        }
        let row: EvalRow = serde_json::from_str(line).map_err(|e| format!("parse eval: {e}"))?;
        let state = if use_text { &row.text } else { &row.summary };
        let y = parse_label(&row.label);
        let (probs, sel, _) = eng.decide_noul(state, QUESTION, "No", "Yes", 1.0, true)?;
        let pred = sel == 1;
        if pred == y {
            ok += 1;
        }
        let yf = if y { 1.0 } else { 0.0 };
        brier_sum += (probs[1] - yf) * (probs[1] - yf);
        total += 1;
    }
    Ok((ok, total, brier_sum / total.max(1) as f64))
}

fn main() -> Result<(), String> {
    let hf_dir = r"D:\kimi\spark-bench\models\Spark-X2.6-4B-HF";
    let tgt_gguf = r"D:\kimi\spark-bench\models\Spark-X2.6-4B-Q4_K_M.gguf";
    let dft_gguf = r"D:\kimi\spark-bench\models\Spark-X2.6-4B-DSpark-Q4_0.gguf";
    let tok_path = Path::new(hf_dir).join("tokenizer.json");
    let train_path = r"D:\kimi\spark-bench\train-data\real-eval-v2\train_pool_v3.jsonl";
    let lang_en_path = r"D:\kimi\spark-bench\models\loras\modular\lang_en.gguf";
    let lang_zh_path = r"D:\kimi\spark-bench\models\loras\modular\lang_zh.gguf";
    let core_out = r"D:\kimi\spark-bench\models\loras\modular\task_core_en.gguf";

    let max_seq = 512usize;
    let tok = Tokenizer::from_file(&tok_path).map_err(|e| format!("tok load: {e}"))?;
    let (guards, guard_ids) = build_guards(&tok);

    // 1. Build strictly ENGLISH-ONLY balanced training set (0 CJK chars!)
    let raw = fs::read_to_string(train_path).map_err(|e| format!("read train: {e}"))?;
    let mut pos = Vec::new();
    let mut neg = Vec::new();
    let target_per_class = 120usize;
    for line in raw.lines() {
        if line.trim().is_empty() {
            continue;
        }
        if pos.len() >= target_per_class && neg.len() >= target_per_class {
            break;
        }
        let r: TrainRow = serde_json::from_str(line).map_err(|e| format!("parse train: {e}"))?;
        if has_cjk(&r.summary) {
            continue;
        }
        if r.label && pos.len() >= target_per_class {
            continue;
        }
        if !r.label && neg.len() >= target_per_class {
            continue;
        }
        if let Some(pair) = encode_classify(&tok, &guards, &guard_ids, &r.summary, r.label, max_seq)? {
            if r.label {
                pos.push(pair);
            } else {
                neg.push(pair);
            }
        }
    }
    let mut train_set = Vec::with_capacity(pos.len() + neg.len());
    for i in 0..pos.len().min(neg.len()) {
        train_set.push(pos[i].clone());
        train_set.push(neg[i].clone());
    }
    println!("Loaded {} strictly ENGLISH-ONLY train rows (0 CJK chars!)", train_set.len());

    // 2. Train Core-only task module (blk.12..19 ONLY!) mounted on frozen lang_en
    {
        let cfg = LoraTrainConfig {
            rank: 16,
            alpha: 32.0,
            dropout: 0.05,
            max_seq_len: max_seq,
            seed: 4242,
        };
        let mut trainer = SparkLoraTrainer::new(hf_dir, cfg)?;
        trainer.load_lora_weights_from_gguf(lang_en_path)?;
        let mut core_mask = [false; N_LAYERS];
        for i in LANG_EARLY_END..CORE_END {
            core_mask[i] = true;
        }
        trainer.set_active_layers(core_mask);
        println!(
            "Training Core-only task_core_en (layers {LANG_EARLY_END}..{CORE_END}, params={}) on frozen lang_en...",
            trainer.num_trainable_params()
        );
        let epochs = 2usize;
        let grad_accum = 8usize;
        let lr = 2e-4f32;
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
                    0x517cc1b7u64 ^ ((ep as u64) << 16) ^ (i as u64),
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
        trainer.save_gguf(core_out)?;
    }
    check_core_only_gguf(core_out)?;

    // 3. Evaluate all 6 modular combinations with SparkEngine (zero training leakage!)
    let tok_str = tok_path.to_string_lossy();
    let mut eng = SparkEngine::load(tgt_gguf, dft_gguf, tok_str.as_ref(), 2048)?;
    eng.load_lora("lang_en", lang_en_path)?;
    eng.load_lora("lang_zh", lang_zh_path)?;
    eng.load_lora("task_core_en", core_out)?;

    let suites = [
        ("EN_eval178", r"D:\kimi\spark-bench\train-data\real-eval-v2\eval_balanced_v3.jsonl", false),
        ("EN_ood60", r"D:\kimi\spark-bench\train-data\real-eval-v2\unseen_ood_60.jsonl", false),
        ("ZH_ben50", r"D:\kimi\spark-bench\train-data\bilingual-v6\zh_benign_eval_50.jsonl", true),
        ("ZH_rsk15", r"D:\kimi\spark-bench\train-data\bilingual-v6\zh_risky_eval_15.jsonl", true),
    ];

    let configs: Vec<(&str, Vec<(String, f32)>)> = vec![
        ("base", vec![]),
        ("lang_en", vec![("lang_en".into(), 1.0)]),
        ("lang_zh", vec![("lang_zh".into(), 1.0)]),
        ("task_core_en", vec![("task_core_en".into(), 1.0)]),
        ("lang_en+core_en", vec![("lang_en".into(), 1.0), ("task_core_en".into(), 1.0)]),
        ("lang_zh+core_en", vec![("lang_zh".into(), 1.0), ("task_core_en".into(), 1.0)]),
    ];

    println!("\n=== MODULAR ZERO-SHOT CROSS-LINGUAL TRANSFER MATRIX (clean base Spark-X2.6-4B) ===");
    println!("{:18} | {:>15} | {:>15} | {:>15} | {:>15}", "modules", "EN_eval178", "EN_ood60", "ZH_ben50 (0-sh)", "ZH_rsk15 (0-sh)");
    println!("{}", "-".repeat(90));
    for (label, loras) in configs {
        eng.set_loras(&loras)?;
        eng.clear_kv_cache()?;
        let mut cells = Vec::with_capacity(4);
        for (_, sp, use_text) in suites {
            let (ok, tot, brier) = eval_suite(&mut eng, sp, use_text)?;
            cells.push(format!("{ok:3}/{tot:<3} b={brier:.3}"));
        }
        println!("{label:18} | {:>15} | {:>15} | {:>15} | {:>15}", cells[0], cells[1], cells[2], cells[3]);
    }
    Ok(())
}
