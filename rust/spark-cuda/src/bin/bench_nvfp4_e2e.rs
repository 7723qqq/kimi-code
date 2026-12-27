use std::time::Instant;

use spark_cuda::cuda::CuGraphExec;
use spark_cuda::dspark::{BLOCK_SIZE, DSparkDraftEngine};
use spark_cuda::model::{NvMode, SparkTargetEngine, VOCAB};
use tokenizers::Tokenizer;

fn read_logits_f32(tgt: &SparkTargetEngine) -> Result<Vec<f32>, String> {
    let mut b = vec![0u8; VOCAB * 4];
    tgt.ctx.dtoh_sync(&mut b, tgt.d_logits)?;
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

fn kl_div(p_logits: &[f32], q_logits: &[f32]) -> f64 {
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
    kl
}

fn argmax(v: &[f32]) -> usize {
    v.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).unwrap().0
}

fn time_graph(tgt: &SparkTargetEngine, ev_s: spark_cuda::cuda::CuEvent, ev_e: spark_cuda::cuda::CuEvent, g: CuGraphExec, warm: usize, iters: usize) -> Result<f64, String> {
    for _ in 0..warm { tgt.ctx.launch_graph(g)?; }
    tgt.ctx.sync()?;
    tgt.ctx.record_event(ev_s)?;
    for _ in 0..iters { tgt.ctx.launch_graph(g)?; }
    tgt.ctx.record_event(ev_e)?;
    tgt.ctx.sync()?;
    Ok(tgt.ctx.elapsed_ms(ev_s, ev_e)? as f64 / iters as f64)
}

