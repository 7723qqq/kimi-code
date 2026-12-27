use std::ffi::c_void;
use std::fs;
use std::path::Path;
use std::time::Instant;

use spark_cuda::gguf::GgmlType;
use spark_cuda::model::{
    EPS, FFN, H, N_HEADS, N_LAYERS, Q_DIM, SLIDING_WINDOW, SparkTargetEngine,
};
use tokenizers::Tokenizer;

const MAGIC: &[u8; 4] = b"NVIM";
const VERSION: u32 = 1;

fn accum_f32_sq(buf_bytes: &[u8], cols: usize, acc: &mut [f64]) {
    let rows = buf_bytes.len() / (cols * 4);
    for r in 0..rows {
        let base = r * cols * 4;
        for c in 0..cols {
            let off = base + c * 4;
            let v = f32::from_le_bytes([
                buf_bytes[off],
                buf_bytes[off + 1],
                buf_bytes[off + 2],
                buf_bytes[off + 3],
            ]) as f64;
            acc[c] += v * v;
        }
    }
}

fn accum_q81_sq(buf_bytes: &[u8], cols: usize, acc: &mut [f64]) {
    let nb = cols / 32;
    let block_b = 40usize; // float d + float s + int qs[8]
    let rows = buf_bytes.len() / (nb * block_b);
    for r in 0..rows {
        for b in 0..nb {
            let off = (r * nb + b) * block_b;
            let d = f32::from_le_bytes([
                buf_bytes[off],
                buf_bytes[off + 1],
                buf_bytes[off + 2],
                buf_bytes[off + 3],
            ]) as f64;
            let c0 = b * 32;
            for i in 0..32 {
                let q = buf_bytes[off + 8 + i] as i8 as f64;
                let v = q * d;
                acc[c0 + i] += v * v;
            }
        }
    }
}

fn normalize_imp(acc: &[f64], count: usize) -> Vec<f32> {
    let denom = (count.max(1)) as f64;
    let mean_all = acc.iter().sum::<f64>() / (denom * acc.len().max(1) as f64);
    let inv = if mean_all > 0.0 { 1.0 / mean_all } else { 1.0 };
    acc.iter()
        .map(|&s| ((s / denom) * inv).max(1e-4).min(1e6) as f32)
        .collect()
}

fn read_chunk(path: &str, max_chars: usize) -> Option<String> {
    let raw = fs::read_to_string(path).ok()?;
    let clipped: String = raw.chars().take(max_chars).collect();
    if clipped.trim().is_empty() { None } else { Some(clipped) }
}

