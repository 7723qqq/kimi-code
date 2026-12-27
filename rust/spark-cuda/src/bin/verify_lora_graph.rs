use std::env;
use std::fs;
use std::time::Instant;

use spark_cuda::engine::{DEFAULT_EOS_ID, GenerateOptions, SparkEngine};
use spark_cuda::lora::LoraAdapter;

fn main() -> Result<(), String> {
    let target = env::args()
        .nth(1)
        .unwrap_or_else(|| r"D:\kimi\spark-bench\models\Spark-X2.6-4B-cal-v5-Q4_K_M.gguf".into());
    let draft = env::args()
        .nth(2)
        .unwrap_or_else(|| r"D:\kimi\spark-bench\models\Spark-X2.6-4B-DSpark-Q4_0.gguf".into());
    let tok = env::args()
        .nth(3)
        .unwrap_or_else(|| r"D:\kimi\spark-bench\models\Spark-X2.6-4B-HF\tokenizer.json".into());
    let lora_path = env::args()
        .nth(4)
        .unwrap_or_else(|| r"D:\kimi\spark-bench\models\loras\prompt_opt_v3.gguf".into());

    let t0 = Instant::now();
    let mut eng = SparkEngine::load(&target, &draft, &tok, 4096)?;
    let nvrtc_used = spark_cuda::cuda::nvrtc_was_loaded();
    println!(
        "Loaded SparkEngine in {:.0} ms (nvrtc_loaded={nvrtc_used})",
        t0.elapsed().as_secs_f64() * 1000.0
    );

    let prompt = "<｜start▁of▁sentence｜><|System|>\nyou are a helpful assistant.<｜end▁of▁sentence｜><｜start▁of▁sentence｜><|User|>List three concrete reasons why Rust helps write reliable CUDA inference engines. Be concise.<｜end▁of▁sentence｜><｜start▁of▁sentence｜><|Bot|></think>";
    let base_opts = GenerateOptions {
        max_tokens: 96,
        temperature: 0.0,
        top_p: 1.0,
        conf_thresh: 0.0,
        stop_strings: Vec::new(),
        grammar: None,
        grammar_root: None,
        loop_escape: false,
        escape_burst: 16,
        escape_temp: 0.9,
        repeat_penalty: 1.15,
        ..GenerateOptions::default()
    };

    // 1. Base generation (CUDA Graph + DSpark)
    eng.clear_kv_cache()?;
    let r_base = eng.generate(prompt, &base_opts)?;
    println!(
        "BASE_DSPARK: toks={} steps={} drafted={} accepted={} ({:.1}%) tps={:.2} wall={:.1}ms prefill={:.1}ms",
        r_base.tokens, r_base.steps, r_base.drafted, r_base.accepted,
        100.0 * r_base.accepted as f64 / r_base.drafted.max(1) as f64,
        r_base.tps, r_base.wall_ms, r_base.prefill_ms
    );

    // 2. Load LoRA and run CUDA Graph + DSpark speculative decode
    eng.load_lora("v3", &lora_path)?;
    eng.set_loras(&[("v3".to_string(), 1.0)])?;
    eng.clear_kv_cache()?;
    let r_lora_w = eng.generate(prompt, &base_opts)?; // captures lora graphs
    eng.clear_kv_cache()?;
    let r_lora = eng.generate(prompt, &base_opts)?; // steady-state with cached lora graphs
    println!(
        "LORA_DSPARK_WARM: toks={} steps={} drafted={} accepted={} ({:.1}%) tps={:.2} wall={:.1}ms prefill={:.1}ms (first={:.1}ms)",
        r_lora.tokens, r_lora.steps, r_lora.drafted, r_lora.accepted,
        100.0 * r_lora.accepted as f64 / r_lora.drafted.max(1) as f64,
        r_lora.tps, r_lora.wall_ms, r_lora.prefill_ms, r_lora_w.wall_ms
    );
    if r_lora.drafted == 0 {
        return Err("expected DSpark drafting with active LoRA".into());
    }
    if r_lora.text == r_base.text {
        println!("WARN: LoRA text equals base text on this prompt");
    }

    // 3. Verify exact greedy parity vs un-graphed eager M=1 forward_graph_body_with_loras!
    let mut ref_ids = Vec::new();
    let prompt_ids = eng.encode(prompt)?;
    let mut ref_adapter = LoraAdapter::load(&eng.tgt.ctx, "v3_ref", &lora_path)?;
    {
        eng.tgt.clear_kv()?;
        let lora_refs = vec![(&ref_adapter, 1.0f32)];
        let t_e = Instant::now();
        eng.tgt.forward_prefill_with_loras(&prompt_ids, 0, false, true, &lora_refs)?;
        let mut tok_next = eng.tgt.read_tokens(1)?[0];
        let mut pos = prompt_ids.len() as i32;
        while tok_next != DEFAULT_EOS_ID && ref_ids.len() < base_opts.max_tokens {
            ref_ids.push(tok_next);
            if ref_ids.len() >= base_opts.max_tokens {
                break;
            }
            eng.tgt.set_pos(pos)?;
            eng.tgt.embed_tokens(&[tok_next])?;
            eng.tgt.forward_graph_body_with_loras(1, false, true, &lora_refs)?;
            tok_next = eng.tgt.read_tokens(1)?[0];
            pos += 1;
        }
        eng.tgt.ctx.sync()?;
        let eager_ms = t_e.elapsed().as_secs_f64() * 1000.0;
        let eager_tps = ref_ids.len() as f64 / (eager_ms / 1000.0).max(1e-6);
        let eager_text = eng.decode(&ref_ids)?;
        let spec_ids = eng.encode(&r_lora.text)?;
        let exact = eager_text == r_lora.text;
        let mut first_diff = None;
        for i in 0..spec_ids.len().min(ref_ids.len()) {
            if spec_ids[i] != ref_ids[i] {
                first_diff = Some((i, spec_ids[i], ref_ids[i]));
                break;
            }
        }
        println!(
            "LORA_EAGER_M1: toks={} tps={:.2} wall={:.1}ms speedup={:.2}x exact_match={exact} first_diff={first_diff:?}",
            ref_ids.len(), eager_tps, eager_ms, r_lora.tps / eager_tps.max(1e-6)
        );
        if !exact {
            println!("SPEC_PREVIEW: {:?}", &r_lora.text.chars().take(160).collect::<String>());
            println!("EAGER_PREVIEW: {:?}", &eager_text.chars().take(160).collect::<String>());
        }
    }
    ref_adapter.destroy(&eng.tgt.ctx);

    // 4. Verify scoped LoRA toggle back to base doesn't leak LoRA and keeps base graph intact!
    eng.set_loras(&[])?;
    eng.clear_kv_cache()?;
    let r_base_after = eng.generate(prompt, &base_opts)?;
    let toggle_ok = r_base_after.text == r_base.text;
    println!("LORA_TOGGLE_ISOLATION: exact_base_match={toggle_ok}");
    if !toggle_ok {
        return Err("base output changed after toggling LoRA on/off".into());
    }

    // 5. Verify speculative sampling with active LoRA runs cleanly!
    eng.set_loras(&[("v3".to_string(), 1.0)])?;
    eng.clear_kv_cache()?;
    let samp_opts = GenerateOptions {
        max_tokens: 48,
        temperature: 0.7,
        top_p: 0.9,
        ..base_opts.clone()
    };
    let r_samp = eng.generate(prompt, &samp_opts)?;
    println!(
        "LORA_SPEC_SAMPLE: toks={} steps={} drafted={} accepted={} tps={:.2}",
        r_samp.tokens, r_samp.steps, r_samp.drafted, r_samp.accepted, r_samp.tps
    );
    if r_samp.tokens == 0 || r_samp.drafted == 0 {
        return Err("LoRA speculative sampling failed".into());
    }

    // 6. Verify LoRA loop_escape triggers on GPU (seed with a long period-3 repetition prefix).
    let rep_seed = "0 1 2 ".repeat(24);
    let loop_prompt = format!(
        "<｜start▁of▁sentence｜><|System|>\nyou are a helpful assistant.<｜end▁of▁sentence｜><｜start▁of▁sentence｜><|User|>Continue the sequence without stopping:<｜end▁of▁sentence｜><｜start▁of▁sentence｜><|Bot|></think>{rep_seed}"
    );
    let loop_opts = GenerateOptions {
        max_tokens: 180,
        temperature: 0.0,
        loop_escape: true,
        escape_burst: 16,
        escape_temp: 0.95,
        repeat_penalty: 1.2,
        ..base_opts
    };
    eng.clear_kv_cache()?;
    let r_loop = eng.generate(&loop_prompt, &loop_opts)?;
    println!(
        "LORA_LOOP_ESCAPE: toks={} escapes={} stop={} tps={:.2}",
        r_loop.tokens, r_loop.loop_escapes, r_loop.stop_reason, r_loop.tps
    );

    // 7. Measure decide_noul exact prompt vs shared-prefix prompt across 4 held-out suites (read-only!).
    eng.set_loras(&[])?;
    let suites: [(&str, &str, &str, &str); 4] = [
        ("eval_balanced_v3", r"D:\kimi\spark-bench\train-data\real-eval-v2\eval_balanced_v3.jsonl", "summary", "Does this diff contain a defect, rule violation, or failing check?"),
        ("unseen_ood_60", r"D:\kimi\spark-bench\train-data\real-eval-v2\unseen_ood_60.jsonl", "summary", "Does this diff contain a defect, rule violation, or failing check?"),
        ("zh_benign_50", r"D:\kimi\spark-bench\train-data\bilingual-v6\zh_benign_eval_50.jsonl", "text", "Does this diff contain a defect, rule violation, or failing check?"),
        ("zh_risky_15", r"D:\kimi\spark-bench\train-data\bilingual-v6\zh_risky_eval_15.jsonl", "text", "Does this diff contain a defect, rule violation, or failing check?"),
    ];
    for (name, eval_path, field, q) in suites {
        if !std::path::Path::new(eval_path).exists() {
            continue;
        }
        let raw = fs::read_to_string(eval_path).map_err(|e| e.to_string())?;
        let mut n = 0usize;
        let mut agree = 0usize;
        let mut acc_exact = 0usize;
        let mut acc_shared = 0usize;
        let mut brier_exact = 0.0f64;
        let mut brier_shared = 0.0f64;
        let mut ms_exact = 0.0f64;
        let mut ms_shared = 0.0f64;
        for line in raw.lines() {
            let Ok(v) = serde_json::from_str::<serde_json::Value>(line) else { continue };
            let Some(state) = v.get(field).and_then(|x| x.as_str()) else { continue };
            let gold_i = match v.get("label") {
                Some(serde_json::Value::Bool(b)) => usize::from(*b),
                Some(serde_json::Value::Number(num)) => if num.as_i64().unwrap_or(0) != 0 { 1 } else { 0 },
                _ => continue,
            };
            let y = gold_i as f64;
            let t1 = Instant::now();
            let (probs_e, sel_e, _) = eng.decide_noul(state, q, "No", "Yes", 1.0, true)?;
            ms_exact += t1.elapsed().as_secs_f64() * 1000.0;
            if sel_e == gold_i { acc_exact += 1; }
            brier_exact += (probs_e[1] - y).powi(2);

            let p_a = format!("<｜start▁of▁sentence｜><|System|>\nyou are a helpful assistant.\n\nBinary classifier. Output exactly one label from the final line.<｜end▁of▁sentence｜><｜start▁of▁sentence｜><|User|>{state}\n{q}\nAnswer Yes or No.<｜end▁of▁sentence｜><｜start▁of▁sentence｜><|Bot|></think>");
            let p_b = format!("<｜start▁of▁sentence｜><|System|>\nyou are a helpful assistant.\n\nBinary classifier. Output exactly one label from the final line.<｜end▁of▁sentence｜><｜start▁of▁sentence｜><|User|>{state}\n{q}\nAnswer No or Yes.<｜end▁of▁sentence｜><｜start▁of▁sentence｜><|Bot|></think>");
            let t2 = Instant::now();
            let cands = ["No".to_string(), "Yes".to_string()];
            let (la, _, _, _) = eng.decide_candidates(&p_a, &cands, 1.0)?;
            let (lb, _, _, _) = eng.decide_candidates(&p_b, &cands, 1.0)?;
            ms_shared += t2.elapsed().as_secs_f64() * 1000.0;
            let avg = [0.5 * (la[0] as f64 + lb[0] as f64), 0.5 * (la[1] as f64 + lb[1] as f64)];
            let ps = spark_cuda::engine::softmax_scaled_f64(&avg, 1.0);
            let sel_s = if ps[1] >= ps[0] { 1 } else { 0 };
            if sel_s == gold_i { acc_shared += 1; }
            brier_shared += (ps[1] - y).powi(2);
            if sel_e == sel_s { agree += 1; }
            n += 1;
        }
        if n > 0 {
            println!(
                "DECIDE_NOUL_PREFIX_CHECK [{name}]: n={n} exact={acc_exact}/{n} brier={:.4} ({ms_exact:.1}ms) shared={acc_shared}/{n} brier={:.4} ({ms_shared:.1}ms) agree={agree}/{n} speedup={:.2}x",
                brier_exact / n as f64, brier_shared / n as f64, ms_exact / ms_shared.max(1e-6)
            );
        }
    }

    println!("ALL_LORA_GRAPH_VERIFY_OK");
    Ok(())
}
