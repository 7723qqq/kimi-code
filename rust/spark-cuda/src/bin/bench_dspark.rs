use std::time::Instant;
use spark_cuda::dspark::{BLOCK_SIZE, DSparkDraftEngine};
use spark_cuda::model::SparkTargetEngine;

fn main() -> Result<(), String> {
    let tgt_path = r"D:\kimi\spark-bench\models\Spark-X2.6-4B-Q4_K_M.gguf";
    let dft_path = r"D:\kimi\spark-bench\models\Spark-X2.6-4B-DSpark-Q4_0.gguf";

    let t0 = Instant::now();
    let mut tgt = SparkTargetEngine::load(tgt_path, 4096)?;
    let mut dft = DSparkDraftEngine::load(&tgt, dft_path)?;
    let (free, total) = tgt.ctx.mem_info()?;
    println!(
        "Loaded Spark2.5 + DSpark (ZERO llama.cpp!) in {:.0} ms | draft={:.1} MB | VRAM free={:.1}/{:.1} MiB",
        t0.elapsed().as_secs_f64() * 1000.0,
        dft.total_weight_bytes as f64 / 1e6,
        free as f64 / 1048576.0,
        total as f64 / 1048576.0,
    );

    tgt.clear_kv()?;
    dft.clear_kv(&tgt)?;
    tgt.embed_tokens(&[0])?;
    tgt.capture_m1_self_loop_graph()?;
    tgt.embed_tokens(&[0, 1])?;
    tgt.capture_m2_verify_graph()?;
    tgt.embed_tokens(&[0, 1, 2, 3])?;
    tgt.capture_m4_verify_graph()?;
    tgt.embed_tokens(&[0, 1, 2, 3, 4, 5, 6, 7])?;
    tgt.capture_m8_verify_graph()?;
    dft.set_draft_inputs(&tgt, 0, 0)?;
    dft.capture_draft_graph(&tgt)?;

    let g1 = tgt.graph_m1.unwrap();
    let g2 = tgt.graph_m2.unwrap();
    let g4 = tgt.graph_m4.unwrap();
    let g8 = tgt.graph_m8.unwrap();
    let gd = dft.graph_draft.unwrap();

    // Standalone DSpark CUDA-Graph draft timing!
    let ev_s = tgt.ctx.create_event()?;
    let ev_e = tgt.ctx.create_event()?;
    for _ in 0..5 {
        dft.set_draft_inputs(&tgt, 1, 63842)?;
        tgt.ctx.launch_graph(gd)?;
    }
    tgt.ctx.sync()?;
    tgt.ctx.record_event(ev_s)?;
    for _ in 0..50 {
        tgt.ctx.launch_graph(gd)?;
    }
    tgt.ctx.record_event(ev_e)?;
    tgt.ctx.sync()?;
    let draft_ms = tgt.ctx.elapsed_ms(ev_s, ev_e)? as f64 / 50.0;
    println!(
        "PURE DSpark CUDA-Graph draft (5 layers + lm_head x7 + Markov x7 + conf_proj x7): {:.3} ms/step  (vs llama.cpp draft = 2.88 ms/step!)",
        draft_ms
    );

    // End-to-end REAL speculative decoding (optional --ids & --max-new)
    let args: Vec<String> = std::env::args().collect();
    let mut prompt_ids: Vec<i32> = vec![0];
    let mut max_new = 512usize;
    let mut conf_thresh = 0.0f32;
    let mut i = 1;
    while i < args.len() {
        if args[i] == "--ids" && i + 1 < args.len() {
            prompt_ids = args[i + 1].split(',').filter(|s| !s.is_empty()).map(|s| s.parse::<i32>().unwrap()).collect();
            i += 2;
        } else if args[i] == "--max-new" && i + 1 < args.len() {
            max_new = args[i + 1].parse().unwrap();
            i += 2;
        } else if args[i] == "--conf-thresh" && i + 1 < args.len() {
            conf_thresh = args[i + 1].parse().unwrap();
            i += 2;
        } else {
            i += 1;
        }
    }

    tgt.clear_kv()?;
    dft.clear_kv(&tgt)?;
    // Prefill prompt tokens cleanly (1 chunk up to 8 at a time using capture_dspark!)
    let mut pos = 0i32;
    let mut last_tok = 0i32;
    for chunk in prompt_ids.chunks(BLOCK_SIZE + 1) {
        let m = chunk.len();
        tgt.set_pos(pos)?;
        tgt.embed_tokens(chunk)?;
        tgt.forward_graph_body(m, true, true)?;
        let toks = tgt.read_tokens(m)?;
        last_tok = toks[m - 1];
        dft.inject_ctx(&tgt, pos, m)?;
        tgt.ctx.sync()?;
        pos += m as i32;
    }
    let first_tok = last_tok;

    let mut out = vec![first_tok];
    let mut anchor = first_tok;
    let mut steps = 0usize;
    let mut total_drafted = 0usize;
    let mut total_acc = 0usize;
    let mut t_draft = 0.0f64;
    let mut t_verify = 0.0f64;
    let mut t_inject = 0.0f64;
    let n_m2 = 0usize;
    let mut n_m4 = 0usize;
    let mut conf_acc_sum = 0.0f64;
    let mut conf_acc_cnt = 0usize;
    let mut conf_rej_sum = 0.0f64;
    let mut conf_rej_cnt = 0usize;
    let mut slot_acc = [0usize; BLOCK_SIZE];
    let mut slot_tot = [0usize; BLOCK_SIZE];

    let t_wall = Instant::now();
    while out.len() < max_new {
        steps += 1;
        let td = Instant::now();
        dft.set_draft_inputs(&tgt, pos, anchor)?;
        tgt.ctx.launch_graph(gd)?;
        let (draft_toks, confs) = dft.read_draft_toks_and_confs(&tgt)?;
        t_draft += td.elapsed().as_secs_f64() * 1000.0;

        // 2-tier confidence-scheduled verification (arXiv:2607.05147): M=4 (k=3) / M=8 (k=7)!
        let p012 = confs[0] * confs[1] * confs[2];
        let k_ver = if conf_thresh > 0.0 && p012 < conf_thresh {
            n_m4 += 1;
            3usize
        } else {
            BLOCK_SIZE
        };
        total_drafted += k_ver;

        let tv = Instant::now();
        tgt.set_pos(pos)?;
        if k_ver == 1 {
            let ver_in = [anchor, draft_toks[0]];
            tgt.embed_tokens(&ver_in)?;
            tgt.ctx.launch_graph(g2)?;
        } else if k_ver == 3 {
            let ver_in = [anchor, draft_toks[0], draft_toks[1], draft_toks[2]];
            tgt.embed_tokens(&ver_in)?;
            tgt.ctx.launch_graph(g4)?;
        } else {
            let mut ver_in = [0i32; BLOCK_SIZE + 1];
            ver_in[0] = anchor;
            ver_in[1..].copy_from_slice(&draft_toks);
            tgt.embed_tokens(&ver_in)?;
            tgt.ctx.launch_graph(g8)?;
        }
        let tgt_toks = tgt.read_tokens(k_ver + 1)?;
        t_verify += tv.elapsed().as_secs_f64() * 1000.0;

        let mut n_acc = 1usize;
        let mut next_anchor = tgt_toks[0];
        let mut done = false;
        for i in 0..=k_ver {
            let tt = tgt_toks[i];
            if tt == 1 { done = true; break; }
            out.push(tt);
            if out.len() >= max_new { done = true; break; }
            if i < k_ver {
                slot_tot[i] += 1;
                if tt == draft_toks[i] {
                    total_acc += 1;
                    slot_acc[i] += 1;
                    conf_acc_sum += confs[i] as f64;
                    conf_acc_cnt += 1;
                    n_acc = i + 2;
                    continue;
                } else {
                    conf_rej_sum += confs[i] as f64;
                    conf_rej_cnt += 1;
                }
            }
            n_acc = i + 1;
            next_anchor = tt;
            break;
        }
        if done { break; }

        let ti = Instant::now();
        dft.inject_ctx(&tgt, pos, n_acc)?;
        tgt.ctx.sync()?;
        t_inject += ti.elapsed().as_secs_f64() * 1000.0;

        pos += n_acc as i32;
        anchor = next_anchor;
    }
    let wall_ms = t_wall.elapsed().as_secs_f64() * 1000.0;
    let tps = out.len() as f64 / (wall_ms / 1000.0);
    println!(
        "\n=== END-TO-END RUST+CUDA DSpark (conf_thresh={conf_thresh:.2}, m2={n_m2}, m4={n_m4}, m8={}) ===\n\
         tokens={} | wall={:.2} ms | REAL SPEED={:.2} t/s\n\
         steps={} | drafted={} | acc={} ({:.1}%) | mean_len={:.2}\n\
         draft={:.1}ms ({:.2}ms/step) | verify={:.1}ms ({:.2}ms/step) | inject={:.1}ms ({:.2}ms/step)\n\
         conf_proj: acc_mean={:.3} (n={}) | rej_mean={:.3} (n={})",
        steps.saturating_sub(n_m2 + n_m4),
        out.len(), wall_ms, tps,
        steps, total_drafted, total_acc, 100.0 * total_acc as f64 / total_drafted.max(1) as f64,
        out.len() as f64 / steps.max(1) as f64,
        t_draft, t_draft / steps.max(1) as f64,
        t_verify, t_verify / steps.max(1) as f64,
        t_inject, t_inject / steps.max(1) as f64,
        conf_acc_sum / conf_acc_cnt.max(1) as f64, conf_acc_cnt,
        conf_rej_sum / conf_rej_cnt.max(1) as f64, conf_rej_cnt,
    );
    print!("slot survival:");
    for i in 0..BLOCK_SIZE {
        print!(" s{}={:.0}%({})", i, 100.0 * slot_acc[i] as f64 / slot_tot[i].max(1) as f64, slot_tot[i]);
    }
    println!();
    println!("First 32 token IDs: {:?}", &out[..32.min(out.len())]);

    // Compare against pure M=1 baseline on same run
    let _ = g1;
    tgt.ctx.destroy_event(ev_s);
    tgt.ctx.destroy_event(ev_e);
    dft.destroy(&tgt);
    Ok(())
}
