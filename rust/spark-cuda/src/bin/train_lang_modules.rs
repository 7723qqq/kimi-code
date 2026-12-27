use std::collections::HashSet;
use std::env;
use std::fs;
use std::path::Path;
use std::time::Instant;

use serde::Deserialize;
use spark_cuda::engine::{PromptSegment, encode_segments_with_tokenizer};
use spark_cuda::model::{CORE_END, H, LANG_EARLY_END, N_LAYERS};
use spark_cuda::train::{LoraTrainConfig, SparkLoraTrainer};
use tokenizers::Tokenizer;

#[derive(Deserialize)]
struct TrainPair {
    en_q: String,
    zh_q: String,
}

#[derive(Deserialize)]
struct LmPair {
    prompt: String,
    answer: String,
}

#[derive(Deserialize)]
struct EvalPair {
    en: String,
    zh: String,
}

struct EncPair {
    en_ids: Vec<i32>,
    en_s: usize,
    en_e: usize,
    zh_ids: Vec<i32>,
    zh_s: usize,
    zh_e: usize,
}

struct AnchorSet {
    in_last: Vec<f32>,
    in_pool: Vec<f32>,
    out_last: Vec<f32>,
    out_pool: Vec<f32>,
}

fn build_guards(tok: &Tokenizer) -> (Vec<String>, HashSet<i32>) {
    let added = tok.get_added_tokens_decoder();
    let mut ids = HashSet::with_capacity(added.len());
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

fn encode_q(
    tok: &Tokenizer,
    guards: &[String],
    guard_ids: &HashSet<i32>,
    text: &str,
) -> Result<(Vec<i32>, usize, usize), String> {
    let prefix = encode_segments_with_tokenizer(
        tok,
        guards,
        guard_ids,
        &[
            PromptSegment::Control("<｜start▁of▁sentence｜>"),
            PromptSegment::Control("<|User|>"),
        ],
    )?;
    let body = encode_segments_with_tokenizer(
        tok,
        guards,
        guard_ids,
        &[PromptSegment::Literal(text)],
    )?;
    let suffix = encode_segments_with_tokenizer(
        tok,
        guards,
        guard_ids,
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
}

fn encode_lm(
    tok: &Tokenizer,
    guards: &[String],
    guard_ids: &HashSet<i32>,
    prompt: &str,
    answer: &str,
    max_len: usize,
) -> Result<(Vec<i32>, Vec<i32>), String> {
    let (mut ids, p_s, p_e) = encode_q(tok, guards, guard_ids, prompt)?;
    let mut labels = vec![-1i32; ids.len()];
    if !answer.is_empty() {
        let ans_ids = encode_segments_with_tokenizer(
            tok,
            guards,
            guard_ids,
            &[
                PromptSegment::Literal(answer),
                PromptSegment::Control("<｜end▁of▁sentence｜>"),
            ],
        )?;
        let room = max_len.saturating_sub(ids.len());
        let take = ans_ids.len().min(room);
        ids.extend_from_slice(&ans_ids[..take]);
        labels.extend_from_slice(&ans_ids[..take]);
    } else {
        for pos in p_s..p_e {
            labels[pos] = ids[pos];
        }
    }
    Ok((ids, labels))
}

fn mean_pair(a: &[f32], b: &[f32]) -> Vec<f32> {
    a.iter().zip(b.iter()).map(|(&x, &y)| 0.5 * (x + y)).collect()
}

fn dot(a: &[f32], b: &[f32]) -> f64 {
    a.iter().zip(b.iter()).map(|(&x, &y)| (x as f64) * (y as f64)).sum()
}

fn norm(a: &[f32]) -> f64 {
    dot(a, a).sqrt().max(1e-12)
}

fn cosine(a: &[f32], b: &[f32]) -> f64 {
    dot(a, b) / (norm(a) * norm(b))
}

fn mean_vec(rows: &[Vec<f32>]) -> Vec<f32> {
    let mut mu = vec![0f32; H];
    for r in rows {
        for (i, &v) in r.iter().enumerate() {
            mu[i] += v;
        }
    }
    let inv = 1.0 / rows.len().max(1) as f32;
    for v in &mut mu {
        *v *= inv;
    }
    mu
}

fn center_rows(rows: &[Vec<f32>], mu: &[f32]) -> Vec<Vec<f32>> {
    rows.iter()
        .map(|r| r.iter().zip(mu.iter()).map(|(&a, &b)| a - b).collect())
        .collect()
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
    let mut rm = vec![0f64; n];
    let mut am = 0f64;
    for i in 0..n {
        let s: f64 = (0..n).map(|j| k[i * n + j]).sum();
        rm[i] = s / n as f64;
        am += rm[i];
    }
    am /= n as f64;
    for i in 0..n {
        for j in 0..n {
            k[i * n + j] = k[i * n + j] - rm[i] - rm[j] + am;
        }
    }
    k
}

fn linear_cka(a: &[Vec<f32>], b: &[Vec<f32>]) -> f64 {
    let ka = gram_centered(a);
    let kb = gram_centered(b);
    let mut ab = 0f64;
    let mut aa = 0f64;
    let mut bb = 0f64;
    for i in 0..ka.len() {
        ab += ka[i] * kb[i];
        aa += ka[i] * ka[i];
        bb += kb[i] * kb[i];
    }
    ab / (aa.sqrt() * bb.sqrt()).max(1e-12)
}

fn report_metrics(tag: &str, en: &[Vec<f32>], zh: &[Vec<f32>]) {
    let n = en.len();
    let raw: f64 = (0..n).map(|i| cosine(&en[i], &zh[i])).sum::<f64>() / n.max(1) as f64;
    let mu_e = mean_vec(en);
    let mu_z = mean_vec(zh);
    let diff: Vec<f32> = mu_e.iter().zip(mu_z.iter()).map(|(&a, &b)| a - b).collect();
    let mn = (0..n).map(|i| 0.5 * (norm(&en[i]) + norm(&zh[i]))).sum::<f64>() / n.max(1) as f64;
    let gap = norm(&diff) / mn.max(1e-12);
    let ce = center_rows(en, &mu_e);
    let cz = center_rows(zh, &mu_z);
    let cnt: f64 = (0..n).map(|i| cosine(&ce[i], &cz[i])).sum::<f64>() / n.max(1) as f64;
    let cka = linear_cka(&ce, &cz);
    let r1 = 0.5 * (retrieval_r1(&ce, &cz) + retrieval_r1(&cz, &ce));
    println!(
        "  {tag:14}: raw={raw:.3} cnt={cnt:.3} cka={cka:.3} r1={r1:.3} gap={gap:.3}"
    );
}

fn lang_layer_mask() -> [bool; N_LAYERS] {
    let mut mask = [false; N_LAYERS];
    for i in 0..LANG_EARLY_END {
        mask[i] = true;
    }
    for i in CORE_END..N_LAYERS {
        mask[i] = true;
    }
    mask
}

fn train_one_language(
    trainer: &mut SparkLoraTrainer,
    lang: &str,
    pairs: &[EncPair],
    anchors: &[AnchorSet],
    lm_samples: &[(Vec<i32>, Vec<i32>)],
    epochs: usize,
    grad_accum: usize,
    lr: f32,
    w_lm: f32,
    out_path: &Path,
) -> Result<(), String> {
    let is_zh = lang == "zh";
    let n = pairs.len();
    println!(
        "\n=== Training peer language module lang_{lang} (early=0..{LANG_EARLY_END}, core={LANG_EARLY_END}..{CORE_END} FROZEN, late={CORE_END}..{N_LAYERS}, lm_samples={}) ===",
        lm_samples.len()
    );
    let mask = lang_layer_mask();
    trainer.set_active_layers(mask);
    println!("  trainable params: {}", trainer.num_trainable_params());

    let mut step_num = 0usize;
    let total_steps = ((n * epochs) + grad_accum - 1) / grad_accum;
    for ep in 0..epochs {
        let t_ep = Instant::now();
        let mut align_sum = 0.0f64;
        let mut lm_sum = 0.0f64;
        let mut gnorm_sum = 0.0f64;
        let mut opt_steps = 0usize;
        trainer.zero_grads()?;
        let mut accum_cnt = 0usize;
        for i in 0..n {
            let idx = (i * 37 + ep * 13) % n;
            let p = &pairs[idx];
            let a = &anchors[idx];
            let (ids, ps, pe) = if is_zh {
                (&p.zh_ids, p.zh_s, p.zh_e)
            } else {
                (&p.en_ids, p.en_s, p.en_e)
            };
            let inv_acc = 1.0 / grad_accum as f32;
            let seed = 0x9e3779b9u64 ^ ((ep as u64) << 20) ^ (i as u64);
            let (il, ip, ol, op) = trainer.forward_backward_boundary_align(
                ids,
                ps,
                pe,
                LANG_EARLY_END,
                CORE_END,
                &a.in_last,
                &a.in_pool,
                &a.out_last,
                &a.out_pool,
                1.0,
                1.0,
                inv_acc,
                true,
                seed,
            )?;
            align_sum += (il + ip + ol + op) as f64 * 0.25;
            if w_lm > 0.0 && !lm_samples.is_empty() {
                let lm_idx = (i + ep * n) % lm_samples.len();
                let (lm_ids, lm_lbl) = &lm_samples[lm_idx];
                let (ce, _) = trainer.forward_backward_sample(
                    lm_ids,
                    lm_lbl,
                    w_lm * inv_acc,
                    true,
                    seed.wrapping_add(1),
                )?;
                lm_sum += ce as f64;
            }
            accum_cnt += 1;
            if accum_cnt == grad_accum || i + 1 == n {
                step_num += 1;
                let frac = (step_num as f32 / total_steps.max(1) as f32).clamp(0.0, 1.0);
                let cur_lr = lr * (0.1 + 0.9 * 0.5 * (1.0 + (std::f32::consts::PI * frac).cos()));
                let gnorm = trainer.step_adamw(cur_lr, 0.01, 1.0)?;
                gnorm_sum += gnorm as f64;
                opt_steps += 1;
                trainer.zero_grads()?;
                accum_cnt = 0;
            }
        }
        println!(
            "  epoch {}/{epochs}: align_cos_loss={:.4} lm_ce={:.4} gnorm={:.3} elapsed={:.1}s",
            ep + 1,
            align_sum / n as f64,
            lm_sum / n as f64,
            gnorm_sum / opt_steps.max(1) as f64,
            t_ep.elapsed().as_secs_f64()
        );
    }
    if let Some(parent) = out_path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("mkdir {}: {e}", parent.display()))?;
    }
    trainer.save_gguf(out_path)?;
    println!(
        "  saved sparse module -> {} ({:.2} MB, Core layers {LANG_EARLY_END}..{CORE_END} EXCLUDED)",
        out_path.display(),
        fs::metadata(out_path).map(|m| m.len() as f64 / 1e6).unwrap_or(0.0)
    );
    Ok(())
}

