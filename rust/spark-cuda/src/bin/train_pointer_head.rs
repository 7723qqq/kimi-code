use std::env;
use std::fs;
use std::path::Path;
use std::time::Instant;

use serde::{Deserialize, Serialize};
use spark_cuda::pointer_head::{PointerHeadTrainer, encode_pointer_prompt, fit_temperature};
use spark_cuda::train::{LoraTrainConfig, SparkLoraTrainer, T_H};
use tokenizers::Tokenizer;

#[derive(Deserialize)]
struct PtrSampleRaw {
    state: String,
    question: String,
    options: Vec<String>,
    label: usize,
}

struct EncodedPtrSample {
    ids: Vec<i32>,
    opt_positions: Vec<usize>,
    decide_position: usize,
    label: usize,
}

#[derive(Serialize)]
struct PtrEpochRow {
    epoch: usize,
    train_loss: f32,
    train_acc: f32,
    val_loss: f32,
    val_acc: f32,
    elapsed_s: f32,
}

#[derive(Serialize)]
struct PtrTrainMeta {
    engine: String,
    model_dir: String,
    data_dir: String,
    out_head: String,
    out_lora: Option<String>,
    freeze_backbone: bool,
    proj_dim: usize,
    rank: usize,
    alpha: f32,
    epochs: usize,
    temperature: f32,
    val_loss_best: f32,
    val_acc_best: f32,
    elapsed_s: f32,
    history: Vec<PtrEpochRow>,
}

fn get_arg(args: &[String], flag: &str) -> Option<String> {
    args.windows(2).find(|w| w[0] == flag).map(|w| w[1].clone())
}

fn has_flag(args: &[String], flag: &str) -> bool {
    args.iter().any(|a| a == flag)
}

fn load_ptr_jsonl(path: &Path) -> Result<Vec<PtrSampleRaw>, String> {
    let txt = fs::read_to_string(path).map_err(|e| format!("read {}: {e}", path.display()))?;
    let mut out = Vec::new();
    for line in txt.lines() {
        let t = line.trim();
        if t.is_empty() {
            continue;
        }
        let s: PtrSampleRaw = serde_json::from_str(t).map_err(|e| format!("parse {}: {e}", path.display()))?;
        if s.options.len() < 2 || s.label >= s.options.len() {
            return Err(format!("invalid pointer sample: {} options, label={}", s.options.len(), s.label));
        }
        out.push(s);
    }
    Ok(out)
}

fn encode_all(
    tok: &Tokenizer,
    raw: &[PtrSampleRaw],
    max_seq_len: usize,
) -> Result<Vec<EncodedPtrSample>, String> {
    let mut out = Vec::with_capacity(raw.len());
    for s in raw {
        let enc = encode_pointer_prompt(tok, &s.state, &s.question, &s.options, max_seq_len)?;
        out.push(EncodedPtrSample {
            ids: enc.ids,
            opt_positions: enc.opt_positions,
            decide_position: enc.decide_position,
            label: s.label,
        });
    }
    Ok(out)
}

