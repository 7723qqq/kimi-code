use std::collections::HashMap;
use std::env;
use std::fs;
use std::time::Instant;

use serde::Deserialize;
use spark_cuda::engine::{PromptSegment, encode_segments_with_tokenizer};
use spark_cuda::model::{H, N_LAYERS, SparkTargetEngine, VOCAB};
use tokenizers::Tokenizer;

#[derive(Deserialize)]
struct MgsmPair {
    en: String,
    zh: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TokenScript {
    Cjk,
    AsciiAlpha,
    Other,
}

fn build_byte_decoder() -> HashMap<char, u8> {
    let mut bs: Vec<u8> = (b'!'..=b'~').collect();
    bs.extend(0xA1u8..=0xACu8);
    bs.extend(0xAEu8..=0xFFu8);
    let mut n = 0u32;
    for b in 0u8..=255u8 {
        if !bs.contains(&b) {
            bs.push(b);
        }
    }
    let mut map = HashMap::with_capacity(256);
    for (idx, &b) in bs.iter().enumerate() {
        let ch = if (b'!'..=b'~').contains(&b)
            || (0xA1..=0xAC).contains(&b)
            || (0xAE..=0xFF).contains(&b)
        {
            b as char
        } else {
            let c = char::from_u32(256 + n).unwrap();
            n += 1;
            c
        };
        let _ = idx;
        map.insert(ch, b);
    }
    map
}

fn classify_vocab(tok: &Tokenizer) -> Vec<TokenScript> {
    let byte_dec = build_byte_decoder();
    let added = tok.get_added_tokens_decoder();
    let mut out = vec![TokenScript::Other; VOCAB];
    for id in 0..VOCAB {
        if added.contains_key(&(id as u32)) {
            continue;
        }
        let Some(s) = tok.id_to_token(id as u32) else {
            continue;
        };
        let mut raw = Vec::with_capacity(s.len());
        let mut ok = true;
        for ch in s.chars() {
            if let Some(&b) = byte_dec.get(&ch) {
                raw.push(b);
            } else {
                ok = false;
                break;
            }
        }
        if !ok {
            continue;
        }
        let Ok(txt) = std::str::from_utf8(&raw) else {
            continue;
        };
        if txt.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c)) {
            out[id] = TokenScript::Cjk;
        } else if txt.chars().any(|c| c.is_ascii_alphabetic())
            && txt.bytes().all(|b| b < 0x80)
        {
            out[id] = TokenScript::AsciiAlpha;
        }
    }
    out
}

fn build_guards(tok: &Tokenizer) -> (Vec<String>, std::collections::HashSet<i32>) {
    let added = tok.get_added_tokens_decoder();
    let mut ids = std::collections::HashSet::with_capacity(added.len());
    let mut strs = Vec::with_capacity(added.len());
    for (id, info) in added {
        ids.insert(id as i32);
        if !info.content.is_empty() {
            strs.push(info.content);
        }
    }
    strs.sort_unstable_by(|a, b| b.len().cmp(&a.len()).then_with(|| a.cmp(b)));
    strs.dedup();
    (strs, ids)
}

fn mean_vec(rows: &[Vec<f32>]) -> Vec<f32> {
    let mut mu = vec![0f32; H];
    if rows.is_empty() {
        return mu;
    }
    for r in rows {
        for (i, &v) in r.iter().enumerate() {
            mu[i] += v;
        }
    }
    let inv = 1.0 / rows.len() as f32;
    for v in &mut mu {
        *v *= inv;
    }
    mu
}

fn dot(a: &[f32], b: &[f32]) -> f64 {
    let mut s = 0f64;
    for i in 0..a.len() {
        s += (a[i] as f64) * (b[i] as f64);
    }
    s
}

fn norm(a: &[f32]) -> f64 {
    dot(a, a).sqrt().max(1e-12)
}

fn cosine(a: &[f32], b: &[f32]) -> f64 {
    dot(a, b) / (norm(a) * norm(b))
}

fn center_rows(rows: &[Vec<f32>], mu: &[f32]) -> Vec<Vec<f32>> {
    rows.iter()
        .map(|r| r.iter().zip(mu.iter()).map(|(&a, &b)| a - b).collect())
        .collect()
}

fn gram_centered(rows: &[Vec<f32>]) -> Vec<f64> {
    let n = rows.len();
    let mut k = vec![0f64; n * n];
    for i in 0..n {
        for j in i..n {
            let d = dot(&rows[i], &rows[j]);
            k[i * n + j] = d;
            k[j * n + i] = d;
        }
    }
    let mut row_m = vec![0f64; n];
    let mut all_m = 0f64;
    for i in 0..n {
        let s: f64 = (0..n).map(|j| k[i * n + j]).sum();
        row_m[i] = s / n as f64;
        all_m += row_m[i];
    }
    all_m /= n as f64;
    for i in 0..n {
        for j in 0..n {
            k[i * n + j] = k[i * n + j] - row_m[i] - row_m[j] + all_m;
        }
    }
    k
}

