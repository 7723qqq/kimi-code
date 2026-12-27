use std::io::{self, BufRead, Write};
use std::time::Instant;

use spark_cuda::dspark::{BLOCK_SIZE, DSparkDraftEngine};
use spark_cuda::model::{NvMode, SparkTargetEngine};
use tokenizers::Tokenizer;

const SYS_HDR: &str = "<｜start▁of▁sentence｜><|System|>\nyou are a helpful assistant.<｜end▁of▁sentence｜>";

struct TurnStat {
    tokens: usize,
    wall_ms: f64,
    tps: f64,
    steps: usize,
    acc: usize,
    drafted: usize,
    mean_len: f64,
    prefill_ms: f64,
    prompt_toks: usize,
}

fn spec_continue(
    tgt: &SparkTargetEngine,
    dft: &DSparkDraftEngine,
    pos: &mut i32,
    new_prompt_ids: &[i32],
    max_new: usize,
) -> Result<(Vec<i32>, TurnStat), String> {
    let g8 = tgt.graph_m8.unwrap();
    let gd = dft.graph_draft.unwrap();
    let t_pf = Instant::now();
    let mut last_tok = 0i32;
    for chunk in new_prompt_ids.chunks(BLOCK_SIZE + 1) {
        let m = chunk.len();
        tgt.set_pos(*pos)?;
        tgt.embed_tokens(chunk)?;
        tgt.forward_graph_body(m, true, true)?;
        let toks = tgt.read_tokens(m)?;
        last_tok = toks[m - 1];
        dft.inject_ctx(tgt, *pos, m)?;
        *pos += m as i32;
    }
    let prefill_ms = t_pf.elapsed().as_secs_f64() * 1000.0;

    let mut out = Vec::with_capacity(max_new);
    if last_tok != 1 && last_tok != 0 {
        out.push(last_tok);
    }
    let mut anchor = last_tok;
    let (mut steps, mut drafted, mut acc) = (0usize, 0usize, 0usize);
    let t_wall = Instant::now();
    while out.len() < max_new && (*pos as usize) + BLOCK_SIZE + 2 < tgt.max_ctx {
        steps += 1;
        dft.set_draft_inputs(tgt, *pos, anchor)?;
        tgt.ctx.launch_graph(gd)?;
        let (draft_toks, _confs) = dft.read_draft_toks_and_confs(tgt)?;
        drafted += BLOCK_SIZE;

        tgt.set_pos(*pos)?;
        let mut ver_in = [0i32; BLOCK_SIZE + 1];
        ver_in[0] = anchor;
        ver_in[1..].copy_from_slice(&draft_toks);
        tgt.embed_tokens(&ver_in)?;
        tgt.ctx.launch_graph(g8)?;
        let tgt_toks = tgt.read_tokens(BLOCK_SIZE + 1)?;

        let mut n_acc = 1usize;
        let mut next_anchor = tgt_toks[0];
        let mut done = false;
        for i in 0..=BLOCK_SIZE {
            let tt = tgt_toks[i];
            if tt == 1 {
                // Commit EOS token into KV context boundary cleanly
                n_acc = i + 1;
                done = true;
                break;
            }
            out.push(tt);
            if out.len() >= max_new {
                n_acc = i + 1;
                done = true;
                break;
            }
            if i < BLOCK_SIZE && tt == draft_toks[i] {
                acc += 1;
                n_acc = i + 2;
                continue;
            }
            n_acc = i + 1;
            next_anchor = tt;
            break;
        }
        dft.inject_ctx(tgt, *pos, n_acc)?;
        *pos += n_acc as i32;
        anchor = next_anchor;
        if done {
            break;
        }
    }
    let tokens = out.len();
    let wall_ms = t_wall.elapsed().as_secs_f64() * 1000.0;
    let tps = tokens as f64 / (wall_ms / 1000.0).max(1e-9);
    let mean_len = tokens as f64 / steps.max(1) as f64;
    Ok((
        out,
        TurnStat {
            tokens,
            wall_ms,
            tps,
            steps,
            acc,
            drafted,
            mean_len,
            prefill_ms,
            prompt_toks: new_prompt_ids.len(),
        },
    ))
}

fn encode_ids(tok: &Tokenizer, s: &str) -> Result<Vec<i32>, String> {
    tok.encode(s, false)
        .map(|e| e.get_ids().iter().map(|&x| x as i32).collect())
        .map_err(|e| format!("encode: {e}"))
}