fn load_eval_pairs(
    tok: &Tokenizer,
    guards: &[String],
    guard_ids: &HashSet<i32>,
    path: &str,
) -> Result<Vec<(Vec<i32>, usize, usize, Vec<i32>, usize, usize)>, String> {
    let raw_ev = fs::read_to_string(path).map_err(|e| format!("read {path}: {e}"))?;
    raw_ev
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| {
            let r: EvalPair = serde_json::from_str(l).map_err(|e| format!("parse eval {path}: {e}"))?;
            let (ei, es, ee) = encode_q(tok, guards, guard_ids, &r.en)?;
            let (zi, zs, ze) = encode_q(tok, guards, guard_ids, &r.zh)?;
            Ok((ei, es, ee, zi, zs, ze))
        })
        .collect::<Result<Vec<_>, String>>()
}

fn load_lm_samples(
    tok: &Tokenizer,
    guards: &[String],
    guard_ids: &HashSet<i32>,
    path: &str,
    max_seq: usize,
) -> Result<Vec<(Vec<i32>, Vec<i32>)>, String> {
    let raw = fs::read_to_string(path).map_err(|e| format!("read {path}: {e}"))?;
    let mut out = Vec::new();
    for line in raw.lines() {
        if line.trim().is_empty() {
            continue;
        }
        let r: LmPair = serde_json::from_str(line).map_err(|e| format!("parse lm {path}: {e}"))?;
        let (ids, labels) = encode_lm(tok, guards, guard_ids, &r.prompt, &r.answer, max_seq)?;
        if ids.len() <= max_seq && labels.iter().any(|&v| v >= 0) {
            out.push((ids, labels));
        }
    }
    Ok(out)
}