fn linear_cka(a_rows: &[Vec<f32>], b_rows: &[Vec<f32>]) -> f64 {
    let n = a_rows.len();
    let ka = gram_centered(a_rows);
    let kb = gram_centered(b_rows);
    let mut ab = 0f64;
    let mut aa = 0f64;
    let mut bb = 0f64;
    for i in 0..n * n {
        ab += ka[i] * kb[i];
        aa += ka[i] * ka[i];
        bb += kb[i] * kb[i];
    }
    ab / (aa.sqrt() * bb.sqrt()).max(1e-12)
}

fn retrieval_r1(src: &[Vec<f32>], dst: &[Vec<f32>]) -> f64 {
    let n = src.len();
    let mut hits = 0usize;
    for i in 0..n {
        let mut best_j = 0usize;
        let mut best_c = f64::NEG_INFINITY;
        for j in 0..n {
            let c = cosine(&src[i], &dst[j]);
            if c > best_c {
                best_c = c;
                best_j = j;
            }
        }
        if best_j == i {
            hits += 1;
        }
    }
    hits as f64 / n.max(1) as f64
}

fn script_mass(logits: &[f32], scripts: &[TokenScript]) -> (f64, f64) {
    let max_l = logits.iter().copied().fold(f32::NEG_INFINITY, f32::max) as f64;
    let mut cjk = 0f64;
    let mut asc = 0f64;
    for (id, &lv) in logits.iter().enumerate() {
        let w = (lv as f64 - max_l).exp();
        match scripts[id] {
            TokenScript::Cjk => cjk += w,
            TokenScript::AsciiAlpha => asc += w,
            TokenScript::Other => {}
        }
    }
    let denom = (cjk + asc).max(1e-30);
    (cjk / denom, asc / denom)
}