fn decode_ids(tok: &Tokenizer, ids: &[i32]) -> String {
    let u: Vec<u32> = ids.iter().map(|&x| x as u32).collect();
    tok.decode(&u, true).unwrap_or_default()
}

fn run_conversation(
    tgt: &SparkTargetEngine,
    dft: &DSparkDraftEngine,
    tok: &Tokenizer,
    title: &str,
    turns: &[(&str, usize)],
) -> Result<(), String> {
    println!("\n============================================================");
    println!("CONVERSATION: {title}");
    println!("============================================================");
    tgt.clear_kv()?;
    dft.clear_kv(tgt)?;
    let mut pos = 0i32;
    for (ti, &(user_msg, max_new)) in turns.iter().enumerate() {
        let seg = if ti == 0 {
            format!("{SYS_HDR}<｜start▁of▁sentence｜><|User|>{user_msg}<｜end▁of▁sentence｜><｜start▁of▁sentence｜><|Bot|></think>")
        } else {
            format!("<｜end▁of▁sentence｜><｜start▁of▁sentence｜><|User|>{user_msg}<｜end▁of▁sentence｜><｜start▁of▁sentence｜><|Bot|></think>")
        };
        let p_ids = encode_ids(tok, &seg)?;
        let (out_ids, st) = spec_continue(tgt, dft, &mut pos, &p_ids, max_new)?;
        let reply = decode_ids(tok, &out_ids);
        println!("\n[Turn {} User] {user_msg}", ti + 1);
        println!(
            "[Turn {} Meta] pf={}tok ({:.1}ms) | out={}tok | wall={:.1}ms | {:.1} t/s | acc={}/{} ({:.1}%) | mean_len={:.2} | ctx_pos={pos}",
            ti + 1,
            st.prompt_toks,
            st.prefill_ms,
            st.tokens,
            st.wall_ms,
            st.tps,
            st.acc,
            st.drafted,
            100.0 * st.acc as f64 / st.drafted.max(1) as f64,
            st.mean_len,
        );
        println!("[Turn {} Bot]\n{reply}", ti + 1);
    }
    Ok(())
}

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().collect();
    let use_q4k = args.iter().any(|a| a == "--q4k");
    let use_from_q80 = args.iter().any(|a| a == "--from-q80");
    let interactive = args.iter().any(|a| a == "--interactive");
    let tok = Tokenizer::from_file(r"D:\kimi\spark-bench\models\Spark-X2.6-4B-HF\tokenizer.json")
        .map_err(|e| format!("tok load: {e}"))?;

    let t0 = Instant::now();
    let (label, mut tgt) = if use_q4k {
        (
            "Q4_K_M Baseline (BF16 embd/head)",
            SparkTargetEngine::load(r"D:\kimi\spark-bench\models\Spark-X2.6-4B-Q4_K_M.gguf", 4096)?,
        )
    } else if use_from_q80 {
        (
            "Strict NVFP4 W4xA4 (Q8_0->NVFP4, K=16, RNE, ceil=0, gate=NVFP4)",
            SparkTargetEngine::load_nvfp4_mode_opts(
                r"D:\kimi\spark-bench\models\Spark-X2.6-4B-Q8_0.gguf",
                4096,
                NvMode::W4A4ExactK16,
                false,
            )?,
        )
    } else {
        (
            "Strict NVFP4 W4xA4 (BF16->NVFP4, K=16, RNE, ceil=0, gate=NVFP4)",
            SparkTargetEngine::load_nvfp4_mode_opts(
                r"D:\kimi\spark-bench\models\Spark-X2.6-4B-HF",
                4096,
                NvMode::W4A4ExactK16,
                false,
            )?,
        )
    };
    let mut dft = DSparkDraftEngine::load(&tgt, r"D:\kimi\spark-bench\models\Spark-X2.6-4B-DSpark-Q4_0.gguf")?;
    let (free, total) = tgt.ctx.mem_info()?;
    println!(
        "Loaded {label} + DSpark in {:.0} ms | total_w={:.2} GiB | draft={:.1} MB | VRAM free={:.1}/{:.1} MiB",
        t0.elapsed().as_secs_f64() * 1000.0,
        tgt.total_weight_bytes as f64 / (1024.0 * 1024.0 * 1024.0),
        dft.total_weight_bytes as f64 / 1e6,
        free as f64 / 1048576.0,
        total as f64 / 1048576.0,
    );

    tgt.clear_kv()?;
    dft.clear_kv(&tgt)?;
    tgt.embed_tokens(&[0, 1, 2, 3, 4, 5, 6, 7])?;
    tgt.capture_m8_verify_graph()?;
    dft.set_draft_inputs(&tgt, 0, 0)?;
    dft.capture_draft_graph(&tgt)?;

    if interactive {
        println!("Interactive mode. Type message and press Enter ('/reset' clears KV, '/exit' quits).");
        tgt.clear_kv()?;
        dft.clear_kv(&tgt)?;
        let mut pos = 0i32;
        let mut first = true;
        let stdin = io::stdin();
        loop {
            print!("\nYou> ");
            io::stdout().flush().ok();
            let mut line = String::new();
            if stdin.lock().read_line(&mut line).map_err(|e| e.to_string())? == 0 {
                break;
            }
            let msg = line.trim();
            if msg == "/exit" {
                break;
            }
            if msg == "/reset" {
                tgt.clear_kv()?;
                dft.clear_kv(&tgt)?;
                pos = 0;
                first = true;
                println!("[reset]");
                continue;
            }
            if msg.is_empty() {
                continue;
            }
            let seg = if first {
                first = false;
                format!("{SYS_HDR}<｜start▁of▁sentence｜><|User|>{msg}<｜end▁of▁sentence｜><｜start▁of▁sentence｜><|Bot|></think>")
            } else {
                format!("<｜end▁of▁sentence｜><｜start▁of▁sentence｜><|User|>{msg}<｜end▁of▁sentence｜><｜start▁of▁sentence｜><|Bot|></think>")
            };
            let p_ids = encode_ids(&tok, &seg)?;
            let (out_ids, st) = spec_continue(&tgt, &dft, &mut pos, &p_ids, 512)?;
            println!(
                "\nBot ({} tok, {:.1} t/s, acc={}/{}, ml={:.2})>\n{}",
                st.tokens,
                st.tps,
                st.acc,
                st.drafted,
                st.mean_len,
                decode_ids(&tok, &out_ids),
            );
        }
        dft.destroy(&tgt);
        return Ok(());
    }

    run_conversation(
        &tgt,
        &dft,
        &tok,
        "1. Multi-Turn KV Cache Engineering (3 Turns)",
        &[
            ("我在用 Spark-X2.6-4B（36层，hidden=2560，Q_heads=16，KV_heads=4，head_dim=256，FP16 KV Cache）。请用简洁的中文解释什么是 GQA，并给出单 token 的 KV 显存计算公式。", 320),
            ("按你刚才说的配置，算一下 4096 个 token 的 KV Cache 一共需要多少 MiB？请写出具体乘法步骤。", 256),
            ("如果我想把 36 层中 27 层改成 512 滑动窗口（仅保留 9 层全局注意力），同样 4096 上下文下能省多少 MiB？", 280),
        ],
    )?;

    run_conversation(
        &tgt,
        &dft,
        &tok,
        "2. Chinese Math & Logic Trap",
        &[
            ("小明有 3 个苹果，给了小红 1 个，又买了一袋 5 个装的苹果，路上吃掉 2 个。请问他现在比最初多了几个苹果？请逐步计算并给出最终答案。", 220),
        ],
    )?;

    run_conversation(
        &tgt,
        &dft,
        &tok,
        "3. Rust Code Generation + Unit Tests",
        &[
            ("Write a safe Rust function parse_kv_pairs(input: &str) -> Result<Vec<(String, String)>, String> that splits lines, skips empty/comment (#) lines, trims whitespace, allows '=' inside values, and returns an error on lines without '='. Include 2 concise unit tests.", 420),
        ],
    )?;

    run_conversation(
        &tgt,
        &dft,
        &tok,
        "4. Strict JSON Instruction Following",
        &[
            ("请严格只输出一个合法 JSON 对象（不要用 markdown 代码块或任何多余解释），包含字段: \"language\"(字符串), \"is_compiled\"(布尔), \"year\"(整数), \"features\"(长度正好为3的字符串数组)，描述 Rust 语言。", 160),
        ],
    )?;

    run_conversation(
        &tgt,
        &dft,
        &tok,
        "5. NVFP4 vs MXFP4 Technical Accuracy",
        &[
            ("请对比 NVFP4 和 MXFP4 的核心区别（块大小、缩放因子格式、全局缩放、硬件要求），用简洁的 Markdown 表格 + 3 条工程结论说明。", 420),
        ],
    )?;

    dft.destroy(&tgt);
    Ok(())
}
