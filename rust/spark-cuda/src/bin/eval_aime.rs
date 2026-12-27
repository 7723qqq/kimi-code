use std::fs::File;
use std::io::{BufRead, BufReader, Write};
use std::time::Instant;

use serde::Deserialize;
use serde_json::json;
use spark_cuda::engine::{GenerateOptions, SparkEngine};

#[derive(Deserialize)]
struct AimeRow {
    problem_idx: i64,
    answer: i64,
    problem: String,
}

fn build_prompt(user: &str) -> String {
    format!(
        "<｜start▁of▁sentence｜><|System|>\nyou are a helpful assistant.\n\
         `thinking_effort` guides on how much to think in your thinking channel (not including the response channel), supported values include `low` and `high`.\n\
         Now the system is invoked with `thinking_effort=high`.<｜end▁of▁sentence｜>\
         <｜start▁of▁sentence｜><|User|>{user}<｜end▁of▁sentence｜>\
         <｜start▁of▁sentence｜><|Bot|><think>"
    )
}

fn extract_boxed(text: &str) -> Option<String> {
    let idx = text.rfind("\\boxed{")?;
    let bytes = text.as_bytes();
    let mut i = idx + 7;
    let mut depth = 1usize;
    let start = i;
    while i < bytes.len() && depth > 0 {
        match bytes[i] {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(text[start..i].trim().to_string());
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

fn parse_int(s: &str) -> Option<i64> {
    let cleaned: String = s.chars().filter(|c| c.is_ascii_digit() || *c == '-').collect();
    cleaned.parse::<i64>().ok()
}

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().collect();
    let mut max_tokens = 16384usize;
    let mut ctx_size = 24576usize;
    let mut temperature = 0.0f32;
    let mut top_p = 0.95f32;
    let mut conf_thresh = 0.40f32;
    let mut limit = 30usize;
    let mut loop_escape = true;
    let mut out_path = String::new();
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--max-tokens" if i + 1 < args.len() => { max_tokens = args[i + 1].parse().unwrap(); i += 2; }
            "--ctx" if i + 1 < args.len() => { ctx_size = args[i + 1].parse().unwrap(); i += 2; }
            "--temp" if i + 1 < args.len() => { temperature = args[i + 1].parse().unwrap(); i += 2; }
            "--top-p" if i + 1 < args.len() => { top_p = args[i + 1].parse().unwrap(); i += 2; }
            "--conf" if i + 1 < args.len() => { conf_thresh = args[i + 1].parse().unwrap(); i += 2; }
            "--limit" if i + 1 < args.len() => { limit = args[i + 1].parse().unwrap(); i += 2; }
            "--no-escape" => { loop_escape = false; i += 1; }
            "--out" if i + 1 < args.len() => { out_path = args[i + 1].clone(); i += 2; }
            _ => { i += 1; }
        }
    }

    let t0 = Instant::now();
    let mut eng = SparkEngine::load(
        r"D:\kimi\spark-bench\models\Spark-X2.6-4B-Q4_K_M.gguf",
        r"D:\kimi\spark-bench\models\Spark-X2.6-4B-DSpark-Q4_0.gguf",
        r"D:\kimi\spark-bench\models\Spark-X2.6-4B-HF\tokenizer.json",
        ctx_size,
    )?;
    let (free, total) = eng.tgt.ctx.mem_info()?;
    println!(
        "[loaded] rust/spark-cuda AIME 2026 in {:.0}ms | ctx={ctx_size} max_tokens={max_tokens} temp={temperature} top_p={top_p} conf={conf_thresh} | VRAM free={:.0}/{:.0} MiB",
        t0.elapsed().as_secs_f64() * 1000.0,
        free as f64 / 1048576.0,
        total as f64 / 1048576.0,
    );

    let f = File::open(r"D:\kimi\spark-bench\train-data\official-x26\aime_2026.jsonl")
        .map_err(|e| e.to_string())?;
    let mut rows: Vec<AimeRow> = Vec::new();
    for line in BufReader::new(f).lines() {
        let l = line.map_err(|e| e.to_string())?;
        if l.trim().is_empty() { continue; }
        rows.push(serde_json::from_str(&l).map_err(|e| e.to_string())?);
        if rows.len() >= limit { break; }
    }

    let opts = GenerateOptions {
        max_tokens,
        temperature,
        top_p,
        conf_thresh,
        loop_escape,
        escape_temp: 0.85,
        escape_burst: 64,
        repeat_penalty: 1.08,
        stop_strings: vec!["<｜end▁of▁sentence｜>".to_string()],
        grammar: None,
        grammar_root: None,
    };

    let mut correct = 0usize;
    let mut trunc = 0usize;
    let mut total_tok = 0usize;
    let mut total_ms = 0.0f64;
    let mut total_esc = 0usize;
    let mut total_draft = 0usize;
    let mut total_acc = 0usize;
    let mut recs = Vec::new();

    for r in &rows {
        let prompt = build_prompt(&format!(
            "{}\n\nPlease reason step by step, and put your final integer answer within \\boxed{{}}.",
            r.problem
        ));
        let res = eng.generate(&prompt, &opts)?;
        let (closed, ans) = match res.text.rfind("</think>") {
            Some(pos) => (true, res.text[pos + 8..].trim()),
            None => (false, ""),
        };
        let pred = if closed { extract_boxed(ans).and_then(|s| parse_int(&s)) } else { None };
        let ok = closed && pred == Some(r.answer);
        if ok { correct += 1; }
        if !closed { trunc += 1; }
        total_tok += res.tokens;
        total_ms += res.wall_ms;
        total_esc += res.loop_escapes;
        total_draft += res.drafted;
        total_acc += res.accepted;
        let status = if ok { "PASS" } else if closed { "WRONG" } else { "TRUNC" };
        let acc_pct = if res.drafted > 0 { 100.0 * res.accepted as f64 / res.drafted as f64 } else { 0.0 };
        println!(
            "  [AIME #{:02}] {status:5} pred={:<6} gold={:<4} tok={:5} {:5.1}t/s {:5.1}s acc={:4.1}% esc={} m4={}/{}",
            r.problem_idx,
            pred.map(|v| v.to_string()).unwrap_or_else(|| "null".into()),
            r.answer,
            res.tokens,
            res.tps,
            res.wall_ms / 1000.0,
            acc_pct,
            res.loop_escapes,
            res.m4_steps,
            res.steps,
        );
        recs.push(json!({
            "problemIdx": r.problem_idx, "ok": ok, "closed": closed,
            "pred": pred, "gold": r.answer, "tokens": res.tokens,
            "wallMs": res.wall_ms.round(), "tps": (res.tps * 10.0).round() / 10.0,
            "accepted": res.accepted, "drafted": res.drafted,
            "loopEscapes": res.loop_escapes, "m4Steps": res.m4_steps, "steps": res.steps,
        }));
    }

    let avg_tps = total_tok as f64 / (total_ms / 1000.0).max(1e-6);
    let acc_rate = if total_draft > 0 { 100.0 * total_acc as f64 / total_draft as f64 } else { 0.0 };
    println!(
        "\n=> SPARK_CUDA AIME 2026: {correct}/{} ({:.1}%) | trunc={trunc} | acc={acc_rate:.1}% | escapes={total_esc} | avg_tok={:.0} | avg_tps={avg_tps:.1} | total_time={:.1}s",
        rows.len(),
        100.0 * correct as f64 / rows.len() as f64,
        total_tok as f64 / rows.len() as f64,
        total_ms / 1000.0,
    );

    if !out_path.is_empty() {
        let mut out = File::create(&out_path).map_err(|e| e.to_string())?;
        let summary = json!({
            "engine": "rust/spark-cuda",
            "temp": temperature, "topP": top_p, "confThresh": conf_thresh,
            "correct": correct, "total": rows.len(), "trunc": trunc,
            "accPct": acc_rate, "loopEscapes": total_esc,
            "avgTok": total_tok as f64 / rows.len() as f64,
            "avgTps": avg_tps, "totalSec": total_ms / 1000.0,
            "records": recs,
        });
        out.write_all(serde_json::to_string_pretty(&summary).unwrap().as_bytes()).map_err(|e| e.to_string())?;
    }
    Ok(())
}