fn main() -> Result<(), String> {
    let args: Vec<String> = env::args().collect();
    let model_path = args
        .get(1)
        .map(String::as_str)
        .unwrap_or(r"D:\kimi\spark-bench\models\Spark-X2.6-4B-Q4_K_M.gguf");
    let tok_path = args
        .get(2)
        .map(String::as_str)
        .unwrap_or(r"D:\kimi\spark-bench\models\Spark-X2.6-4B-HF\tokenizer.json");
    let data_path = args
        .get(3)
        .map(String::as_str)
        .unwrap_or(r"D:\kimi\spark-bench\train-data\bilingual-v6\mgsm_pair_eval_80.jsonl");
    let limit: usize = args
        .get(4)
        .and_then(|s| s.parse().ok())
        .unwrap_or(80);

    let t0 = Instant::now();
    let tok = Tokenizer::from_file(tok_path).map_err(|e| format!("tokenizer load: {e}"))?;
    let (guards, guard_ids) = build_guards(&tok);
    let scripts = classify_vocab(&tok);
    let raw = fs::read_to_string(data_path).map_err(|e| format!("read {data_path}: {e}"))?;
    let pairs: Vec<MgsmPair> = raw
        .lines()
        .filter(|l| !l.trim().is_empty())
        .take(limit)
        .map(|l| serde_json::from_str(l).map_err(|e| format!("parse jsonl: {e}")))
        .collect::<Result<Vec<_>, _>>()?;
    println!("Loaded {} parallel pairs from {data_path}", pairs.len());

    let tgt = SparkTargetEngine::load(model_path, 1024)?;
    println!(
        "Loaded {model_path} in {:.0} ms",
        t0.elapsed().as_secs_f64() * 1000.0
    );

    let taps = N_LAYERS + 1;
    let n = pairs.len();
    let mut en_last: Vec<Vec<Vec<f32>>> = vec![Vec::with_capacity(n); taps];
    let mut zh_last: Vec<Vec<Vec<f32>>> = vec![Vec::with_capacity(n); taps];
    let mut en_pool: Vec<Vec<Vec<f32>>> = vec![Vec::with_capacity(n); taps];
    let mut zh_pool: Vec<Vec<Vec<f32>>> = vec![Vec::with_capacity(n); taps];
    let mut en_lens_cjk = vec![0f64; taps];
    let mut zh_lens_cjk = vec![0f64; taps];
    let mut lens_cnt = vec![0usize; taps];

    let encode_prompt = |text: &str| -> Result<(Vec<i32>, usize, usize), String> {
        let prefix = encode_segments_with_tokenizer(
            &tok,
            &guards,
            &guard_ids,
            &[
                PromptSegment::Control("<｜start▁of▁sentence｜>"),
                PromptSegment::Control("<|User|>"),
            ],
        )?;
        let body = encode_segments_with_tokenizer(
            &tok,
            &guards,
            &guard_ids,
            &[PromptSegment::Literal(text)],
        )?;
        let suffix = encode_segments_with_tokenizer(
            &tok,
            &guards,
            &guard_ids,
            &[
                PromptSegment::Control("<｜end▁of▁sentence｜>"),
                PromptSegment::Control("<｜start▁of▁sentence｜>"),
                PromptSegment::Control("<|Bot|>"),
                PromptSegment::Control("</think>"),
            ],
        )?;
        let p_s = prefix.len();
        let p_e = p_s + body.len();
        let mut all = prefix;
        all.extend_from_slice(&body);
        all.extend_from_slice(&suffix);
        Ok((all, p_s, p_e))
    };

    let t_run = Instant::now();
    for (pi, pair) in pairs.iter().enumerate() {
        let (en_ids, en_s, en_e) = encode_prompt(&pair.en)?;
        tgt.forward_probe_layer_states(&en_ids, en_s, en_e, &[], |tap, last, pool, lens| {
            en_last[tap].push(last.to_vec());
            en_pool[tap].push(pool.to_vec());
            if let Some(logits) = lens {
                let (cjk_p, _) = script_mass(logits, &scripts);
                en_lens_cjk[tap] += cjk_p;
                lens_cnt[tap] += 1;
            }
            Ok(())
        })?;
        let (zh_ids, zh_s, zh_e) = encode_prompt(&pair.zh)?;
        tgt.forward_probe_layer_states(&zh_ids, zh_s, zh_e, &[], |tap, last, pool, lens| {
            zh_last[tap].push(last.to_vec());
            zh_pool[tap].push(pool.to_vec());
            if let Some(logits) = lens {
                let (cjk_p, _) = script_mass(logits, &scripts);
                zh_lens_cjk[tap] += cjk_p;
            }
            Ok(())
        })?;
        if (pi + 1) % 20 == 0 || pi + 1 == n {
            println!("  probed {}/{n} pairs ({:.1}s)", pi + 1, t_run.elapsed().as_secs_f64());
        }
    }

    println!(
        "\n{:>5} | {:>7} {:>7} {:>7} {:>7} {:>7} | {:>7} {:>7} {:>7} {:>7} | {:>7} {:>7}",
        "tap", "raw_L", "cnt_L", "cka_L", "r1_L", "gap_L", "raw_P", "cnt_P", "cka_P", "r1_P", "en_CJK%", "zh_CJK%"
    );
    println!("{}", "-".repeat(106));
    for tap in 0..taps {
        let label = if tap == 0 {
            "embd".to_string()
        } else {
            format!("L{:02}", tap - 1)
        };
        let raw_l: f64 = (0..n).map(|i| cosine(&en_last[tap][i], &zh_last[tap][i])).sum::<f64>() / n as f64;
        let mu_en_l = mean_vec(&en_last[tap]);
        let mu_zh_l = mean_vec(&zh_last[tap]);
        let diff_l: Vec<f32> = mu_en_l.iter().zip(mu_zh_l.iter()).map(|(&a, &b)| a - b).collect();
        let mean_norm_l = (0..n).map(|i| 0.5 * (norm(&en_last[tap][i]) + norm(&zh_last[tap][i]))).sum::<f64>() / n as f64;
        let gap_l = norm(&diff_l) / mean_norm_l.max(1e-12);
        let c_en_l = center_rows(&en_last[tap], &mu_en_l);
        let c_zh_l = center_rows(&zh_last[tap], &mu_zh_l);
        let cnt_l: f64 = (0..n).map(|i| cosine(&c_en_l[i], &c_zh_l[i])).sum::<f64>() / n as f64;
        let cka_l = linear_cka(&c_en_l, &c_zh_l);
        let r1_l = 0.5 * (retrieval_r1(&c_en_l, &c_zh_l) + retrieval_r1(&c_zh_l, &c_en_l));

        let raw_p: f64 = (0..n).map(|i| cosine(&en_pool[tap][i], &zh_pool[tap][i])).sum::<f64>() / n as f64;
        let mu_en_p = mean_vec(&en_pool[tap]);
        let mu_zh_p = mean_vec(&zh_pool[tap]);
        let c_en_p = center_rows(&en_pool[tap], &mu_en_p);
        let c_zh_p = center_rows(&zh_pool[tap], &mu_zh_p);
        let cnt_p: f64 = (0..n).map(|i| cosine(&c_en_p[i], &c_zh_p[i])).sum::<f64>() / n as f64;
        let cka_p = linear_cka(&c_en_p, &c_zh_p);
        let r1_p = 0.5 * (retrieval_r1(&c_en_p, &c_zh_p) + retrieval_r1(&c_zh_p, &c_en_p));

        let (en_s, zh_s) = if lens_cnt[tap] > 0 {
            (
                format!("{:6.1}%", 100.0 * en_lens_cjk[tap] / lens_cnt[tap] as f64),
                format!("{:6.1}%", 100.0 * zh_lens_cjk[tap] / lens_cnt[tap] as f64),
            )
        } else {
            ("    -  ".to_string(), "    -  ".to_string())
        };
        println!(
            "{label:>5} | {raw_l:7.3} {cnt_l:7.3} {cka_l:7.3} {r1_l:7.3} {gap_l:7.3} | {raw_p:7.3} {cnt_p:7.3} {cka_p:7.3} {r1_p:7.3} | {en_s:>7} {zh_s:>7}"
        );
    }
    Ok(())
}