fn load_calib_texts(repo_root: &Path, jsonl_path: &str) -> Vec<(&'static str, String)> {
    let mut items: Vec<(&'static str, String)> = Vec::new();
    let rust_files = [
        "rust/spark-cuda/src/model/nvfp4.rs",
        "rust/spark-cuda/src/model/prefill.rs",
        "rust/spark-cuda/src/cuda.rs",
        "rust/spark-cuda/src/train/mod.rs",
        "rust/spark-cuda/src/bin/web_chat_nvfp4.rs",
        "rust/spark-cuda/src/bin/verify_sm100_nvfp4.rs",
    ];
    for rel in rust_files {
        let p = repo_root.join(rel);
        if let Some(t) = read_chunk(&p.to_string_lossy(), 1800) {
            items.push(("rust", format!("<｜start▁of▁sentence｜><|User|>审查以下 Rust 代码：\n```rust\n{t}\n```<｜end▁of▁sentence｜><｜start▁of▁sentence｜><|Bot|><think>")));
        }
    }
    let ts_files = [
        "packages/agent-core-v2/src/features/promptOptimizer/sparkToolLoop.ts",
        "packages/agent-core-v2/src/features/edgeCoProcessor/client.ts",
        "packages/agent-core-v2/src/features/edgeCoProcessor/protocol.ts",
        "packages/agent-core-v2/src/features/edgeCoProcessor/nativeRuntime.ts",
        "packages/agent-core-v2/src/features/edgeCoProcessor/grounding.ts",
        "packages/agent-core-v2/src/features/edgeCoProcessor/edgeLifecycle.ts",
    ];
    for rel in ts_files {
        let p = repo_root.join(rel);
        if let Some(t) = read_chunk(&p.to_string_lossy(), 1800) {
            items.push(("ts", format!("<｜start▁of▁sentence｜><|User|>Analyze this TypeScript module:\n```ts\n{t}\n```<｜end▁of▁sentence｜><｜start▁of▁sentence｜><|Bot|><think>")));
        }
    }
    let bun_files = [
        "package.json",
        "packages/agent-core-v2/package.json",
        "packages/agent-core-v2/test/features/promptOptimizer/sparkToolLoop.test.ts",
        "packages/agent-core-v2/test/features/edgeCoProcessor/edgeCoProcessor.test.ts",
    ];
    for rel in bun_files {
        let p = repo_root.join(rel);
        if let Some(t) = read_chunk(&p.to_string_lossy(), 1800) {
            items.push(("bun", format!("<｜start▁of▁sentence｜><|User|>Explain this Bun config/test:\n```\n{t}\n```<｜end▁of▁sentence｜><｜start▁of▁sentence｜><|Bot|><think>")));
        }
    }
    // Also mix diverse Chinese/English/JSON samples from train_v5_hybrid.jsonl
    if let Ok(raw) = fs::read_to_string(jsonl_path) {
        let lines: Vec<&str> = raw.lines().filter(|l| !l.trim().is_empty()).collect();
        let stride = (lines.len() / 8).max(1);
        for i in (0..lines.len()).step_by(stride).take(8) {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(lines[i])
                && let Some(p) = v.get("prompt").and_then(|x| x.as_str())
            {
                let clipped: String = p.chars().take(1200).collect();
                items.push(("jsonl", clipped));
            }
        }
    }
    // Balanced general Chinese & English prose
    items.push(("zh", "<｜start▁of▁sentence｜><|User|>请完整解释 FP16、INT8 和浮点量化在推理与训练中的核心差异，并给出选型建议。<｜end▁of▁sentence｜><｜start▁of▁sentence｜><|Bot|><think>在深度学习部署中，数值精度直接决定了显存占用、带宽压力与矩阵计算吞吐。".to_string()));
    items.push(("en", "<｜start▁of▁sentence｜>The Transformer architecture relies on multi-head self-attention, residual connections, RMSNorm, and gated feed-forward networks. During autoregressive decoding, KV cache bandwidth dominates latency, while prefill is compute-bound on Tensor Cores.".to_string()));
    items
}

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().collect();
    let get_arg = |flag: &str, default: &str| -> String {
        args.windows(2).find(|w| w[0] == flag).map(|w| w[1].clone()).unwrap_or_else(|| default.to_string())
    };
    let model_path = get_arg("--model", r"D:\kimi\spark-bench\models\Spark-X2.6-4B-Q4_K_M.gguf");
    let tok_path = get_arg("--tokenizer", r"D:\kimi\spark-bench\models\Spark-X2.6-4B-HF\tokenizer.json");
    let repo_dir = get_arg("--repo", r"D:\kimi\kimi-code");
    let jsonl_path = get_arg("--jsonl", r"D:\kimi\spark-bench\train-data\train_v5_hybrid.jsonl");
    let out_path = get_arg("--out", r"D:\kimi\spark-bench\models\nvfp4_imp_4b.bin");
    let max_seq: usize = get_arg("--max-seq", "256").parse().unwrap_or(256).clamp(16, 256);

    let t0 = Instant::now();
    let tok = Tokenizer::from_file(&tok_path).map_err(|e| format!("tokenizer: {e}"))?;
    let texts = load_calib_texts(Path::new(&repo_dir), &jsonl_path);
    let mut seqs: Vec<(&'static str, Vec<i32>)> = Vec::new();
    let mut tot_tok = 0usize;
    for (kind, s) in &texts {
        if let Ok(enc) = tok.encode(s.as_str(), false) {
            let mut ids: Vec<i32> = enc.get_ids().iter().map(|&x| x as i32).collect();
            if ids.len() > max_seq { ids.truncate(max_seq); }
            if ids.len() >= 8 {
                tot_tok += ids.len();
                seqs.push((*kind, ids));
            }
        }
    }
    println!("Calibration corpus: {} sequences, {} tokens (max_seq={max_seq})", seqs.len(), tot_tok);
    for kind in ["rust", "ts", "bun", "jsonl", "zh", "en"] {
        let c: usize = seqs.iter().filter(|(k, _)| *k == kind).count();
        let t: usize = seqs.iter().filter(|(k, _)| *k == kind).map(|(_, ids)| ids.len()).sum();
        println!("  [{kind:<5}] seqs={c:2} toks={t:4}");
    }

    let eng = SparkTargetEngine::load(&model_path, 4096)?;
    let mut attn_acc = vec![vec![0.0f64; H]; N_LAYERS];
    let mut ao_acc = vec![vec![0.0f64; Q_DIM]; N_LAYERS];
    let mut ffn_acc = vec![vec![0.0f64; H]; N_LAYERS];
    let mut fd_acc = vec![vec![0.0f64; FFN]; N_LAYERS];

    let mut buf_h = vec![0u8; max_seq * H * 4];
    let mut buf_ao = vec![0u8; max_seq * (Q_DIM / 32) * 40];
    let mut buf_fd = vec![0u8; max_seq * (FFN / 32) * 40];

    let mut h_i = H as i32;
    let mut ffn_i = FFN as i32;
    let mut nh_i = N_HEADS as i32;
    let mut eps = EPS;
    let mut win_i = SLIDING_WINDOW as i32;

    for (si, (_kind, ids)) in seqs.iter().enumerate() {
        let m = ids.len();
        let mut m_i = m as i32;
        eng.clear_kv()?;
        eng.set_pos(0)?;
        let idb: Vec<u8> = ids.iter().flat_map(|x| x.to_le_bytes()).collect();
        eng.ctx.htod_sync(eng.d_p_ids, &idb)?;
        eng.ctx.launch(
            eng.k.embd_lookup_bf16,
            ((H as u32).div_ceil(256), m as u32, 1),
            (256, 1, 1),
            0,
            &mut [
                (&eng.token_embd as *const u64) as *mut c_void,
                (&eng.d_p_ids as *const u64) as *mut c_void,
                (&eng.d_p_x as *const u64) as *mut c_void,
                (&mut h_i as *mut i32) as *mut c_void,
                (&mut m_i as *mut i32) as *mut c_void,
            ],
        )?;
        let mut prev_res = 0u64;
        for (li, lw) in eng.layers.iter().enumerate() {
            eng.ctx.launch(
                eng.k.res_add_rmsnorm_quant_q8_1,
                (m as u32, 1, 1),
                (256, 1, 1),
                0,
                &mut [
                    (&eng.d_p_x as *const u64) as *mut c_void,
                    (&prev_res as *const u64) as *mut c_void,
                    (&lw.attn_norm as *const u64) as *mut c_void,
                    (&eng.d_p_ao as *const u64) as *mut c_void,
                    (&eng.d_p_xq8 as *const u64) as *mut c_void,
                    (&mut h_i as *mut i32) as *mut c_void,
                    (&mut m_i as *mut i32) as *mut c_void,
                    (&mut eps as *mut f32) as *mut c_void,
                ],
            )?;
            let nb_h = m * H * 4;
            eng.ctx.dtoh_sync(&mut buf_h[..nb_h], eng.d_p_ao)?;
            accum_f32_sq(&buf_h[..nb_h], H, &mut attn_acc[li]);

            eng.launch_gemm_batch(&lw.attn_qkv, eng.d_p_xq8, eng.d_p_qkv, m)?;
            if lw.attn_gate.ggml_type == GgmlType::BF16 {
                eng.ctx.launch(
                    eng.k.gate_proj_sigmoid_bf16,
                    (4, m as u32, 1),
                    (128, 1, 1),
                    0,
                    &mut [
                        (&lw.attn_gate.ptr as *const u64) as *mut c_void,
                        (&eng.d_p_ao as *const u64) as *mut c_void,
                        (&eng.d_p_gate as *const u64) as *mut c_void,
                        (&mut h_i as *mut i32) as *mut c_void,
                        (&mut nh_i as *mut i32) as *mut c_void,
                        (&mut m_i as *mut i32) as *mut c_void,
                    ],
                )?;
            } else {
                eng.launch_gemm_batch(&lw.attn_gate, eng.d_p_xq8, eng.d_p_gate, m)?;
                let mut gate_n = (m * N_HEADS) as i32;
                eng.ctx.launch(
                    eng.k.sigmoid_inplace_f32,
                    ((gate_n as u32).div_ceil(128), 1, 1),
                    (128, 1, 1),
                    0,
                    &mut [
                        (&eng.d_p_gate as *const u64) as *mut c_void,
                        (&mut gate_n as *mut i32) as *mut c_void,
                    ],
                )?;
            }
            let mut cap_i = lw.cache_cap as i32;
            let mut sl_i = if lw.is_sliding { 1i32 } else { 0i32 };
            let mut rdim_i = lw.rope_dim;
            let mut rtheta = lw.rope_theta;
            eng.ctx.launch(
                eng.k.rope_kv_write_f16,
                (20, m as u32, 1),
                (256, 1, 1),
                0,
                &mut [
                    (&eng.d_p_qkv as *const u64) as *mut c_void,
                    (&lw.k_cache as *const u64) as *mut c_void,
                    (&lw.v_cache as *const u64) as *mut c_void,
                    (&eng.d_pos as *const u64) as *mut c_void,
                    (&mut m_i as *mut i32) as *mut c_void,
                    (&mut cap_i as *mut i32) as *mut c_void,
                    (&mut sl_i as *mut i32) as *mut c_void,
                    (&mut rdim_i as *mut i32) as *mut c_void,
                    (&mut rtheta as *mut f32) as *mut c_void,
                ],
            )?;
            eng.ctx.launch(
                eng.k.attn_gqa_gated_quant_q8_1,
                (4, m as u32, 1),
                (128, 1, 1),
                0,
                &mut [
                    (&eng.d_p_qkv as *const u64) as *mut c_void,
                    (&lw.k_cache as *const u64) as *mut c_void,
                    (&lw.v_cache as *const u64) as *mut c_void,
                    (&eng.d_p_gate as *const u64) as *mut c_void,
                    (&eng.d_p_ao_q8 as *const u64) as *mut c_void,
                    (&eng.d_pos as *const u64) as *mut c_void,
                    (&mut m_i as *mut i32) as *mut c_void,
                    (&mut cap_i as *mut i32) as *mut c_void,
                    (&mut sl_i as *mut i32) as *mut c_void,
                    (&mut win_i as *mut i32) as *mut c_void,
                ],
            )?;
            let nb_ao = m * (Q_DIM / 32) * 40;
            eng.ctx.dtoh_sync(&mut buf_ao[..nb_ao], eng.d_p_ao_q8)?;
            accum_q81_sq(&buf_ao[..nb_ao], Q_DIM, &mut ao_acc[li]);

            eng.launch_gemm_batch(&lw.attn_out, eng.d_p_ao_q8, eng.d_p_ao, m)?;
            eng.ctx.launch(
                eng.k.res_add_rmsnorm_quant_q8_1,
                (m as u32, 1, 1),
                (256, 1, 1),
                0,
                &mut [
                    (&eng.d_p_x as *const u64) as *mut c_void,
                    (&eng.d_p_ao as *const u64) as *mut c_void,
                    (&lw.ffn_norm as *const u64) as *mut c_void,
                    (&eng.d_p_norm as *const u64) as *mut c_void,
                    (&eng.d_p_xq8 as *const u64) as *mut c_void,
                    (&mut h_i as *mut i32) as *mut c_void,
                    (&mut m_i as *mut i32) as *mut c_void,
                    (&mut eps as *mut f32) as *mut c_void,
                ],
            )?;
            eng.ctx.dtoh_sync(&mut buf_h[..nb_h], eng.d_p_norm)?;
            accum_f32_sq(&buf_h[..nb_h], H, &mut ffn_acc[li]);

            eng.launch_gemm_batch(&lw.ffn_gate, eng.d_p_xq8, eng.d_p_fg, m)?;
            eng.launch_gemm_batch(&lw.ffn_up, eng.d_p_xq8, eng.d_p_fu, m)?;
            eng.ctx.launch(
                eng.k.geglu_tanh_quant_q8_1,
                ((((m * (FFN / 32)) as u32) + 3) / 4, 1, 1),
                (128, 1, 1),
                0,
                &mut [
                    (&eng.d_p_fg as *const u64) as *mut c_void,
                    (&eng.d_p_fu as *const u64) as *mut c_void,
                    (&eng.d_p_fq8 as *const u64) as *mut c_void,
                    (&mut ffn_i as *mut i32) as *mut c_void,
                    (&mut m_i as *mut i32) as *mut c_void,
                ],
            )?;
            let nb_fd = m * (FFN / 32) * 40;
            eng.ctx.dtoh_sync(&mut buf_fd[..nb_fd], eng.d_p_fq8)?;
            accum_q81_sq(&buf_fd[..nb_fd], FFN, &mut fd_acc[li]);

            eng.launch_gemm_batch(&lw.ffn_down, eng.d_p_fq8, eng.d_p_fd, m)?;
            prev_res = eng.d_p_fd;
        }
        if (si + 1) % 6 == 0 || si + 1 == seqs.len() {
            println!("  processed {}/{} sequences ({:.1}s)", si + 1, seqs.len(), t0.elapsed().as_secs_f32());
        }
    }

    let mut blob = Vec::with_capacity(24 + N_LAYERS * (H + Q_DIM + H + FFN) * 4);
    blob.extend_from_slice(MAGIC);
    blob.extend_from_slice(&VERSION.to_le_bytes());
    blob.extend_from_slice(&(N_LAYERS as u32).to_le_bytes());
    blob.extend_from_slice(&(H as u32).to_le_bytes());
    blob.extend_from_slice(&(Q_DIM as u32).to_le_bytes());
    blob.extend_from_slice(&(FFN as u32).to_le_bytes());

    let top3 = |v: &[f32]| -> String {
        let mut idx: Vec<(usize, f32)> = v.iter().copied().enumerate().collect();
        idx.sort_unstable_by(|a, b| b.1.total_cmp(&a.1));
        idx.iter().take(3).map(|(i, val)| format!("ch{i}={val:.1}")).collect::<Vec<_>>().join(", ")
    };
    for li in 0..N_LAYERS {
        let a = normalize_imp(&attn_acc[li], tot_tok);
        let o = normalize_imp(&ao_acc[li], tot_tok);
        let f = normalize_imp(&ffn_acc[li], tot_tok);
        let d = normalize_imp(&fd_acc[li], tot_tok);
        if li == 0 || li == 18 || li == 35 {
            println!("  L{li:02} top3: attn_in=[{}] | ao_in=[{}] | ffn_in=[{}] | fd_in=[{}]",
                top3(&a), top3(&o), top3(&f), top3(&d));
        }
        for vec in [&a, &o, &f, &d] {
            for &x in vec {
                blob.extend_from_slice(&x.to_le_bytes());
            }
        }
    }
    fs::write(&out_path, &blob).map_err(|e| format!("write {out_path}: {e}"))?;
    println!("Wrote {} ({:.2} MiB) in {:.2}s", out_path, blob.len() as f64 / (1024.0 * 1024.0), t0.elapsed().as_secs_f32());
    Ok(())
}
