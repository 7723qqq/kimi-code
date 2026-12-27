use std::fs::File;
use std::io::{BufRead, BufReader, Write};
use std::time::Instant;

use serde::Deserialize;
use serde_json::json;
use spark_cuda::engine::{GenerateOptions, SparkEngine};

#[derive(Deserialize)]
struct GaokaoRow {
    id: String,
    query: String,
    target: serde_json::Value,
    max_score: i64,
    question_type: String,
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

fn norm_letters(s: &str) -> String {
    let mut v: Vec<char> = s
        .to_ascii_uppercase()
        .chars()
        .filter(|c| matches!(c, 'A' | 'B' | 'C' | 'D'))
        .collect();
    v.sort_unstable();
    v.dedup();
    v.into_iter().collect()
}

fn extract_choice(ans: &str, is_multi: bool) -> Option<String> {
    if let Some(b) = extract_boxed(ans) {
        let letters = norm_letters(&b);
        if !letters.is_empty() {
            return if is_multi { Some(letters) } else { letters.chars().next().map(|c| c.to_string()) };
        }
    }
    let bytes = ans.as_bytes();
    let mut last_seq = String::new();
    let mut cur = String::new();
    for &b in bytes {
        let ch = b.to_ascii_uppercase() as char;
        if matches!(ch, 'A' | 'B' | 'C' | 'D') {
            cur.push(ch);
        } else {
            if !cur.is_empty() && cur.len() <= 4 {
                last_seq = cur.clone();
            }
            cur.clear();
        }
    }
    if !cur.is_empty() && cur.len() <= 4 {
        last_seq = cur;
    }
    if last_seq.is_empty() {
        None
    } else if is_multi {
        Some(norm_letters(&last_seq))
    } else {
        last_seq.chars().last().map(|c| c.to_string())
    }
}

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().collect();
    let mut max_tokens = 16384usize;
    let mut ctx_size = 24576usize;
    let mut loop_escape = true;
    let mut temperature = 0.0f32;
    let mut top_p = 0.95f32;
    let mut conf_thresh = 0.40f32;
    let mut only_ids: Vec<String> = Vec::new();
    let mut out_path = String::new();
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--max-tokens" if i + 1 < args.len() => { max_tokens = args[i + 1].parse().unwrap(); i += 2; }
            "--ctx" if i + 1 < args.len() => { ctx_size = args[i + 1].parse().unwrap(); i += 2; }
            "--temp" if i + 1 < args.len() => { temperature = args[i + 1].parse().unwrap(); i += 2; }
            "--top-p" if i + 1 < args.len() => { top_p = args[i + 1].parse().unwrap(); i += 2; }
            "--conf" if i + 1 < args.len() => { conf_thresh = args[i + 1].parse().unwrap(); i += 2; }
            "--only" if i + 1 < args.len() => { only_ids = args[i + 1].split(',').map(|s| s.to_string()).collect(); i += 2; }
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
        "[loaded] rust/spark-cuda (ZERO llama.cpp!) in {:.0}ms | ctx={ctx_size} max_tokens={max_tokens} loop_escape={loop_escape} | VRAM free={:.0}/{:.0} MiB",
        t0.elapsed().as_secs_f64() * 1000.0,
        free as f64 / 1048576.0,
        total as f64 / 1048576.0,
    );

    let f = File::open(r"D:\kimi\spark-bench\train-data\official-x26\gaokao_math_2026.jsonl")
        .map_err(|e| e.to_string())?;
    let mut rows: Vec<GaokaoRow> = Vec::new();
    for line in BufReader::new(f).lines() {
        let l = line.map_err(|e| e.to_string())?;
        if l.trim().is_empty() { continue; }
        let r: GaokaoRow = serde_json::from_str(&l).map_err(|e| e.to_string())?;
        if r.question_type == "单选题" || r.question_type == "多选题" {
            if only_ids.is_empty() || only_ids.iter().any(|k| r.id.ends_with(k) || r.id == *k) {
                rows.push(r);
            }
        }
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
    let mut earned = 0i64;
    let mut total_pts = 0i64;
    let mut total_tok = 0usize;
    let mut total_ms = 0.0f64;
    let mut total_esc = 0usize;
    let mut recs = Vec::new();

    for r in &rows {
        let is_multi = r.question_type == "多选题";
        let inst = if is_multi {
            "本题为多选题，请将所有正确选项字母（如 ACD）放入 \\boxed{} 中。"
        } else {
            "请将唯一正确选项字母放入 \\boxed{} 中。"
        };
        let prompt = build_prompt(&format!("{}\n\n{inst}", r.query));
        let res = eng.generate(&prompt, &opts)?;
        let (closed, ans) = match res.text.rfind("</think>") {
            Some(pos) => (true, res.text[pos + 8..].trim()),
            None => (false, ""),
        };
        let pred = if closed { extract_choice(ans, is_multi) } else { None };
        let gold_str = match &r.target {
            serde_json::Value::String(s) => s.clone(),
            other => other.to_string(),
        };
        let gold = norm_letters(&gold_str);
        let ok = closed && pred.as_deref() == Some(gold.as_str());
        total_pts += r.max_score;
        if ok { correct += 1; earned += r.max_score; }
        if !closed { trunc += 1; }
        total_tok += res.tokens;
        total_ms += res.wall_ms;
        total_esc += res.loop_escapes;
        let status = if ok { "PASS" } else if closed { "WRONG" } else { "TRUNC" };
        let acc_pct = if res.drafted > 0 { 100.0 * res.accepted as f64 / res.drafted as f64 } else { 0.0 };
        println!(
            "  [{}] {status:5} pred={} gold={gold} ({}pt) tok={} {:.0}t/s {:.1}s acc={acc_pct:.1}% esc={} m4={}/{}",
            r.id,
            pred.as_deref().unwrap_or("null"),
            r.max_score,
            res.tokens,
            res.tps,
            res.wall_ms / 1000.0,
            res.loop_escapes,
            res.m4_steps,
            res.steps,
        );
        recs.push(json!({
            "id": r.id, "ok": ok, "closed": closed, "pred": pred, "gold": gold,
            "pts": r.max_score, "tokens": res.tokens, "wallMs": res.wall_ms.round(),
            "tps": (res.tps * 10.0).round() / 10.0, "loopEscapes": res.loop_escapes,
            "m4Steps": res.m4_steps, "steps": res.steps,
        }));
    }

    let avg_tps = total_tok as f64 / (total_ms / 1000.0).max(1e-6);
    println!(
        "\n=> SPARK_CUDA Gaokao 2026 Choice: {correct}/{} ({:.1}%) | pts={earned}/{total_pts} | trunc={trunc} | escapes={total_esc} | avg_tok={:.0} | avg_tps={avg_tps:.1} | total_time={:.1}s",
        rows.len(),
        100.0 * correct as f64 / rows.len() as f64,
        total_tok as f64 / rows.len() as f64,
        total_ms / 1000.0,
    );

    if !out_path.is_empty() {
        let mut out = File::create(&out_path).map_err(|e| e.to_string())?;
        let summary = json!({
            "engine": "rust/spark-cuda",
            "correct": correct, "total": rows.len(),
            "earnedPts": earned, "totalPts": total_pts,
            "trunc": trunc, "loopEscapes": total_esc,
            "avgTok": total_tok as f64 / rows.len() as f64,
            "avgTps": avg_tps, "totalSec": total_ms / 1000.0,
            "records": recs,
        });
        out.write_all(serde_json::to_string_pretty(&summary).unwrap().as_bytes()).map_err(|e| e.to_string())?;
    }
    Ok(())
}