fn main() -> Result<(), String> {
    let args: Vec<String> = env::args().collect();
    let hf_dir = args
        .get(1)
        .map(String::as_str)
        .unwrap_or(r"D:\kimi\spark-bench\models\Spark-X2.6-4B-HF");
    let nonmath_train_path = args
        .get(2)
        .map(String::as_str)
        .unwrap_or(r"D:\kimi\spark-bench\train-data\bilingual-v7\nonmath_tech_train.jsonl");
    let math_train_path = r"D:\kimi\spark-bench\train-data\bilingual-v6\gsm8k_pair_train.jsonl";
    let eval_math_path = r"D:\kimi\spark-bench\train-data\bilingual-v6\mgsm_pair_eval_80.jsonl";
    let eval_nm_path = r"D:\kimi\spark-bench\train-data\bilingual-v7\nonmath_tech_eval.jsonl";
    let zh_lm_path = r"D:\kimi\spark-bench\train-data\bilingual-v7\zh_lm_nonmath.jsonl";
    let en_lm_path = r"D:\kimi\spark-bench\train-data\bilingual-v7\en_lm_nonmath.jsonl";
    let out_dir = args
        .get(3)
        .map(String::as_str)
        .unwrap_or(r"D:\kimi\spark-bench\models\loras\modular");
    let n_math: usize = args.get(4).and_then(|s| s.parse().ok()).unwrap_or(30);
    let epochs: usize = args.get(5).and_then(|s| s.parse().ok()).unwrap_or(2);
    let lr: f32 = args.get(6).and_then(|s| s.parse().ok()).unwrap_or(1e-4);
    let w_lm: f32 = args.get(7).and_then(|s| s.parse().ok()).unwrap_or(0.35);
    let max_seq: usize = 384;

    let tok_path = Path::new(hf_dir).join("tokenizer.json");
    let tok = Tokenizer::from_file(&tok_path).map_err(|e| format!("tokenizer load: {e}"))?;
    let (guards, guard_ids) = build_guards(&tok);

    let mut pairs = Vec::new();
    let mut nonmath_cnt = 0usize;
    for line in fs::read_to_string(nonmath_train_path).map_err(|e| format!("read {nonmath_train_path}: {e}"))?.lines() {
        if line.trim().is_empty() {
            continue;
        }
        let r: TrainPair = serde_json::from_str(line).map_err(|e| format!("parse nonmath train: {e}"))?;
        let (en_ids, en_s, en_e) = encode_q(&tok, &guards, &guard_ids, &r.en_q)?;
        let (zh_ids, zh_s, zh_e) = encode_q(&tok, &guards, &guard_ids, &r.zh_q)?;
        if en_ids.len() > max_seq || zh_ids.len() > max_seq || en_ids.len() < 8 || zh_ids.len() < 8 {
            continue;
        }
        pairs.push(EncPair { en_ids, en_s, en_e, zh_ids, zh_s, zh_e });
        nonmath_cnt += 1;
    }
    let mut math_cnt = 0usize;
    for line in fs::read_to_string(math_train_path).map_err(|e| format!("read {math_train_path}: {e}"))?.lines() {
        if math_cnt >= n_math || line.trim().is_empty() {
            continue;
        }
        let r: TrainPair = serde_json::from_str(line).map_err(|e| format!("parse math train: {e}"))?;
        let (en_ids, en_s, en_e) = encode_q(&tok, &guards, &guard_ids, &r.en_q)?;
        let (zh_ids, zh_s, zh_e) = encode_q(&tok, &guards, &guard_ids, &r.zh_q)?;
        if en_ids.len() > max_seq || zh_ids.len() > max_seq || en_ids.len() < 8 || zh_ids.len() < 8 {
            continue;
        }
        pairs.push(EncPair { en_ids, en_s, en_e, zh_ids, zh_s, zh_e });
        math_cnt += 1;
    }
    let eval_math = load_eval_pairs(&tok, &guards, &guard_ids, eval_math_path)?;
    let eval_nm = load_eval_pairs(&tok, &guards, &guard_ids, eval_nm_path)?;
    let zh_lm = load_lm_samples(&tok, &guards, &guard_ids, zh_lm_path, max_seq)?;
    let en_lm = load_lm_samples(&tok, &guards, &guard_ids, en_lm_path, max_seq)?;
    println!(
        "Loaded {} train pairs (nonmath={nonmath_cnt}, math={math_cnt}) | zh_lm={} en_lm={} | eval_nm={} eval_math={} (max_seq={max_seq}, lr={lr:.1e}, w_lm={w_lm})",
        pairs.len(), zh_lm.len(), en_lm.len(), eval_nm.len(), eval_math.len()
    );

    let cfg = LoraTrainConfig {
        rank: 16,
        alpha: 32.0,
        dropout: 0.05,
        max_seq_len: max_seq,
        seed: 20261226,
    };
    let t0 = Instant::now();
    let mut trainer = SparkLoraTrainer::new(hf_dir, cfg)?;
    let init_snap = trainer.snapshot_loras_cpu()?;
    println!("Loaded BF16 trainer in {:.1}s", t0.elapsed().as_secs_f64());

    let t_a = Instant::now();
    let mut anchors = Vec::with_capacity(pairs.len());
    for p in &pairs {
        let (eil, eip, eol, eop) = trainer.forward_boundary_states(&p.en_ids, p.en_s, p.en_e, LANG_EARLY_END, CORE_END, false)?;
        let (zil, zip, zol, zop) = trainer.forward_boundary_states(&p.zh_ids, p.zh_s, p.zh_e, LANG_EARLY_END, CORE_END, false)?;
        anchors.push(AnchorSet {
            in_last: mean_pair(&eil, &zil),
            in_pool: mean_pair(&eip, &zip),
            out_last: mean_pair(&eol, &zol),
            out_pool: mean_pair(&eop, &zop),
        });
    }
    println!("Computed {} symmetric Core midpoint anchors in {:.1}s", anchors.len(), t_a.elapsed().as_secs_f64());

    let mut b_nm_in_e = Vec::new();
    let mut b_nm_in_z = Vec::new();
    let mut b_nm_out_e = Vec::new();
    let mut b_nm_out_z = Vec::new();
    for (ei, es, ee, zi, zs, ze) in &eval_nm {
        let (eil, _, eol, _) = trainer.forward_boundary_states(ei, *es, *ee, LANG_EARLY_END, CORE_END, false)?;
        let (zil, _, zol, _) = trainer.forward_boundary_states(zi, *zs, *ze, LANG_EARLY_END, CORE_END, false)?;
        b_nm_in_e.push(eil); b_nm_in_z.push(zil); b_nm_out_e.push(eol); b_nm_out_z.push(zol);
    }
    println!("\n=== HELD-OUT nonmath_tech_eval BEFORE ===");
    report_metrics("z_in  L11", &b_nm_in_e, &b_nm_in_z);
    report_metrics("z_out L19", &b_nm_out_e, &b_nm_out_z);

    let mut b_in_en = Vec::new();
    let mut b_in_zh = Vec::new();
    let mut b_out_en = Vec::new();
    let mut b_out_zh = Vec::new();
    for (ei, es, ee, zi, zs, ze) in &eval_math {
        let (eil, _, eol, _) = trainer.forward_boundary_states(ei, *es, *ee, LANG_EARLY_END, CORE_END, false)?;
        let (zil, _, zol, _) = trainer.forward_boundary_states(zi, *zs, *ze, LANG_EARLY_END, CORE_END, false)?;
        b_in_en.push(eil); b_in_zh.push(zil); b_out_en.push(eol); b_out_zh.push(zol);
    }
    println!("\n=== HELD-OUT mgsm_pair_eval_80 BEFORE ===");
    report_metrics("z_in  L11", &b_in_en, &b_in_zh);
    report_metrics("z_out L19", &b_out_en, &b_out_zh);

    let out_zh = Path::new(out_dir).join("lang_zh.gguf");
    let out_en = Path::new(out_dir).join("lang_en.gguf");

    trainer.restore_loras_cpu(&init_snap)?;
    trainer.reset_optimizer()?;
    train_one_language(&mut trainer, "zh", &pairs, &anchors, &zh_lm, epochs, 8, lr, w_lm, &out_zh)?;
    let mut a_nm_in_z = Vec::new();
    let mut a_nm_out_z = Vec::new();
    for (_, _, _, zi, zs, ze) in &eval_nm {
        let (zil, _, zol, _) = trainer.forward_boundary_states(zi, *zs, *ze, LANG_EARLY_END, CORE_END, true)?;
        a_nm_in_z.push(zil); a_nm_out_z.push(zol);
    }
    let mut a_in_zh = Vec::new();
    let mut a_out_zh = Vec::new();
    for (_, _, _, zi, zs, ze) in &eval_math {
        let (zil, _, zol, _) = trainer.forward_boundary_states(zi, *zs, *ze, LANG_EARLY_END, CORE_END, true)?;
        a_in_zh.push(zil); a_out_zh.push(zol);
    }

    trainer.restore_loras_cpu(&init_snap)?;
    trainer.reset_optimizer()?;
    train_one_language(&mut trainer, "en", &pairs, &anchors, &en_lm, epochs, 8, lr, w_lm, &out_en)?;
    let mut a_nm_in_e = Vec::new();
    let mut a_nm_out_e = Vec::new();
    for (ei, es, ee, _, _, _) in &eval_nm {
        let (eil, _, eol, _) = trainer.forward_boundary_states(ei, *es, *ee, LANG_EARLY_END, CORE_END, true)?;
        a_nm_in_e.push(eil); a_nm_out_e.push(eol);
    }
    let mut a_in_en = Vec::new();
    let mut a_out_en = Vec::new();
    for (ei, es, ee, _, _, _) in &eval_math {
        let (eil, _, eol, _) = trainer.forward_boundary_states(ei, *es, *ee, LANG_EARLY_END, CORE_END, true)?;
        a_in_en.push(eil); a_out_en.push(eol);
    }

    println!("\n=== HELD-OUT nonmath_tech_eval AFTER (lang_en vs lang_zh on FROZEN Core) ===");
    report_metrics("z_in  L11", &a_nm_in_e, &a_nm_in_z);
    report_metrics("z_out L19", &a_nm_out_e, &a_nm_out_z);
    println!("\n=== HELD-OUT mgsm_pair_eval_80 AFTER (lang_en vs lang_zh on FROZEN Core) ===");
    report_metrics("z_in  L11", &a_in_en, &a_in_zh);
    report_metrics("z_out L19", &a_out_en, &a_out_zh);
    Ok(())
}
