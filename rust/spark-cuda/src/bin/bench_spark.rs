use std::time::Instant;
use spark_cuda::model::SparkTargetEngine;

fn main() -> Result<(), String> {
    let model_path = r"D:\kimi\spark-bench\models\Spark-X2.6-4B-Q4_K_M.gguf";
    let t0 = Instant::now();
    let mut eng = SparkTargetEngine::load(model_path, 4096)?;
    let (free, total) = eng.ctx.mem_info()?;
    println!(
        "Loaded Spark-X2.6-4B in {:.0} ms | weights={:.2} GiB | kv={:.1} MiB | VRAM free={:.1}/{:.1} MiB",
        t0.elapsed().as_secs_f64() * 1000.0,
        eng.total_weight_bytes as f64 / (1024.0 * 1024.0 * 1024.0),
        eng.total_kv_bytes as f64 / (1024.0 * 1024.0),
        free as f64 / 1048576.0,
        total as f64 / 1048576.0,
    );

    // 1. Capture single-graph M=1 self-loop (ALL 36 layers + lm_head + argmax + pos++ + embd!)
    eng.clear_kv()?;
    eng.embed_tokens(&[0])?;
    eng.capture_m1_self_loop_graph()?;
    let g1 = eng.graph_m1.unwrap();

    // Warmup + generate 32 greedy tokens from BOS [0] to check parity vs llama.cpp!
    eng.clear_kv()?;
    eng.embed_tokens(&[0])?;
    let mut toks = Vec::with_capacity(32);
    for _ in 0..32 {
        eng.ctx.launch_graph(g1)?;
        let t = eng.read_tokens(1)?[0];
        toks.push(t);
    }
    println!("First 32 greedy token IDs from BOS [0]: {:?}", toks);

    // 2. Benchmark M=1 CUDA Graph (tg128 equivalent, zero host sync per token!)
    let ev_s = eng.ctx.create_event()?;
    let ev_e = eng.ctx.create_event()?;
    eng.clear_kv()?;
    eng.embed_tokens(&[0])?;
    eng.ctx.sync()?;
    let n_tg = 128usize;
    eng.ctx.record_event(ev_s)?;
    for _ in 0..n_tg {
        eng.ctx.launch_graph(g1)?;
    }
    eng.ctx.record_event(ev_e)?;
    eng.ctx.sync()?;
    let ms_tg = eng.ctx.elapsed_ms(ev_s, ev_e)? as f64;
    println!(
        "PURE M=1 CUDA-Graph tg128: {:.2} ms total | {:.3} ms/tok | {:.2} t/s  (vs llama-bench tg64 = 168.66 t/s!)",
        ms_tg,
        ms_tg / n_tg as f64,
        n_tg as f64 / (ms_tg / 1000.0)
    );

    // 3. Benchmark M=8 CUDA Graph (verify step equivalent, WITH ALL 8 logits + 5-layer DSpark capture!)
    eng.clear_kv()?;
    eng.embed_tokens(&[0, 1, 2, 3, 4, 5, 6, 7])?;
    eng.capture_m8_verify_graph()?;
    let g8 = eng.graph_m8.unwrap();
    // warmup
    for _ in 0..5 {
        eng.set_pos(0)?;
        eng.ctx.launch_graph(g8)?;
    }
    eng.ctx.sync()?;
    let n_v = 50usize;
    eng.ctx.record_event(ev_s)?;
    for _ in 0..n_v {
        eng.ctx.launch_graph(g8)?;
    }
    eng.ctx.record_event(ev_e)?;
    eng.ctx.sync()?;
    let ms_m8 = eng.ctx.elapsed_ms(ev_s, ev_e)? as f64 / n_v as f64;
    println!(
        "PURE M=8 CUDA-Graph verify (8 logits + 5-layer capture): {:.3} ms/step | {:.1} tok/s eq  (vs llama-bench pp8 = 7.72 ms / 1036.4 t/s, llama verify = 9.04 ms!)",
        ms_m8,
        8.0 / (ms_m8 / 1000.0)
    );

    eng.ctx.destroy_event(ev_s);
    eng.ctx.destroy_event(ev_e);
    Ok(())
}
