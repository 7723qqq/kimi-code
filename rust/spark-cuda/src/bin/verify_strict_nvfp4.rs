use std::ffi::c_void;

use spark_cuda::model::{H, N_HEADS, NvMode, SparkTargetEngine, VOCAB};
use tokenizers::Tokenizer;

fn e2m1_val(nib: u8) -> f32 {
    const LUT: [f32; 16] = [0.0, 0.5, 1.0, 1.5, 2.0, 3.0, 4.0, 6.0, 0.0, -0.5, -1.0, -1.5, -2.0, -3.0, -4.0, -6.0];
    LUT[(nib & 15) as usize]
}

fn f32_to_bf16_bits(x: f32) -> u16 {
    (x.to_bits() >> 16) as u16
}

fn read_f32(tgt: &SparkTargetEngine, ptr: u64, n: usize) -> Result<Vec<f32>, String> {
    let mut b = vec![0u8; n * 4];
    tgt.ctx.dtoh_sync(&mut b, ptr)?;
    Ok(b.chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect())
}

fn cosine(a: &[f32], b: &[f32]) -> f64 {
    let (mut ab, mut aa, mut bb) = (0.0f64, 0.0f64, 0.0f64);
    for (&x, &y) in a.iter().zip(b) {
        let (xd, yd) = (x as f64, y as f64);
        ab += xd * yd; aa += xd * xd; bb += yd * yd;
    }
    ab / (aa.sqrt() * bb.sqrt()).max(1e-30)
}

fn kl_and_ppl(p_logits: &[f32], q_logits: &[f32], next_tok: usize) -> (f64, f64) {
    let mp = p_logits.iter().copied().fold(f32::NEG_INFINITY, f32::max) as f64;
    let mq = q_logits.iter().copied().fold(f32::NEG_INFINITY, f32::max) as f64;
    let zp: f64 = p_logits.iter().map(|&x| (x as f64 - mp).exp()).sum();
    let zq: f64 = q_logits.iter().map(|&x| (x as f64 - mq).exp()).sum();
    let (lmp, lmq) = (mp + zp.ln(), mq + zq.ln());
    let mut kl = 0.0f64;
    for (&px, &qx) in p_logits.iter().zip(q_logits) {
        let lp = px as f64 - lmp;
        let lq = qx as f64 - lmq;
        kl += lp.exp() * (lp - lq);
    }
    let nll = -(q_logits[next_tok] as f64 - lmq);
    (kl, nll)
}

fn argmax(v: &[f32]) -> usize {
    v.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).unwrap().0
}

