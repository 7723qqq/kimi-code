use std::io::Write;
use std::path::PathBuf;
use std::time::Instant;

use spark_cuda::qwen4::Qwen4Engine;
use tokenizers::Tokenizer;

fn arg_value(args: &[String], name: &str) -> Option<String> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned()
}

fn main() {
    if let Err(e) = run() {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let args: Vec<String> = std::env::args().collect();
    let model_dir = arg_value(&args, "--model")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"D:\kimi\spark-bench\models\Qwen4-35B-A3B-FP4-Local"));
    let prompt = if let Some(pf) = arg_value(&args, "--prompt-file") {
        std::fs::read_to_string(&pf).map_err(|e| format!("read prompt file: {e}"))?
    } else {
        arg_value(&args, "--prompt").unwrap_or_else(|| "你好".to_string())
    };
    let max_new: usize = arg_value(&args, "--max-new").and_then(|s| s.parse().ok()).unwrap_or(32);
    let max_ctx: usize = arg_value(&args, "--max-ctx").and_then(|s| s.parse().ok()).unwrap_or(2048);
    let temperature: f32 = arg_value(&args, "--temp").and_then(|s| s.parse().ok()).unwrap_or(0.0);
    let top_k: usize = arg_value(&args, "--top-k").and_then(|s| s.parse().ok()).unwrap_or(20);
    let top_p: f32 = arg_value(&args, "--top-p").and_then(|s| s.parse().ok()).unwrap_or(0.95);
    let raw_ids: Option<String> = arg_value(&args, "--ids");
    let add_special = !args.iter().any(|a| a == "--no-special");

    let tok_path = model_dir.join("tokenizer-compat").join("tokenizer.json");
    let tokenizer = Tokenizer::from_file(&tok_path).map_err(|e| format!("load tokenizer: {e}"))?;

    let ids: Vec<i32> = if let Some(s) = raw_ids {
        s.split(',')
            .filter_map(|x| x.trim().parse::<i32>().ok())
            .collect()
    } else if args.iter().any(|a| a == "--add-bos") {
        let mut v = vec![248044];
        let enc = tokenizer.encode(prompt.as_str(), false).map_err(|e| format!("encode: {e}"))?;
        v.extend(enc.get_ids().iter().map(|&x| x as i32));
        v
    } else {
        let enc = tokenizer
            .encode(prompt.as_str(), add_special)
            .map_err(|e| format!("encode: {e}"))?;
        enc.get_ids().iter().map(|&x| x as i32).collect()
    };
    eprintln!("prompt tokens ({}): {:?}", ids.len(), ids);

    let spec_k: usize = arg_value(&args, "--spec-k").and_then(|s| s.parse().ok()).unwrap_or(0);
    let t0 = Instant::now();
    let engine = Qwen4Engine::load_spec(&model_dir, max_ctx, spec_k > 0 && temperature <= 0.0)?;
    eprintln!("loaded engine in {:.2}s", t0.elapsed().as_secs_f32());
    engine.reset()?;

    let t1 = Instant::now();
    for (i, &id) in ids.iter().enumerate() {
        engine.forward_step_opts(id, i + 1 == ids.len())?;
    }
    eprintln!(
        "prefill {} tokens in {:.2}s ({:.2} tok/s)",
        ids.len(),
        t1.elapsed().as_secs_f32(),
        ids.len() as f32 / t1.elapsed().as_secs_f32()
    );

    let use_spec = spec_k > 0 && temperature <= 0.0 && engine.has_mtp();
    let t_gen = Instant::now();
    let mut stdout = std::io::stdout();
    let mut generated = Vec::new();
    if use_spec {
        engine.mtp_prepare_prompt(&ids)?;
        let mut cur = engine.sample_next(0.0, 0, 1.0)?;
        let mut step = 0usize;
        let mut stats_rounds = 0usize;
        let mut stats_acc = 0usize;
        while step < max_new {
            if engine.is_eos(cur) {
                eprintln!("[eos {} at step {}]", cur, step);
                break;
            }
            generated.push(cur as u32);
            let piece = tokenizer.decode(&[cur as u32], false).map_err(|e| format!("decode: {e}"))?;
            print!("{piece}");
            let _ = stdout.flush();
            step += 1;
            if step >= max_new {
                break;
            }
            let ts = Instant::now();
            let (emitted, next_tok) = engine.speculative_step(cur, spec_k)?;
            stats_rounds += 1;
            let n_emit = emitted.len();
            stats_acc += n_emit;
            let mut stopped = false;
            for tok in emitted {
                if step >= max_new || engine.is_eos(tok) {
                    stopped = true;
                    break;
                }
                generated.push(tok as u32);
                let piece = tokenizer.decode(&[tok as u32], false).map_err(|e| format!("decode: {e}"))?;
                print!("{piece}");
                let _ = stdout.flush();
                step += 1;
            }
            if stopped || step >= max_new {
                break;
            }
            eprintln!("
[step {} spec {}x {:.1}ms]", step, n_emit + 1, ts.elapsed().as_secs_f32() * 1000.0);
            cur = next_tok;
        }
        eprintln!("spec rounds={} avg_acc={:.2} gen_tokens={} gen_time={:.3}s tok/s={:.1}", stats_rounds, if stats_rounds > 0 { stats_acc as f32 / stats_rounds as f32 } else { 0.0 }, generated.len(), t_gen.elapsed().as_secs_f32(), generated.len() as f32 / t_gen.elapsed().as_secs_f32());
    } else {
    for step in 0..max_new {
        let next = engine.sample_next(temperature, top_k, top_p)?;
        if engine.is_eos(next) {
            eprintln!("[eos {} at step {}]", next, step);
            break;
        }
        generated.push(next as u32);
        let piece = tokenizer.decode(&[next as u32], false).map_err(|e| format!("decode: {e}"))?;
        print!("{piece}");
        let _ = stdout.flush();
        if step + 1 < max_new {
            let ts = Instant::now();
            engine.forward_step_opts(next, true)?;
            eprintln!("
[step {} tok {} {:.1}ms]", step, next, ts.elapsed().as_secs_f32() * 1000.0);
        }
    }
    }
    eprintln!("gen_tokens={} gen_time={:.3}s tok/s={:.1}", generated.len(), t_gen.elapsed().as_secs_f32(), generated.len() as f32 / t_gen.elapsed().as_secs_f32());
    println!();
    eprintln!("generated tokens: {:?}", generated);
    Ok(())
}
