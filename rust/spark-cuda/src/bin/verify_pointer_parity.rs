use std::env;
use std::path::Path;

use spark_cuda::engine::SparkEngine;
use spark_cuda::pointer_head::{PointerHead, PointerHeadTrainer, encode_pointer_prompt};
use spark_cuda::train::{LoraTrainConfig, SparkLoraTrainer, T_H};
use tokenizers::Tokenizer;

fn lcg(state: &mut u64) -> f32 {
    *state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
    let u = ((*state >> 40) as f32) / 16777216.0;
    (u * 2.0 - 1.0) * 0.002
}

fn main() -> Result<(), String> {
    let hf_dir = env::args()
        .nth(1)
        .unwrap_or_else(|| r"D:\kimi\spark-bench\models\Spark-X2.6-4B-HF".into());
    let target_gguf = env::args()
        .nth(2)
        .unwrap_or_else(|| r"D:\kimi\spark-bench\models\Spark-X2.6-4B-cal-v5-Q4_K_M.gguf".into());
    let draft_gguf = env::args()
        .nth(3)
        .unwrap_or_else(|| r"D:\kimi\spark-bench\models\Spark-X2.6-4B-DSpark-Q4_0.gguf".into());
    let tok_path = format!("{hf_dir}/tokenizer.json");
    let tok = Tokenizer::from_file(&tok_path).map_err(|e| format!("tokenizer: {e}"))?;

    let state = "Recent edit: cache.rs\nCommand (exit=0): cargo test --lib cache\nOutput: test result: ok. 12 passed; 0 failed.\n".repeat(4);
    let q1 = "Does this edit pass verification?";
    let q2 = "Which action should follow?";
    let opts1 = vec!["No defect".to_string(), "Defect found".to_string()];
    let opts2 = vec!["Keep".to_string(), "Merge".to_string(), "Revert".to_string()];
    let enc1 = encode_pointer_prompt(&tok, &state, q1, &opts1, 512)?;

    let tmp_head = std::env::temp_dir().join(format!("kimi-verify-ptr-{}.gguf", std::process::id()));

    // 1. Trainer joint backward FD check + single step decreases loss!
    {
        let cfg = LoraTrainConfig {
            rank: 16,
            alpha: 32.0,
            dropout: 0.0,
            max_seq_len: enc1.ids.len().max(64),
            seed: 42,
        };
        let trainer = SparkLoraTrainer::new(Path::new(&hf_dir), cfg)?;
        let mut snap = trainer.snapshot_loras_cpu()?;
        let mut rng = 0x9988776655443322u64;
        for (_, b) in &mut snap {
            for v in b.iter_mut() {
                *v = lcg(&mut rng);
            }
        }
        trainer.restore_loras_cpu(&snap)?;

        let mut head_tr = PointerHeadTrainer::new(T_H, 256, 123);
        head_tr.head.temperature = 1.75;
        trainer.zero_grads()?;
        head_tr.zero_grads();
        let (loss0, scores0) = trainer.forward_backward_pointer(
            &enc1.ids, &enc1.opt_positions, enc1.decide_position, 0,
            &mut head_tr, 1.0, true, true, true, 0,
        )?;
        let (_, db35) = trainer.read_lora_grad(35, "down")?;
        let norm2: f64 = db35.iter().map(|&v| (v as f64) * (v as f64)).sum();
        let dir_norm = norm2.sqrt();
        if dir_norm == 0.0 {
            return Err("pointer LoRA grad on layer 35 down.B is zero".into());
        }
        let dir: Vec<f32> = db35.iter().map(|&v| (v as f64 / dir_norm) as f32).collect();
        let idx = 35 * 5 + 4;
        let mut best_rel = f64::INFINITY;
        for eps in [1e-2f32, 5e-2f32, 1e-1f32, 2e-1f32] {
            let mut snap_p = snap.clone();
            let mut snap_m = snap.clone();
            for i in 0..dir.len() {
                snap_p[idx].1[i] += eps * dir[i];
                snap_m[idx].1[i] -= eps * dir[i];
            }
            trainer.restore_loras_cpu(&snap_p)?;
            let (lp, _) = trainer.forward_backward_pointer(
                &enc1.ids, &enc1.opt_positions, enc1.decide_position, 0,
                &mut head_tr, 0.0, true, false, false, 0,
            )?;
            trainer.restore_loras_cpu(&snap_m)?;
            let (lm, _) = trainer.forward_backward_pointer(
                &enc1.ids, &enc1.opt_positions, enc1.decide_position, 0,
                &mut head_tr, 0.0, true, false, false, 0,
            )?;
            let num_dd = (lp as f64 - lm as f64) / (2.0 * eps as f64);
            let rel_err = (num_dd - dir_norm).abs() / dir_norm.max(1e-6);
            println!(
                "PTR_TRAIN_FD eps={eps:.3}: loss0={loss0:.5} ana_dd={dir_norm:.5} num_dd={num_dd:.5} rel_err={rel_err:.4}"
            );
            if num_dd * dir_norm > 0.0 {
                best_rel = best_rel.min(rel_err);
            }
        }
        println!("PTR_TRAIN_SCORES0: {scores0:?}");
        if best_rel > 0.05 {
            return Err(format!("pointer joint FD mismatch: best_rel={best_rel}"));
        }

        // One optimizer step must reduce loss on the sample.
        trainer.restore_loras_cpu(&snap)?;
        let mut mut_tr = trainer;
        mut_tr.zero_grads()?;
        head_tr.zero_grads();
        let (before, _) = mut_tr.forward_backward_pointer(
            &enc1.ids, &enc1.opt_positions, enc1.decide_position, 0,
            &mut head_tr, 1.0, true, true, true, 0,
        )?;
        let _ = head_tr.step_adamw(1e-3, 0.0, 1.0);
        let _ = mut_tr.step_adamw(5e-4, 0.0, 1.0)?;
        let (after, _) = mut_tr.forward_backward_pointer(
            &enc1.ids, &enc1.opt_positions, enc1.decide_position, 0,
            &mut head_tr, 0.0, true, false, false, 0,
        )?;
        println!("PTR_TRAIN_STEP: loss_before={before:.5} loss_after={after:.5}");
        if after >= before {
            return Err(format!("pointer train step did not decrease loss: {before} -> {after}"));
        }
        head_tr.head.save(&tmp_head)?;
    }

    // 2. Inference engine load + prefill vs graph-body row parity + prefix cache reuse!
    {
        let mut eng = SparkEngine::load(&target_gguf, &draft_gguf, &tok_path, 4096)?;
        let heads = eng.load_pointer_head("p0", &tmp_head)?;
        assert_eq!(heads, vec!["p0".to_string()]);

        let _ = PointerHead::load(&tmp_head, T_H)?;
        let h_before = eng.prefix_hits;
        let (s1, p1, sel1, conf1, temp1) = eng.decide_pointer("p0", &state, q1, &opts1)?;
        let h_mid = eng.prefix_hits;
        let (s2, p2, sel2, conf2, temp2) = eng.decide_pointer("p0", &state, q2, &opts2)?;
        let h_after = eng.prefix_hits;
        println!(
            "PTR_ENGINE_Q1: scores={s1:?} probs={p1:?} sel={sel1} conf={conf1:.4} T={temp1:.2} hits_delta={}",
            h_mid - h_before
        );
        println!(
            "PTR_ENGINE_Q2: scores={s2:?} probs={p2:?} sel={sel2} conf={conf2:.4} T={temp2:.2} hits_delta={}",
            h_after - h_mid
        );
        if h_after <= h_mid {
            return Err("expected pointer head KV prefix cache hit on second question for same state".into());
        }
        if (temp1 - 1.75).abs() > 1e-6 || (p1.iter().sum::<f64>() - 1.0).abs() > 1e-6 || (p2.iter().sum::<f64>() - 1.0).abs() > 1e-6 {
            return Err("pointer head probability/temperature check failed".into());
        }

        // Verify prefill (forward_prefill_with_loras) vs graph-body (forward_graph_body_with_loras) hidden row parity on same prompt!
        let short_ids = vec![1i32, 42, 128, 256, 512, 1024, 2048, 4096];
        eng.tgt.clear_kv()?;
        eng.tgt.forward_prefill_with_loras(&short_ids, 0, false, false, &[])?;
        let r_pre = eng.tgt.read_final_norm_rows(true, &[2, 7, 2])?;
        eng.tgt.clear_kv()?;
        eng.tgt.set_pos(0)?;
        eng.tgt.embed_tokens(&short_ids)?;
        eng.tgt.forward_graph_body_with_loras(short_ids.len(), false, false, &[])?;
        let r_grp = eng.tgt.read_final_norm_rows(false, &[2, 7, 2])?;
        assert_eq!(r_pre[0], r_pre[2]);
        assert_eq!(r_grp[0], r_grp[2]);
        let stats = |a: &[f32], b: &[f32]| -> (f32, f32, f64) {
            let mut md = 0.0f32;
            let mut mv = 0.0f32;
            let (mut dot, mut na, mut nb) = (0.0f64, 0.0f64, 0.0f64);
            for (&x, &y) in a.iter().zip(b.iter()) {
                md = md.max((x - y).abs());
                mv = mv.max(x.abs()).max(y.abs());
                dot += (x as f64) * (y as f64);
                na += (x as f64) * (x as f64);
                nb += (y as f64) * (y as f64);
            }
            (md, mv, dot / (na.sqrt() * nb.sqrt()).max(1e-12))
        };
        let (md2, mv2, cos2) = stats(&r_pre[0], &r_grp[0]);
        let (md7, mv7, cos7) = stats(&r_pre[1], &r_grp[1]);
        println!(
            "PTR_NORM_ROW_PARITY: dedup_ok=true row2(max_diff={md2:.4e}/max_val={mv2:.2}/cos={cos2:.7}) row7(max_diff={md7:.4e}/max_val={mv7:.2}/cos={cos7:.7})"
        );
        if cos2 < 0.999 || cos7 < 0.999 {
            return Err(format!("read_final_norm_rows cosine mismatch: cos2={cos2} cos7={cos7}"));
        }
    }

    let _ = std::fs::remove_file(&tmp_head);
    println!("ALL_POINTER_PARITY_OK");
    Ok(())
}