fn eval_prompt(tgt: &SparkTargetEngine, ids: &[i32]) -> Result<(Vec<Vec<f32>>, f64), String> {
    tgt.clear_kv()?;
    let mut all = Vec::with_capacity(ids.len() - 1);
    let mut nll_sum = 0.0f64;
    for (pos, &tok) in ids[..ids.len() - 1].iter().enumerate() {
        tgt.set_pos(pos as i32)?;
        tgt.embed_tokens(&[tok])?;
        tgt.forward_graph_body(1, false, true)?;
        let l = read_f32(tgt, tgt.d_logits, VOCAB)?;
        let (_, nll) = kl_and_ppl(&l, &l, ids[pos + 1] as usize);
        nll_sum += nll;
        all.push(l);
    }
    Ok((all, (nll_sum / (ids.len() - 1) as f64).exp()))
}

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().collect();
    let weight_search = args.iter().any(|a| a == "--scale-search" || a == "--ss");
    let global_scale = args.iter().any(|a| a == "--global-scale" || a == "--gs");
    let use_rht = args.iter().any(|a| a == "--rht" || a == "--wht");
    let quick = args.iter().any(|a| a == "--quick");
    // 1. Check weight RNE conversion directly via nv_bf16_to_nvfp4_rm
    let bf16_dir = r"D:\kimi\spark-bench\models\Spark-X2.6-4B-HF";
    let q80_path = r"D:\kimi\spark-bench\models\Spark-X2.6-4B-Q8_0.gguf";
    let q4k_path = r"D:\kimi\spark-bench\models\Spark-X2.6-4B-Q4_K_M.gguf";
    let tok = Tokenizer::from_file(r"D:\kimi\spark-bench\models\Spark-X2.6-4B-HF\tokenizer.json")
        .map_err(|e| format!("tok load: {e}"))?;
    let text = if let Ok(pf) = std::env::var("SPARK_NVFP4_PROMPT_FILE") {
        std::fs::read_to_string(&pf).map_err(|e| format!("prompt file {pf}: {e}"))?
    } else {
        std::env::var("SPARK_NVFP4_PROMPT").unwrap_or_else(|_| "<｜start▁of▁sentence｜><|System|>\nyou are a helpful assistant.<｜end▁of▁sentence｜><｜start▁of▁sentence｜><|User|>Explain how grouped-query attention (GQA) and FlashAttention reduce KV cache memory and HBM bandwidth in modern Transformer inference.<｜end▁of▁sentence｜><｜start▁of▁sentence｜><|Bot|></think>GQA shares K/V heads across multiple Q heads so the KV cache shrinks by the group factor, while FlashAttention tiles Q, K, and V inside SRAM using online softmax to avoid materializing the full N×N attention matrix in HBM.".to_string())
    };
    let ids: Vec<i32> = tok.encode(text.as_str(), false).unwrap().get_ids().iter().map(|&x| x as i32).collect();
    println!("Eval prompt length: {} tokens", ids.len());

    // Run BF16 -> strict NVFP4 W4xA4 (RNE, ceil=0)
    let (logits_bf16, ppl_bf16) = {
        let tgt = SparkTargetEngine::load_nvfp4_full_opts(
            bf16_dir,
            4096,
            NvMode::W4A4ExactK16,
            false,
            true,
            use_rht,
            weight_search || global_scale,
            global_scale,
        )?;
        let nv = tgt.nv.as_ref().unwrap();
        // Verify all 14 IEEE-RNE midpoints on nv_bf16_to_nvfp4_rm!
        let vals: [f32; 16] = [
            6.0, -6.0,
            0.25, 0.75, 1.25, 1.75, 2.5, 3.5, 5.0,
            -0.25, -0.75, -1.25, -1.75, -2.5, -3.5, -5.0,
        ];
        let expect: [f32; 16] = [
            6.0, -6.0,
            0.0, 1.0, 1.0, 2.0, 2.0, 4.0, 4.0,
            0.0, -1.0, -1.0, -2.0, -2.0, -4.0, -4.0,
        ];
        let raw_b: Vec<u8> = vals.iter().flat_map(|&v| f32_to_bf16_bits(v).to_le_bytes()).collect();
        let d_in = tgt.ctx.alloc(32)?;
        let d_fp4 = tgt.ctx.alloc(8)?;
        let d_e4 = tgt.ctx.alloc(1)?;
        tgt.ctx.htod_sync(d_in, &raw_b)?;
        let (mut ni, mut ki, mut ci, gw) = (1i32, 16i32, 0i32, 1.0f32);
        tgt.ctx.launch(nv.k.bf16_to_nvfp4_rm, (1, 1, 1), (32, 1, 1), 0, &mut [
            (&d_in as *const u64) as *mut c_void,
            (&d_fp4 as *const u64) as *mut c_void,
            (&d_e4 as *const u64) as *mut c_void,
            (&mut ni as *mut i32) as *mut c_void,
            (&mut ki as *mut i32) as *mut c_void,
            (&gw as *const f32) as *mut c_void,
            (&mut ci as *mut i32) as *mut c_void,
        ])?;
        let mut out_fp4 = [0u8; 8];
        let mut out_e4 = [0u8; 1];
        tgt.ctx.dtoh_sync(&mut out_fp4, d_fp4)?;
        tgt.ctx.dtoh_sync(&mut out_e4, d_e4)?;
        let mut errs = 0usize;
        for i in 0..16 {
            let nib = if i & 1 == 0 { out_fp4[i / 2] & 15 } else { out_fp4[i / 2] >> 4 };
            let got = e2m1_val(nib);
            if got != expect[i] {
                println!("  RNE FAIL idx={i}: in={} got={got} expect={} (e4=0x{:02x})", vals[i], expect[i], out_e4[0]);
                errs += 1;
            }
        }
        println!("[{}] nv_bf16_to_nvfp4_rm IEEE-RNE 14 midpoints (e4=0x{:02x}): {}/16 exact", if errs == 0 { "PASS" } else { "FAIL" }, out_e4[0], 16 - errs);

        // Verify nv_gate_proj_sigmoid_w4a4 vs nv_w4a4_m1 on layer 0 gate weight
        let nl0 = &nv.layers[0];
        let mut m1 = 1i32;
        let mut h_i = H as i32;
        let mut nh_i = N_HEADS as i32;
        let mut one_i = 1i32;
        let mut eps = 1e-6f32;
        let mut zero_i = 0i32;
        let null_u64 = 0u64;
        tgt.set_pos(0)?;
        tgt.embed_tokens(&[ids[0]])?;
        tgt.ctx.launch(nv.k.res_rmsnorm_nvfp4_fast, (1, 1, 1), (512, 1, 1), 0, &mut [
            (&tgt.d_x as *const u64) as *mut c_void, (&null_u64 as *const u64) as *mut c_void,
            (&tgt.layers[0].attn_norm as *const u64) as *mut c_void, (&null_u64 as *const u64) as *mut c_void,
            (&nv.d_xf4 as *const u64) as *mut c_void, (&nv.d_xe4 as *const u64) as *mut c_void,
            (&nv.d_xgs as *const u64) as *mut c_void, (&mut h_i as *mut i32) as *mut c_void,
            (&mut one_i as *mut i32) as *mut c_void, (&mut eps as *mut f32) as *mut c_void,
            (&mut zero_i as *mut i32) as *mut c_void, (&mut zero_i as *mut i32) as *mut c_void,
        ])?;
        tgt.ctx.launch(nv.k.gate_proj_sigmoid_w4a4, (N_HEADS as u32, 1, 1), (256, 1, 1), 0, &mut [
            (&nl0.gate.fp4_rm as *const u64) as *mut c_void, (&nl0.gate.e4_rm as *const u64) as *mut c_void,
            (&nv.d_xf4 as *const u64) as *mut c_void, (&nv.d_xe4 as *const u64) as *mut c_void,
            (&nv.d_xgs as *const u64) as *mut c_void, (&tgt.d_gate as *const u64) as *mut c_void,
            (&mut h_i as *mut i32) as *mut c_void, (&mut nh_i as *mut i32) as *mut c_void,
            (&mut m1 as *mut i32) as *mut c_void, (&nl0.gate.g_w as *const f32) as *mut c_void,
        ])?;
        let g_got = read_f32(&tgt, tgt.d_gate, N_HEADS)?;
        tgt.ctx.launch(nv.k.w4a4_m1, (1, 1, 1), (128, 1, 1), 0, &mut [
            (&nl0.gate.fp4_rm as *const u64) as *mut c_void, (&nl0.gate.e4_rm as *const u64) as *mut c_void,
            (&nv.d_xf4 as *const u64) as *mut c_void, (&nv.d_xe4 as *const u64) as *mut c_void,
            (&nv.d_xgs as *const u64) as *mut c_void, (&tgt.d_gate as *const u64) as *mut c_void,
            (&mut nh_i as *mut i32) as *mut c_void, (&mut h_i as *mut i32) as *mut c_void,
            (&nl0.gate.g_w as *const f32) as *mut c_void,
        ])?;
        let g_ref_raw = read_f32(&tgt, tgt.d_gate, N_HEADS)?;
        let g_max = g_got.iter().zip(&g_ref_raw).map(|(&a, &r)| (a - 1.0 / (1.0 + (-r).exp())).abs()).fold(0.0f32, f32::max);
        println!("[{}] nv_gate_proj_sigmoid_w4a4 vs sigmoid(w4a4_m1): max_abs={g_max:.3e}", if g_max < 1e-6 { "PASS" } else { "FAIL" });
        for p in [d_in, d_fp4, d_e4] { tgt.ctx.free(p); }

        eval_prompt(&tgt, &ids)?
    };

    // Run BF16 -> strict NVFP4 W4xA4 (ceil=1) for A/B
    let (logits_bf16_ceil, ppl_bf16_ceil) = if quick {
        (Vec::new(), f64::NAN)
    } else {
        let tgt = SparkTargetEngine::load_nvfp4_mode_opts(bf16_dir, 4096, NvMode::W4A4ExactK16, true)?;
        eval_prompt(&tgt, &ids)?
    };

    // Run Q8_0 -> strict NVFP4 W4xA4 (RNE, ceil=0)
    let (logits_q80nv, ppl_q80nv) = if quick {
        (Vec::new(), f64::NAN)
    } else {
        let tgt = SparkTargetEngine::load_nvfp4_full_opts(
            q80_path,
            4096,
            NvMode::W4A4ExactK16,
            false,
            true,
            use_rht,
            weight_search || global_scale,
            global_scale,
        )?;
        eval_prompt(&tgt, &ids)?
    };

    // Run Q4_K_M baseline reference
    let (logits_ref, ppl_ref) = {
        let tgt = SparkTargetEngine::load(q4k_path, 4096)?;
        eval_prompt(&tgt, &ids)?
    };

    let summarize = |lbl: &str, ls: &[Vec<f32>], ppl: f64| {
        let (mut cs, mut ks, mut t1) = (0.0f64, 0.0f64, 0usize);
        for (i, (pr, lq)) in logits_ref.iter().zip(ls).enumerate() {
            cs += cosine(pr, lq);
            ks += kl_and_ppl(pr, lq, ids[i + 1] as usize).0;
            if argmax(pr) == argmax(lq) { t1 += 1; }
        }
        let n = logits_ref.len() as f64;
        println!("  {lbl:<46} cos={:.6} KL={:.4} top1={t1:>3}/{} ({:.1}%) PPL={ppl:.3}", cs / n, ks / n, logits_ref.len(), 100.0 * t1 as f64 / n);
    };
    println!("\n=== Q4_K_M Baseline vs Strict NVFP4 W4xA4 (K=16, gate=NVFP4, ZERO Q8_0/Q8_1) ===");
    println!("  {:<46} PPL={ppl_ref:.3}", "Spark-X2.6-4B Q4_K_M (BF16 embd/head)");
    if !quick {
        summarize("Strict W4xA4 (BF16->NVFP4, RNE, ceil=0)", &logits_bf16, ppl_bf16);
        summarize("Strict W4xA4 (BF16->NVFP4, RNE, ceil=1)", &logits_bf16_ceil, ppl_bf16_ceil);
        summarize("Strict W4xA4 (Q8_0->NVFP4, RNE, ceil=0)", &logits_q80nv, ppl_q80nv);
    } else {
        let tag = if global_scale { "SS+GS" } else if weight_search { "SS" } else if use_rht { "RHT" } else { "BASE" };
        summarize(&format!("Strict W4xA4 BF16 [{tag}]"), &logits_bf16, ppl_bf16);
    }
    Ok(())
}