fn main() -> Result<(), String> {
    let args: Vec<String> = env::args().collect();
    let model_dir = get_arg(&args, "--model-dir").ok_or("missing --model-dir")?;
    let data_dir = get_arg(&args, "--data-dir").ok_or("missing --data-dir")?;
    let out_head = get_arg(&args, "--out-head").ok_or("missing --out-head")?;
    let out_lora = get_arg(&args, "--out-lora");
    let out_meta = get_arg(&args, "--out-meta");
    let tok_path = get_arg(&args, "--tokenizer")
        .unwrap_or_else(|| format!("{model_dir}/tokenizer.json"));
    let freeze_backbone = has_flag(&args, "--freeze-backbone");
    let proj_dim: usize = get_arg(&args, "--proj-dim").and_then(|v| v.parse().ok()).unwrap_or(256);
    let rank: usize = get_arg(&args, "--rank").and_then(|v| v.parse().ok()).unwrap_or(16);
    let alpha: f32 = get_arg(&args, "--alpha").and_then(|v| v.parse().ok()).unwrap_or(32.0);
    let dropout: f32 = get_arg(&args, "--dropout").and_then(|v| v.parse().ok()).unwrap_or(0.05);
    let epochs: usize = get_arg(&args, "--epochs").and_then(|v| v.parse().ok()).unwrap_or(3);
    let lr: f32 = get_arg(&args, "--lr").and_then(|v| v.parse().ok()).unwrap_or(1e-4);
    let head_lr: f32 = get_arg(&args, "--head-lr").and_then(|v| v.parse().ok()).unwrap_or(5e-4);
    let grad_accum: usize = get_arg(&args, "--grad-accum").and_then(|v| v.parse().ok()).unwrap_or(4);
    let max_seq_len: usize = get_arg(&args, "--max-seq-len").and_then(|v| v.parse().ok()).unwrap_or(4096);
    let wd: f32 = get_arg(&args, "--weight-decay").and_then(|v| v.parse().ok()).unwrap_or(0.01);
    let max_gnorm: f32 = get_arg(&args, "--max-grad-norm").and_then(|v| v.parse().ok()).unwrap_or(1.0);
    let seed: u64 = get_arg(&args, "--seed").and_then(|v| v.parse().ok()).unwrap_or(42);
    let init_lora = get_arg(&args, "--init-lora");

    let t0 = Instant::now();
    let tok = Tokenizer::from_file(&tok_path).map_err(|e| format!("load tokenizer: {e}"))?;
    let dp = Path::new(&data_dir);
    let train_raw = load_ptr_jsonl(&dp.join("train.jsonl"))?;
    let val_raw = load_ptr_jsonl(&dp.join("val.jsonl"))?;
    let train_ds = encode_all(&tok, &train_raw, max_seq_len)?;
    let val_ds = encode_all(&tok, &val_raw, max_seq_len)?;
    if train_ds.is_empty() || val_ds.is_empty() {
        return Err("empty pointer dataset".into());
    }
    let max_len = train_ds
        .iter()
        .chain(val_ds.iter())
        .map(|s| s.ids.len())
        .max()
        .unwrap_or(64);
    println!(
        "encoded pointer train={} val={} max_len={max_len} freeze_backbone={freeze_backbone}",
        train_ds.len(),
        val_ds.len()
    );

    let cfg = LoraTrainConfig {
        rank,
        alpha,
        dropout,
        max_seq_len: max_len.min(max_seq_len).max(64),
        seed,
    };
    let mut trainer = SparkLoraTrainer::new(&model_dir, cfg)?;
    let apply_lora = !freeze_backbone || init_lora.is_some();
    if let Some(ref lp) = init_lora {
        trainer.load_lora_weights_from_gguf(lp)?;
        println!("loaded init_lora={lp}");
    }
    let mut head_tr = PointerHeadTrainer::new(T_H, proj_dim, seed ^ 0xabcdef123456789u64);

    let eval_fn = |tr: &SparkLoraTrainer, ht: &mut PointerHeadTrainer| -> Result<(f32, f32, Vec<(Vec<f32>, usize)>), String> {
        let mut loss_sum = 0.0f64;
        let mut hits = 0usize;
        let mut scores_for_cal = Vec::with_capacity(val_ds.len());
        for s in &val_ds {
            let (loss, scores) = tr.forward_backward_pointer(
                &s.ids, &s.opt_positions, s.decide_position, s.label,
                ht, 0.0, apply_lora, false, false, 0,
            )?;
            loss_sum += loss as f64;
            let best = scores
                .iter()
                .enumerate()
                .max_by(|a, b| a.1.partial_cmp(b.1).unwrap_or(std::cmp::Ordering::Equal))
                .map(|(i, _)| i)
                .unwrap_or(0);
            if best == s.label {
                hits += 1;
            }
            scores_for_cal.push((scores, s.label));
        }
        let d = val_ds.len().max(1) as f64;
        Ok(((loss_sum / d) as f32, (hits as f64 / d) as f32, scores_for_cal))
    };

    let (val_before, acc_before, _) = eval_fn(&trainer, &mut head_tr)?;
    println!("pointer val_before={val_before:.4} acc_before={acc_before:.3}");

    let mut rng_state = seed ^ 0xd1b54a32d192ed03u64;
    let mut next_u64 = || {
        rng_state = rng_state.wrapping_add(0x9e3779b97f4a7c15);
        let mut z = rng_state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        z ^ (z >> 31)
    };

    let mut best_val = val_before;
    let mut best_acc = acc_before;
    let mut best_head = head_tr.head.clone();
    let mut best_lora = if !freeze_backbone { Some(trainer.snapshot_loras_cpu()?) } else { None };
    let mut history = Vec::new();

    for ep in 1..=epochs {
        let tep = Instant::now();
        let mut order: Vec<usize> = (0..train_ds.len()).collect();
        for i in (1..order.len()).rev() {
            let j = (next_u64() as usize) % (i + 1);
            order.swap(i, j);
        }
        if !freeze_backbone {
            trainer.zero_grads()?;
        }
        head_tr.zero_grads();
        let mut ep_loss = 0.0f64;
        let mut ep_hits = 0usize;
        for (step_i, &idx) in order.iter().enumerate() {
            let s = &train_ds[idx];
            let sample_seed = next_u64();
            let (loss, scores) = trainer.forward_backward_pointer(
                &s.ids,
                &s.opt_positions,
                s.decide_position,
                s.label,
                &mut head_tr,
                1.0 / (grad_accum as f32),
                apply_lora,
                true,
                !freeze_backbone,
                sample_seed,
            )?;
            ep_loss += loss as f64;
            let best = scores
                .iter()
                .enumerate()
                .max_by(|a, b| a.1.partial_cmp(b.1).unwrap_or(std::cmp::Ordering::Equal))
                .map(|(i, _)| i)
                .unwrap_or(0);
            if best == s.label {
                ep_hits += 1;
            }
            if (step_i + 1) % grad_accum == 0 || step_i + 1 == order.len() {
                let _ = head_tr.step_adamw(head_lr, wd, max_gnorm);
                if !freeze_backbone {
                    let _ = trainer.step_adamw(lr, wd, max_gnorm)?;
                }
            }
        }
        let (vl, va, _) = eval_fn(&trainer, &mut head_tr)?;
        let td = order.len().max(1) as f64;
        let row = PtrEpochRow {
            epoch: ep,
            train_loss: (ep_loss / td) as f32,
            train_acc: (ep_hits as f64 / td) as f32,
            val_loss: vl,
            val_acc: va,
            elapsed_s: tep.elapsed().as_secs_f32(),
        };
        println!("pointer epoch {ep}/{epochs}: {}", serde_json::to_string(&row).unwrap_or_default());
        if vl <= best_val {
            best_val = vl;
            best_acc = va;
            best_head = head_tr.head.clone();
            if !freeze_backbone {
                best_lora = Some(trainer.snapshot_loras_cpu()?);
            }
        }
        history.push(row);
    }

    head_tr.head = best_head;
    if let Some(ref snap) = best_lora {
        trainer.restore_loras_cpu(snap)?;
    }
    let (_, _, val_scores) = eval_fn(&trainer, &mut head_tr)?;
    let temperature = fit_temperature(&val_scores);
    head_tr.head.temperature = temperature;
    head_tr.head.save(&out_head)?;
    if let Some(ref lp) = out_lora
        && !freeze_backbone
    {
        trainer.save_gguf(lp)?;
    }
    let meta = PtrTrainMeta {
        engine: "rust/spark-cuda".to_string(),
        model_dir,
        data_dir,
        out_head: out_head.clone(),
        out_lora,
        freeze_backbone,
        proj_dim,
        rank,
        alpha,
        epochs,
        temperature,
        val_loss_best: best_val,
        val_acc_best: best_acc,
        elapsed_s: t0.elapsed().as_secs_f32(),
        history,
    };
    if let Some(mp) = out_meta {
        if let Some(parent) = Path::new(&mp).parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        fs::write(&mp, serde_json::to_string_pretty(&meta).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
    }
    println!("SAVED_POINTER_HEAD {out_head} temperature={temperature:.4}");
    println!("META {}", serde_json::to_string_pretty(&meta).unwrap_or_default());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_pointer_prompt_with_exact_option_and_decide_positions() {
        let tok_path = r"D:\kimi\spark-bench\models\Spark-X2.6-4B-HF\tokenizer.json";
        if !Path::new(tok_path).exists() {
            return;
        }
        let tok = Tokenizer::from_file(tok_path).unwrap();
        let raw = vec![PtrSampleRaw {
            state: "Exit code 0. All tests passed.".into(),
            question: "Contains a defect?".into(),
            options: vec!["No defect".into(), "Real defect".into()],
            label: 0,
        }];
        let enc = encode_all(&tok, &raw, 512).unwrap();
        assert_eq!(enc.len(), 1);
        assert_eq!(enc[0].opt_positions.len(), 2);
        assert!(enc[0].opt_positions[0] < enc[0].opt_positions[1]);
        assert!(enc[0].opt_positions[1] < enc[0].decide_position);
        assert!(enc[0].decide_position < enc[0].ids.len());
    }
}
