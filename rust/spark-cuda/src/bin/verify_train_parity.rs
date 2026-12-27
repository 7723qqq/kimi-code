use std::env;
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};
use spark_cuda::train::{LoraTrainConfig, SparkLoraTrainer};

#[derive(Deserialize)]
struct ParityInput {
    ids: Vec<i32>,
    labels: Vec<i32>,
    gguf_lora: String,
    model_dir: String,
}

#[derive(Serialize)]
struct GradSummary {
    layer: usize,
    proj: String,
    da: Vec<f32>,
    db: Vec<f32>,
}

#[derive(Serialize)]
struct ParityOutput {
    loss: f32,
    n_valid: usize,
    last_logits: Vec<f32>,
    grads: Vec<GradSummary>,
}

fn main() -> Result<(), String> {
    let args: Vec<String> = env::args().collect();
    let in_path = args.get(1).ok_or("usage: verify_train_parity <input.json> <output.json>")?;
    let out_path = args.get(2).ok_or("usage: verify_train_parity <input.json> <output.json>")?;
    let inp: ParityInput = serde_json::from_str(
        &fs::read_to_string(in_path).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;

    let cfg = LoraTrainConfig {
        rank: 16,
        alpha: 32.0,
        dropout: 0.0,
        max_seq_len: inp.ids.len().max(64),
        seed: 42,
    };
    let trainer = SparkLoraTrainer::new(Path::new(&inp.model_dir), cfg)?;
    trainer.load_lora_weights_from_gguf(&inp.gguf_lora)?;
    let last_logits = trainer.forward_last_logits(&inp.ids)?;
    trainer.zero_grads()?;
    let (loss, n_valid) = trainer.forward_backward_sample(&inp.ids, &inp.labels, 1.0, true, 0)?;

    let mut grads = Vec::new();
    for li in 0..36usize {
        for proj in ["qkv", "down"] {
            let (da, db) = trainer.read_lora_grad(li, proj)?;
            grads.push(GradSummary {
                layer: li,
                proj: proj.to_string(),
                da,
                db,
            });
        }
    }
    let out = ParityOutput {
        loss,
        n_valid,
        last_logits,
        grads,
    };
    fs::write(out_path, serde_json::to_vec(&out).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    println!("PARITY_DONE loss={loss:.6} n_valid={n_valid}");
    Ok(())
}