fn spec_generate(
    tgt: &SparkTargetEngine,
    dft: &DSparkDraftEngine,
    prompt_ids: &[i32],
    max_new: usize,
) -> Result<(Vec<i32>, f64, usize, usize, usize, f64, f64, f64), String> {
    let g8 = tgt.graph_m8.unwrap();
    let gd = dft.graph_draft.unwrap();
    tgt.clear_kv()?;
    dft.clear_kv(tgt)?;
    let mut pos = 0i32;
    let mut last_tok = 0i32;
    for chunk in prompt_ids.chunks(BLOCK_SIZE + 1) {
        let m = chunk.len();
        tgt.set_pos(pos)?;
        tgt.embed_tokens(chunk)?;
        tgt.forward_graph_body(m, true, true)?;
        let toks = tgt.read_tokens(m)?;
        last_tok = toks[m - 1];
        dft.inject_ctx(tgt, pos, m)?;
        pos += m as i32;
    }
    let mut out = vec![last_tok];
    let mut anchor = last_tok;
    let (mut steps, mut drafted, mut acc) = (0usize, 0usize, 0usize);
    let (mut t_d, mut t_v, mut t_i) = (0.0f64, 0.0f64, 0.0f64);
    let t_wall = Instant::now();
    while out.len() < max_new {
        steps += 1;
        let td = Instant::now();
        dft.set_draft_inputs(tgt, pos, anchor)?;
        tgt.ctx.launch_graph(gd)?;
        let (draft_toks, _confs) = dft.read_draft_toks_and_confs(tgt)?;
        t_d += td.elapsed().as_secs_f64() * 1000.0;
        drafted += BLOCK_SIZE;

        let tv = Instant::now();
        tgt.set_pos(pos)?;
        let mut ver_in = [0i32; BLOCK_SIZE + 1];
        ver_in[0] = anchor;
        ver_in[1..].copy_from_slice(&draft_toks);
        tgt.embed_tokens(&ver_in)?;
        tgt.ctx.launch_graph(g8)?;
        let tgt_toks = tgt.read_tokens(BLOCK_SIZE + 1)?;
        t_v += tv.elapsed().as_secs_f64() * 1000.0;

        let mut n_acc = 1usize;
        let mut next_anchor = tgt_toks[0];
        let mut done = false;
        for i in 0..=BLOCK_SIZE {
            let tt = tgt_toks[i];
            if tt == 1 { done = true; break; }
            out.push(tt);
            if out.len() >= max_new { done = true; break; }
            if i < BLOCK_SIZE && tt == draft_toks[i] {
                acc += 1;
                n_acc = i + 2;
                continue;
            }
            n_acc = i + 1;
            next_anchor = tt;
            break;
        }
        if done { break; }
        let ti = Instant::now();
        dft.inject_ctx(tgt, pos, n_acc)?;
        t_i += ti.elapsed().as_secs_f64() * 1000.0;
        pos += n_acc as i32;
        anchor = next_anchor;
    }
    let wall_ms = t_wall.elapsed().as_secs_f64() * 1000.0;
    Ok((out, wall_ms, steps, drafted, acc, t_d, t_v, t_i))
}

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().collect();
    let use_q4k = args.iter().any(|a| a == "--q4k");
    let use_w4a8 = args.iter().any(|a| a == "--w4a8");
    let use_approx_k64 = args.iter().any(|a| a == "--approx-k64" || a == "--w4a4-k64");
    let from_q80 = args.iter().any(|a| a == "--from-q80");
    let use_ceil = args.iter().any(|a| a == "--ceil");
    let use_wht = args.iter().any(|a| a == "--wht");
    let weight_search = args.iter().any(|a| a == "--scale-search" || a == "--ss");
    let global_scale = args.iter().any(|a| a == "--global-scale" || a == "--gs");
    let nv_mode = if use_q4k {
        None
    } else if use_w4a8 {
        Some(NvMode::W4A8)
    } else if use_approx_k64 {
        Some(NvMode::W4A4FastK64)
    } else {
        Some(NvMode::W4A4ExactK16)
    };
    let use_nvfp4 = nv_mode.is_some();
    let src_tag = if use_q4k {
        "Q4_K_M"
    } else if use_w4a8 || from_q80 {
        "from Q8_0 GGUF"
    } else {
        "direct from BF16 safetensors"
    };
    let ceil_tag = if use_ceil { "ceil" } else { "RNE" };
    let mode_label = nv_mode
        .map(|m| format!("{} [{src_tag}, {ceil_tag}]", m.label()))
        .unwrap_or_else(|| "Q4_K_M".to_string());
    let tgt_path = if use_q4k {
        r"D:\kimi\spark-bench\models\Spark-X2.6-4B-Q4_K_M.gguf"
    } else if use_w4a8 || from_q80 {
        r"D:\kimi\spark-bench\models\Spark-X2.6-4B-Q8_0.gguf"
    } else {
        r"D:\kimi\spark-bench\models\Spark-X2.6-4B-HF"
    };
    let dft_path = r"D:\kimi\spark-bench\models\Spark-X2.6-4B-DSpark-Q4_0.gguf";
    let tok = Tokenizer::from_file(r"D:\kimi\spark-bench\models\Spark-X2.6-4B-HF\tokenizer.json")
        .map_err(|e| format!("tok load: {e}"))?;

    let t0 = Instant::now();
    let mut tgt = if let Some(mode) = nv_mode {
        if weight_search || global_scale || use_wht {
            SparkTargetEngine::load_nvfp4_full_opts(
                tgt_path,
                4096,
                mode,
                use_ceil,
                mode != NvMode::W4A8,
                use_wht,
                weight_search || global_scale,
                global_scale,
            )?
        } else {
            SparkTargetEngine::load_nvfp4_mode_opts(tgt_path, 4096, mode, use_ceil)?
        }
    } else {
        SparkTargetEngine::load(tgt_path, 4096)?
    };
    let t_tgt = t0.elapsed().as_secs_f64() * 1000.0;
    let (nv_rm, nv_mma) = tgt.nv.as_ref().map(|n| (n.nv_weight_bytes, n.nv_mma_bytes)).unwrap_or((0, 0));
    let mut dft = DSparkDraftEngine::load(&tgt, dft_path)?;
    let (free, total) = tgt.ctx.mem_info()?;
    println!(
        "Loaded {mode_label} + DSpark in {:.0} ms (tgt={:.0} ms) | total_w={:.2} GiB | nv_rm={:.2} GiB | nv_mma={:.2} GiB | draft={:.1} MB | VRAM free={:.1}/{:.1} MiB",
        t0.elapsed().as_secs_f64() * 1000.0, t_tgt,
        tgt.total_weight_bytes as f64 / (1024.0 * 1024.0 * 1024.0),
        nv_rm as f64 / (1024.0 * 1024.0 * 1024.0),
        nv_mma as f64 / (1024.0 * 1024.0 * 1024.0),
        dft.total_weight_bytes as f64 / 1e6,
        free as f64 / 1048576.0, total as f64 / 1048576.0,
    );

    let ev_s = tgt.ctx.create_event()?;
    let ev_e = tgt.ctx.create_event()?;
    let chat_rust = "<｜start▁of▁sentence｜><|System|>\nyou are a helpful assistant.<｜end▁of▁sentence｜><｜start▁of▁sentence｜><|User|>Write a concise Rust function fast_gcd(a: u64, b: u64) -> u64.<｜end▁of▁sentence｜><｜start▁of▁sentence｜><|Bot|></think>";
    let chat_py = "<｜start▁of▁sentence｜><|System|>\nyou are a helpful assistant.<｜end▁of▁sentence｜><｜start▁of▁sentence｜><|User|>Write a complete Python binary search tree class with insert, search, and inorder traversal.<｜end▁of▁sentence｜><｜start▁of▁sentence｜><|Bot|></think>";
    let chat_zh = "<｜start▁of▁sentence｜><|System|>\nyou are a helpful assistant.<｜end▁of▁sentence｜><｜start▁of▁sentence｜><|User|>用简短的话解释什么是 KV Cache。<｜end▁of▁sentence｜><｜start▁of▁sentence｜><|Bot|></think>";
    let chat_zh_long = "<｜start▁of▁sentence｜><|System|>\nyou are a helpful assistant.<｜end▁of▁sentence｜><｜start▁of▁sentence｜><|User|>请详细解释 Transformer 中的 GQA（Grouped-Query Attention）和 FlashAttention 的核心原理、显存节省计算与工程优势。<｜end▁of▁sentence｜><｜start▁of▁sentence｜><|Bot|></think>";

    if nv_mode == Some(NvMode::W4A8) {
        println!("\n=== 1. OPT vs BASE Non-GEMM Parity inside SparkTargetEngine::load_nvfp4 ===");
        let p_ids: Vec<i32> = tok.encode(chat_rust, false).unwrap().get_ids().iter().map(|&x| x as i32).collect();
        let run_1_prompt = |tgt: &mut SparkTargetEngine, fast: bool, fused: bool| -> Result<(Vec<f32>, Vec<i32>), String> {
            tgt.nv.as_mut().unwrap().use_fast_non_gemm = fast;
            tgt.nv.as_mut().unwrap().use_fused_m1_ffn = fused;
            tgt.clear_kv()?;
            let m = p_ids.len();
            let mut pos = 0i32;
            for ch in p_ids.chunks(8) {
                tgt.set_pos(pos)?; tgt.embed_tokens(ch)?;
                tgt.forward_graph_body(ch.len(), false, pos as usize + ch.len() == m)?;
                pos += ch.len() as i32;
            }
            let l0 = read_logits_f32(tgt)?;
            let mut g_ids = vec![argmax(&l0) as i32];
            for step in 0..15 {
                tgt.set_pos(pos + step)?; tgt.embed_tokens(&[g_ids[g_ids.len() - 1]])?;
                tgt.forward_graph_body(1, false, true)?;
                g_ids.push(tgt.read_tokens(1)?[0]);
            }
            Ok((l0, g_ids))
        };
        let (l_base, ids_base) = run_1_prompt(&mut tgt, false, false)?;
        let (l_opt, ids_opt) = run_1_prompt(&mut tgt, true, false)?;
        let (l_fus, ids_fus) = run_1_prompt(&mut tgt, true, true)?;
        println!("  OPT vs BASE (unfused): cos={:.6} KL={:.5} top1={}=={} | 16tok match={}/16",
            cosine(&l_base, &l_opt), kl_div(&l_base, &l_opt), argmax(&l_base), argmax(&l_opt),
            ids_base.iter().zip(&ids_opt).filter(|(a, b)| a == b).count());
        println!("  OPT+fused vs BASE:     cos={:.6} KL={:.5} top1={}=={} | 16tok match={}/16",
            cosine(&l_base, &l_fus), kl_div(&l_base, &l_fus), argmax(&l_base), argmax(&l_fus),
            ids_base.iter().zip(&ids_fus).filter(|(a, b)| a == b).count());

        println!("\n=== 2. M=1 CUDA-Graph Self-Loop tg128 ===");
        for (lbl, fast, fused) in [
            ("NVFP4 BASE non-GEMM unfused", false, false),
            ("NVFP4 OPT  non-GEMM unfused", true,  false),
            ("NVFP4 OPT  non-GEMM + fused", true,  true),
        ] {
            tgt.nv.as_mut().unwrap().use_fast_non_gemm = fast;
            tgt.nv.as_mut().unwrap().use_fused_m1_ffn = fused;
            if let Some(g) = tgt.graph_m1.take() { tgt.ctx.destroy_graph(g); }
            tgt.clear_kv()?; tgt.embed_tokens(&[63842])?;
            tgt.capture_m1_self_loop_graph()?;
            let g1 = tgt.graph_m1.unwrap();
            let ms = time_graph(&tgt, ev_s, ev_e, g1, 0, 128)?;
            println!("  {lbl:<30} {ms:.4} ms/tok | {:>6.2} t/s", 1000.0 / ms);
        }
        tgt.nv.as_mut().unwrap().use_fast_non_gemm = true;
        tgt.nv.as_mut().unwrap().use_fused_m1_ffn = true;
    } else {
        tgt.clear_kv()?; tgt.embed_tokens(&[63842])?;
        tgt.capture_m1_self_loop_graph()?;
        if use_nvfp4 {
            println!("\n=== 2. M=1 CUDA-Graph Self-Loop tg128 ===");
            let g1 = tgt.graph_m1.unwrap();
            let ms = time_graph(&tgt, ev_s, ev_e, g1, 0, 128)?;
            println!("  {mode_label:<30} {ms:.4} ms/tok | {:>6.2} t/s", 1000.0 / ms);
        }
    }

    // 3. M=2 / M=4 / M=8 verify graphs + DSpark draft speed
    tgt.clear_kv()?; dft.clear_kv(&tgt)?;
    tgt.embed_tokens(&[0, 1])?; tgt.capture_m2_verify_graph()?;
    tgt.embed_tokens(&[0, 1, 2, 3])?; tgt.capture_m4_verify_graph()?;
    tgt.embed_tokens(&[0, 1, 2, 3, 4, 5, 6, 7])?; tgt.capture_m8_verify_graph()?;
    dft.set_draft_inputs(&tgt, 0, 0)?; dft.capture_draft_graph(&tgt)?;
    let (g1, g2, g4, g8, gd) = (tgt.graph_m1.unwrap(), tgt.graph_m2.unwrap(), tgt.graph_m4.unwrap(), tgt.graph_m8.unwrap(), dft.graph_draft.unwrap());

    println!("\n=== 3. Target Graph Latency vs Position ===");
    for pos in [64i32, 128, 512, 1024] {
        tgt.set_pos(pos)?; let t1 = time_graph(&tgt, ev_s, ev_e, g1, 5, 30)?;
        tgt.set_pos(pos)?; let t2 = time_graph(&tgt, ev_s, ev_e, g2, 5, 30)?;
        tgt.set_pos(pos)?; let t4 = time_graph(&tgt, ev_s, ev_e, g4, 5, 30)?;
        tgt.set_pos(pos)?; let t8 = time_graph(&tgt, ev_s, ev_e, g8, 5, 30)?;
        println!("  pos={pos:>4}: M1={t1:.3}ms ({:>5.1}t/s) | M2={t2:.3}ms | M4={t4:.3}ms | M8={t8:.3}ms ({:>6.1} tok/s eq)",
            1000.0/t1, 8000.0/t8);
    }
    let td = time_graph(&tgt, ev_s, ev_e, gd, 5, 50)?;
    println!("  PURE DSpark draft: {td:.3} ms/step");

    if use_nvfp4 {
        println!("\n=== 4. Prefill ({mode_label} + last-token NVFP4 lm_head + argmax) ===");
        let ids256: Vec<i32> = (0..256).map(|i| ((i * 37 + 13) % 40000) as i32 + 10).collect();
        tgt.clear_kv()?;
        tgt.forward_prefill_with_loras(&ids256, 0, false, true, &[])?;
        tgt.ctx.sync()?;
        tgt.ctx.record_event(ev_s)?;
        for _ in 0..10 { tgt.forward_prefill_with_loras(&ids256, 0, false, true, &[])?; }
        tgt.ctx.record_event(ev_e)?; tgt.ctx.sync()?;
        let pp256 = tgt.ctx.elapsed_ms(ev_s, ev_e)? as f64 / 10.0;
        println!("  pp256: {pp256:.2} ms ({:.1} t/s)", 256_000.0 / pp256);

        tgt.clear_kv()?;
        tgt.ctx.record_event(ev_s)?;
        for _ in 0..5 {
            tgt.forward_prefill_with_loras(&ids256, 0, false, false, &[])?;
            tgt.forward_prefill_with_loras(&ids256, 256, false, true, &[])?;
        }
        tgt.ctx.record_event(ev_e)?; tgt.ctx.sync()?;
        let pp512 = tgt.ctx.elapsed_ms(ev_s, ev_e)? as f64 / 5.0;
        println!("  pp512 (2x256): {pp512:.2} ms ({:.1} t/s)", 512_000.0 / pp512);
    }

    println!("\n=== 5. Real End-to-End {mode_label} + DSpark Speculative Decoding ===");
    for (name, prompt, max_new) in [
        ("RUST_CODE", chat_rust, 128usize),
        ("PY_BST", chat_py, 256usize),
        ("ZH_SHORT", chat_zh, 128usize),
        ("ZH_LONG", chat_zh_long, 256usize),
    ] {
        let pids: Vec<i32> = tok.encode(prompt, false).unwrap().get_ids().iter().map(|&x| x as i32).collect();
        let (out, wall_ms, steps, drafted, acc, t_d, t_v, t_i) = spec_generate(&tgt, &dft, &pids, max_new)?;
        let tps = out.len() as f64 / (wall_ms / 1000.0);
        println!(
            "  [{name:<9}] tok={:>3} | wall={wall_ms:>6.2} ms | REAL={tps:>6.2} t/s | steps={steps:>3} | acc={acc}/{drafted} ({:.1}%) | mean_len={:.2} | d={:.2} v={:.2} i={:.2} ms/step",
            out.len(), 100.0 * acc as f64 / drafted.max(1) as f64,
            out.len() as f64 / steps.max(1) as f64,
            t_d / steps.max(1) as f64, t_v / steps.max(1) as f64, t_i / steps.max(1) as f64,
        );
        let u32s: Vec<u32> = out.iter().map(|&x| x as u32).collect();
        let txt = tok.decode(&u32s, true).unwrap_or_default();
        println!("    OUT: {:?}", txt.chars().take(180).collect::<String>());
    }

    tgt.ctx.destroy_event(ev_s);
    tgt.ctx.destroy_event(ev_e);
    dft.destroy(&tgt);
    Ok(())
}
