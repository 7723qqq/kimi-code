use std::ffi::c_void;
use std::time::Instant;

use spark_cuda::engine::{GenerateOptions, SparkEngine};
use spark_cuda::gguf::GgufFile;
use spark_cuda::model::{CORE_END, H, LANG_EARLY_END, N_LAYERS, VOCAB};

fn check_sparse_lang_gguf(path: &str, name: &str) -> Result<(), String> {
    let gguf = GgufFile::open(path)?;
    let mut core_hits = 0usize;
    let mut lang_layers = std::collections::BTreeSet::new();
    for k in gguf.tensors.keys() {
        if let Some(rest) = k.strip_prefix("blk.")
            && let Some((num_s, _)) = rest.split_once('.')
            && let Ok(li) = num_s.parse::<usize>()
        {
            if (LANG_EARLY_END..CORE_END).contains(&li) {
                core_hits += 1;
            } else {
                lang_layers.insert(li);
            }
        }
    }
    let expected = LANG_EARLY_END + (N_LAYERS - CORE_END);
    println!(
        "SPARSE_CHECK {name}: lang_layers={}/{expected} core_leaked_tensors={core_hits} total_tensors={}",
        lang_layers.len(),
        gguf.tensors.len()
    );
    if core_hits != 0 || lang_layers.len() != expected {
        return Err(format!("sparse check failed for {name}: core_hits={core_hits}, layers={}", lang_layers.len()));
    }
    Ok(())
}

fn main() -> Result<(), String> {
    let tgt = r"D:\kimi\spark-bench\models\Spark-X2.6-4B-Q4_K_M.gguf";
    let dft = r"D:\kimi\spark-bench\models\Spark-X2.6-4B-DSpark-Q4_0.gguf";
    let tok = r"D:\kimi\spark-bench\models\Spark-X2.6-4B-HF\tokenizer.json";
    let zh_path = r"D:\kimi\spark-bench\models\loras\modular\lang_zh.gguf";
    let en_path = r"D:\kimi\spark-bench\models\loras\modular\lang_en.gguf";

    check_sparse_lang_gguf(zh_path, "lang_zh")?;
    check_sparse_lang_gguf(en_path, "lang_en")?;

    let t0 = Instant::now();
    let mut eng = SparkEngine::load(tgt, dft, tok, 2048)?;
    eng.load_lora("lang_zh", zh_path)?;
    eng.load_lora("lang_en", en_path)?;
    println!("Loaded clean base + lang_zh + lang_en in {:.0} ms", t0.elapsed().as_secs_f64() * 1000.0);

    let opts = GenerateOptions {
        max_tokens: 96,
        temperature: 0.0,
        top_p: 1.0,
        conf_thresh: 0.40,
        loop_escape: false,
        ..GenerateOptions::default()
    };

    let zh_prompt = "<｜start▁of▁sentence｜><|System|>\nyou are a helpful assistant.<｜end▁of▁sentence｜><｜start▁of▁sentence｜><|User|>图卢兹的绵羊数量是查尔斯顿的两倍。查尔斯顿的绵羊数量是西雅图的 4 倍。如果西雅图有 20 只绵羊，一共有多少只绵羊？请简短作答。<｜end▁of▁sentence｜><｜start▁of▁sentence｜><|Bot|></think>";
    let en_prompt = "<｜start▁of▁sentence｜><|System|>\nyou are a helpful assistant.<｜end▁of▁sentence｜><｜start▁of▁sentence｜><|User|>Toulouse has twice as many sheep as Charleston. Charleston has 4 times as many sheep as Seattle. If Seattle has 20 sheep, how many sheep total? Answer briefly.<｜end▁of▁sentence｜><｜start▁of▁sentence｜><|Bot|></think>";

    // 1. Fluency & non-collapse check + LRU graph cache timing
    println!("\n=== GENERATION & LRU GRAPH CACHE ===");
    eng.set_loras(&[])?;
    eng.clear_kv_cache()?;
    let r_bz = eng.generate(zh_prompt, &opts)?;
    println!("BASE on ZH ({:.1}ms, {:.1}t/s): {:?}", r_bz.wall_ms, r_bz.tps, r_bz.text.trim());

    let t1 = Instant::now();
    eng.set_loras(&[("lang_zh".to_string(), 1.0)])?;
    eng.clear_kv_cache()?;
    let r_lz1 = eng.generate(zh_prompt, &opts)?;
    println!("LANG_ZH cold ({:.1}ms, {:.1}t/s, wall_gen={:.1}ms): {:?}", t1.elapsed().as_secs_f64() * 1000.0, r_lz1.tps, r_lz1.wall_ms, r_lz1.text.trim());

    eng.set_loras(&[])?;
    eng.clear_kv_cache()?;
    let r_be = eng.generate(en_prompt, &opts)?;
    println!("BASE on EN ({:.1}ms, {:.1}t/s): {:?}", r_be.wall_ms, r_be.tps, r_be.text.trim());

    let t2 = Instant::now();
    eng.set_loras(&[("lang_en".to_string(), 1.0)])?;
    eng.clear_kv_cache()?;
    let r_le1 = eng.generate(en_prompt, &opts)?;
    println!("LANG_EN cold ({:.1}ms, {:.1}t/s, wall_gen={:.1}ms): {:?}", t2.elapsed().as_secs_f64() * 1000.0, r_le1.tps, r_le1.wall_ms, r_le1.text.trim());

    // Switch back -> should hit LRU graph pool with ZERO re-capture!
    let t3 = Instant::now();
    eng.set_loras(&[("lang_zh".to_string(), 1.0)])?;
    eng.clear_kv_cache()?;
    let r_lz2 = eng.generate(zh_prompt, &opts)?;
    let lru_zh_exact = r_lz1.text == r_lz2.text;
    println!("LANG_ZH warm LRU ({:.1}ms, wall_gen={:.1}ms, exact={lru_zh_exact})", t3.elapsed().as_secs_f64() * 1000.0, r_lz2.wall_ms);

    let t4 = Instant::now();
    eng.set_loras(&[("lang_en".to_string(), 1.0)])?;
    eng.clear_kv_cache()?;
    let r_le2 = eng.generate(en_prompt, &opts)?;
    let lru_en_exact = r_le1.text == r_le2.text;
    println!("LANG_EN warm LRU ({:.1}ms, wall_gen={:.1}ms, exact={lru_en_exact})", t4.elapsed().as_secs_f64() * 1000.0, r_le2.wall_ms);
    if !lru_zh_exact || !lru_en_exact {
        return Err("LRU graph cache produced non-deterministic output".into());
    }

    // 2. Sub-vocab lm_head (Kyutai EMNLP 2026) parity & real cold-L2 speed benchmark
    println!("\n=== SUB-VOCAB lm_head BENCHMARK & EXACT PARITY ===");
    eng.set_loras(&[])?;
    let flush_bytes = 96usize * 1024 * 1024;
    let flush_dev = eng.tgt.ctx.alloc(flush_bytes)?;
    let ev_s = eng.tgt.ctx.create_event()?;
    let ev_e = eng.tgt.ctx.create_event()?;
    let d_y_sub = eng.tgt.ctx.alloc(8 * VOCAB * 4)?;
    let d_p_v = eng.tgt.d_part_val;
    let d_p_i = eng.tgt.d_part_idx;
    let d_out = eng.tgt.d_out_tok;

    let ids_in = [100i32, 200, 300, 400, 500, 600, 700, 800];
    eng.tgt.set_pos(0)?;
    eng.tgt.embed_tokens(&ids_in)?;
    eng.tgt.forward_graph_body_with_loras(8, false, true, &[])?;
    let mut full_b = vec![0u8; 8 * VOCAB * 4];
    eng.tgt.ctx.dtoh_sync(&mut full_b, eng.tgt.d_logits)?;
    let full_logits: Vec<f32> = full_b.chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect();

    // Benchmark full M=8 baseline
    let mut full_sum = 0.0f64;
    let iters = 16usize;
    for _ in 0..iters {
        eng.tgt.ctx.zero_async(flush_dev, flush_bytes)?;
        eng.tgt.ctx.record_event(ev_s)?;
        let mut n_i = VOCAB as i32;
        let mut k_i = H as i32;
        let mut m_i = 8i32;
        eng.tgt.ctx.launch(eng.tgt.k.q80_m8, ((VOCAB as u32).div_ceil(4), 1, 1), (128, 1, 1), 0, &mut [
            (&eng.tgt.output_weight.ptr as *const u64) as *mut c_void,
            (&eng.tgt.d_xq8 as *const u64) as *mut c_void,
            (&eng.tgt.d_logits as *const u64) as *mut c_void,
            (&mut n_i as *mut i32) as *mut c_void,
            (&mut k_i as *mut i32) as *mut c_void,
            (&mut m_i as *mut i32) as *mut c_void,
        ])?;
        eng.tgt.ctx.record_event(ev_e)?;
        eng.tgt.ctx.sync()?;
        full_sum += eng.tgt.ctx.elapsed_ms(ev_s, ev_e)? as f64;
    }
    println!("  full   M=8 (V={VOCAB:6}): {:.4} ms", full_sum / iters as f64);

    for lang in ["zh", "en", "zh+en"] {
        let sub_ids = eng.build_lang_vocab_ids(lang);
        let v_sub = sub_ids.len();
        let bytes: Vec<u8> = sub_ids.iter().flat_map(|x| x.to_le_bytes()).collect();
        let d_ids = eng.tgt.ctx.alloc(bytes.len())?;
        eng.tgt.ctx.htod_sync(d_ids, &bytes)?;

        // Parity check logits + mapped argmax!
        let mut v_i = v_sub as i32;
        let mut k_i = H as i32;
        let mut m_i = 8i32;
        let mut np_i = 256i32;
        eng.tgt.ctx.launch(eng.tgt.k.q80_m8_subset_2t, ((v_sub as u32).div_ceil(4), 1, 1), (128, 1, 1), 0, &mut [
            (&eng.tgt.output_weight.ptr as *const u64) as *mut c_void,
            (&eng.tgt.d_xq8 as *const u64) as *mut c_void,
            (&d_ids as *const u64) as *mut c_void,
            (&d_y_sub as *const u64) as *mut c_void,
            (&mut v_i as *mut i32) as *mut c_void,
            (&mut k_i as *mut i32) as *mut c_void,
            (&mut m_i as *mut i32) as *mut c_void,
        ])?;
        eng.tgt.ctx.launch(eng.tgt.k.argmax_s1_mapped, (256, 8, 1), (256, 1, 1), 0, &mut [
            (&d_y_sub as *const u64) as *mut c_void,
            (&d_ids as *const u64) as *mut c_void,
            (&d_p_v as *const u64) as *mut c_void,
            (&d_p_i as *const u64) as *mut c_void,
            (&mut v_i as *mut i32) as *mut c_void,
            (&mut m_i as *mut i32) as *mut c_void,
        ])?;
        eng.tgt.ctx.launch(eng.tgt.k.argmax_s2, (8, 1, 1), (32, 1, 1), 0, &mut [
            (&d_p_v as *const u64) as *mut c_void,
            (&d_p_i as *const u64) as *mut c_void,
            (&d_out as *const u64) as *mut c_void,
            (&mut np_i as *mut i32) as *mut c_void,
            (&mut m_i as *mut i32) as *mut c_void,
        ])?;
        let gpu_argmax = eng.tgt.read_tokens(8)?;
        let mut sub_b = vec![0u8; 8 * v_sub * 4];
        eng.tgt.ctx.dtoh_sync(&mut sub_b, d_y_sub)?;
        let mut max_abs = 0.0f32;
        let mut argmax_ok = true;
        for m in 0..8usize {
            let mut ref_best_v = f32::NEG_INFINITY;
            let mut ref_best_id = 0i32;
            for (si, &tid) in sub_ids.iter().enumerate() {
                let off = (m * v_sub + si) * 4;
                let gv = f32::from_le_bytes(sub_b[off..off + 4].try_into().unwrap());
                let rv = full_logits[m * VOCAB + tid as usize];
                max_abs = max_abs.max((gv - rv).abs());
                if rv > ref_best_v {
                    ref_best_v = rv;
                    ref_best_id = tid;
                }
            }
            if gpu_argmax[m] != ref_best_id {
                argmax_ok = false;
            }
        }

        let mut sum_ms = 0.0f64;
        for _ in 0..iters {
            eng.tgt.ctx.zero_async(flush_dev, flush_bytes)?;
            eng.tgt.ctx.record_event(ev_s)?;
            eng.tgt.ctx.launch(eng.tgt.k.q80_m8_subset_2t, ((v_sub as u32).div_ceil(4), 1, 1), (128, 1, 1), 0, &mut [
                (&eng.tgt.output_weight.ptr as *const u64) as *mut c_void,
                (&eng.tgt.d_xq8 as *const u64) as *mut c_void,
                (&d_ids as *const u64) as *mut c_void,
                (&d_y_sub as *const u64) as *mut c_void,
                (&mut v_i as *mut i32) as *mut c_void,
                (&mut k_i as *mut i32) as *mut c_void,
                (&mut m_i as *mut i32) as *mut c_void,
            ])?;
            eng.tgt.ctx.record_event(ev_e)?;
            eng.tgt.ctx.sync()?;
            sum_ms += eng.tgt.ctx.elapsed_ms(ev_s, ev_e)? as f64;
        }
        let ms = sum_ms / iters as f64;
        println!(
            "  {lang:6} M=8 (V={v_sub:6}, {:4.1}%): {ms:.4} ms ({:.2}x) | max_abs={max_abs:.6} argmax_exact={argmax_ok}",
            100.0 * v_sub as f64 / VOCAB as f64,
            (full_sum / iters as f64) / ms
        );
        eng.tgt.ctx.free(d_ids);
        if max_abs > 1e-4 || !argmax_ok {
            return Err(format!("subvocab parity failed for {lang}: max_abs={max_abs} argmax_ok={argmax_ok}"));
        }
    }

    // 3. End-to-end GenerateOptions.lang_vocab parity & wall_ms comparison
    println!("\n=== END-TO-END lang_vocab GENERATION ===");
    let opts_zh_sub = GenerateOptions {
        lang_vocab: Some("zh".to_string()),
        ..opts.clone()
    };
    eng.set_loras(&[("lang_zh".to_string(), 1.0)])?;
    eng.clear_kv_cache()?;
    let r_lz_sub = eng.generate(zh_prompt, &opts_zh_sub)?;
    println!(
        "LANG_ZH lang_vocab=zh: wall={:.1}ms vs full={:.1}ms ({:.2}x) tps={:.1} vs {:.1} toks={} vs {} steps={} vs {} acc={}/{} vs {}/{} ver={:.1}ms vs {:.1}ms same_text={}",
        r_lz_sub.wall_ms,
        r_lz1.wall_ms,
        r_lz1.wall_ms / r_lz_sub.wall_ms.max(1e-6),
        r_lz_sub.tps,
        r_lz1.tps,
        r_lz_sub.tokens,
        r_lz1.tokens,
        r_lz_sub.steps,
        r_lz1.steps,
        r_lz_sub.accepted,
        r_lz_sub.drafted,
        r_lz1.accepted,
        r_lz1.drafted,
        r_lz_sub.verify_ms,
        r_lz1.verify_ms,
        r_lz_sub.text == r_lz1.text
    );
    println!("  full text: {:?}", r_lz1.text.trim());
    println!("  zh   text: {:?}", r_lz_sub.text.trim());
    if r_lz_sub.tokens == 0 || r_lz_sub.text.trim().is_empty() {
        return Err("LANG_ZH lang_vocab=zh produced empty output".into());
    }

    let opts_en_sub = GenerateOptions {
        lang_vocab: Some("en".to_string()),
        ..opts.clone()
    };
    eng.set_loras(&[("lang_en".to_string(), 1.0)])?;
    eng.clear_kv_cache()?;
    let r_le_sub = eng.generate(en_prompt, &opts_en_sub)?;
    println!(
        "LANG_EN lang_vocab=en: wall={:.1}ms vs full={:.1}ms ({:.2}x) tps={:.1} vs {:.1} toks={} vs {} steps={} vs {} acc={}/{} vs {}/{} ver={:.1}ms vs {:.1}ms same_text={}",
        r_le_sub.wall_ms,
        r_le1.wall_ms,
        r_le1.wall_ms / r_le_sub.wall_ms.max(1e-6),
        r_le_sub.tps,
        r_le1.tps,
        r_le_sub.tokens,
        r_le1.tokens,
        r_le_sub.steps,
        r_le1.steps,
        r_le_sub.accepted,
        r_le_sub.drafted,
        r_le1.accepted,
        r_le1.drafted,
        r_le_sub.verify_ms,
        r_le1.verify_ms,
        r_le_sub.text == r_le1.text
    );
    println!("  full text: {:?}", r_le1.text.trim());
    println!("  en   text: {:?}", r_le_sub.text.trim());
    if r_le_sub.tokens == 0 || r_le_sub.text.trim().is_empty() {
        return Err("LANG_EN lang_vocab=en produced empty output".into());
    }

    // 4. Token-level mixed-language early routing (route_early_id: 1=CJK, 2=ASCII alpha, 0=control)
    println!("\n=== TOKEN-LEVEL MIXED-LANGUAGE ROUTING ===");
    let mixed_prompt = "<｜start▁of▁sentence｜><|System|>\nyou are a helpful assistant.<｜end▁of▁sentence｜><｜start▁of▁sentence｜><|User|>请用一句话解释下面这段 Rust 代码的作用：fn add(a: i32, b: i32) -> i32 { a + b }<｜end▁of▁sentence｜><｜start▁of▁sentence｜><|Bot|></think>";
    let mixed_ids = eng.encode(mixed_prompt)?;
    let (mut c0, mut c1, mut c2) = (0usize, 0usize, 0usize);
    for &id in &mixed_ids {
        match eng.token_lang_route(id) {
            1 => c1 += 1,
            2 => c2 += 1,
            _ => c0 += 1,
        }
    }
    println!("MIXED_ROUTES: total={} control_or_other(0)={c0} cjk(1)={c1} ascii_alpha(2)={c2}", mixed_ids.len());
    if c0 == 0 || c1 == 0 || c2 == 0 {
        return Err(format!("expected all 3 route classes present in mixed prompt, got c0={c0} c1={c1} c2={c2}"));
    }

    eng.set_lora_route("lang_zh", 1)?;
    eng.set_lora_route("lang_en", 2)?;
    eng.set_loras(&[("lang_zh".to_string(), 1.0), ("lang_en".to_string(), 1.0)])?;
    eng.clear_kv_cache()?;
    let r_mix = eng.generate(mixed_prompt, &opts)?;
    println!(
        "MIXED_ROUTED (zh=1@1.0, en=2@1.0): toks={} wall={:.1}ms tps={:.1} text={:?}",
        r_mix.tokens,
        r_mix.wall_ms,
        r_mix.tps,
        r_mix.text.trim()
    );
    if r_mix.tokens == 0 || r_mix.text.contains('\u{fffd}') {
        return Err(format!("mixed routed generation invalid: toks={} text={:?}", r_mix.tokens, r_mix.text));
    }

    // Also compare reset route=0 back to single lang_zh to verify no stale route/graph leak
    eng.set_lora_route("lang_zh", 0)?;
    eng.set_lora_route("lang_en", 0)?;
    eng.set_loras(&[("lang_zh".to_string(), 1.0)])?;
    eng.clear_kv_cache()?;
    let r_lz_reset = eng.generate(zh_prompt, &opts)?;
    let reset_exact = r_lz_reset.text == r_lz1.text;
    println!("ROUTE_RESET_CHECK: exact_lang_zh={reset_exact}");
    if !reset_exact {
        return Err("resetting route_early_id=0 changed lang_zh output".into());
    }

    eng.tgt.ctx.free(d_y_sub);
    eng.tgt.ctx.free(flush_dev);
    eng.tgt.ctx.destroy_event(ev_s);
    eng.tgt.ctx.destroy_event(ev_e);
    println!("VERIFY_LANG_MODULES_OK");
    Ok(())
}
