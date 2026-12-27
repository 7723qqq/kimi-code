use std::env;
use std::fs;
use std::path::Path;
use std::time::Instant;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use spark_cuda::train::{GuidedLossOptions, KlMode, LoraTrainConfig, SparkLoraTrainer};
use tokenizers::Tokenizer;

const BOS: &str = "<｜start▁of▁sentence｜>";
const EOS: &str = "<｜end▁of▁sentence｜>";

#[derive(Deserialize)]
struct ToolCallFn {
    name: String,
    #[serde(default)]
    arguments: Value,
}

#[derive(Deserialize)]
struct ToolCallItem {
    function: ToolCallFn,
}

#[derive(Deserialize)]
struct Msg {
    role: String,
    #[serde(default)]
    content: Option<String>,
    #[serde(default)]
    reasoning_content: Option<String>,
    #[serde(default)]
    tool_calls: Option<Vec<ToolCallItem>>,
    #[serde(default)]
    train: Option<bool>,
    #[serde(default)]
    weight: Option<f32>,
    #[serde(default)]
    suppress_token_ids: Option<Vec<i32>>,
    #[serde(default)]
    suppress_after_think: Option<Vec<String>>,
}

#[derive(Deserialize)]
struct Sample {
    #[serde(default)]
    messages: Vec<Msg>,
    #[serde(default)]
    prompt: Option<String>,
    #[serde(default)]
    response: Option<String>,
    #[serde(default)]
    tools: Option<Vec<Value>>,
    #[serde(default)]
    weight: Option<f32>,
}

#[derive(Deserialize)]
struct DpoPairRaw {
    #[serde(default)]
    prompt: Option<String>,
    #[serde(default)]
    chosen: Option<String>,
    #[serde(default)]
    rejected: Option<String>,
    #[serde(default)]
    chosen_messages: Option<Vec<Msg>>,
    #[serde(default)]
    rejected_messages: Option<Vec<Msg>>,
    #[serde(default)]
    tools: Option<Vec<Value>>,
    #[serde(default)]
    weight: Option<f32>,
}

struct EncodedSample {
    ids: Vec<i32>,
    labels: Vec<i32>,
    row_weights: Vec<f32>,
    forbidden_ids: Vec<Vec<i32>>,
    is_replay: bool,
}

struct EncodedDpoPair {
    chosen_ids: Vec<i32>,
    chosen_labels: Vec<i32>,
    rejected_ids: Vec<i32>,
    rejected_labels: Vec<i32>,
    weight: f32,
}

#[derive(Serialize)]
struct EpochRow {
    epoch: usize,
    train_loss: f32,
    train_ce: f32,
    train_kl: f32,
    train_ul: f32,
    val_loss: f32,
    val_kl: f32,
    val_ul: f32,
    lr: f32,
    gnorm_avg: f32,
    elapsed_s: f32,
}

#[derive(Serialize)]
struct DpoEpochRow {
    epoch: usize,
    train_total: f32,
    train_dpo: f32,
    train_nll: f32,
    train_margin: f32,
    train_acc: f32,
    val_total: f32,
    val_dpo: f32,
    val_nll: f32,
    val_margin: f32,
    val_acc: f32,
    lr: f32,
    gnorm_avg: f32,
    elapsed_s: f32,
}

#[derive(Serialize)]
struct TrainMeta {
    engine: String,
    mode: String,
    model_dir: String,
    data_dir: String,
    init_lora: Option<String>,
    train_samples: usize,
    replay_samples: usize,
    val_samples: usize,
    epochs: usize,
    lr: f32,
    rank: usize,
    alpha: f32,
    dropout: f32,
    grad_accum: usize,
    max_seq_len: usize,
    enable_thinking: bool,
    thinking_effort: String,
    kl_mode: String,
    kl_beta: f32,
    replay_kl_beta: f32,
    ul_weight: f32,
    dpo_beta: f32,
    rpo_alpha: f32,
    dpo_length_norm: bool,
    val_loss_before: f32,
    val_loss_best: f32,
    elapsed_s: f32,
    history: Vec<EpochRow>,
    dpo_history: Vec<DpoEpochRow>,
}

fn unwrap_tool_fn(tool: &Value) -> &Value {
    if tool.get("type").and_then(|v| v.as_str()) == Some("function")
        && let Some(inner) = tool.get("function")
    {
        return inner;
    }
    tool
}

fn render_system(
    system_content: &str,
    tools: &[Value],
    enable_thinking: bool,
    thinking_effort: &str,
) -> String {
    let reasoning = if enable_thinking {
        format!(
            "\n`thinking_effort` guides on how much to think in your thinking channel (not including the response channel), supported values include `low` and `high`.\nNow the system is invoked with `thinking_effort={thinking_effort}`."
        )
    } else {
        String::new()
    };
    let mut out = format!("{BOS}<|System|>\nyou are a helpful assistant.{reasoning}");
    if !tools.is_empty() {
        let tool_lines = tools
            .iter()
            .map(|t| serde_json::to_string(unwrap_tool_fn(t)).unwrap_or_default())
            .collect::<Vec<_>>()
            .join("\n");
        out.push_str(&format!(
            "\n\n## Tools\nYou have access to the following functions:\n<tools>\n{tool_lines}\n</tools>"
        ));
    }
    if !system_content.is_empty() {
        out.push_str(&format!("\n\n{system_content}"));
    }
    out.push_str(EOS);
    out
}

fn render_assistant_segments(msg: &Msg, enable_thinking: bool) -> (String, String, String) {
    let think = msg.reasoning_content.as_deref().unwrap_or("").trim();
    let content = msg.content.as_deref().unwrap_or("");
    let (prefix, think_part) = if enable_thinking {
        if !think.is_empty() {
            (format!("{BOS}<|Bot|><think>"), format!("{think}</think>"))
        } else {
            (format!("{BOS}<|Bot|><think>"), "</think>".to_string())
        }
    } else {
        (format!("{BOS}<|Bot|></think>"), String::new())
    };
    let mut response_parts = Vec::new();
    if !content.is_empty() {
        response_parts.push(content.to_string());
    }
    if let Some(tcs) = &msg.tool_calls {
        for tc in tcs {
            let mut inner = String::new();
            if let Value::Object(map) = &tc.function.arguments {
                for (k, v) in map {
                    let vs = match v {
                        Value::String(s) => s.clone(),
                        other => serde_json::to_string(other).unwrap_or_default(),
                    };
                    inner.push_str(&format!("<arg_key>{k}</arg_key><arg_value>{vs}</arg_value>"));
                }
            }
            response_parts.push(format!("<tool_call>{}{inner}</tool_call>", tc.function.name));
        }
    }
    response_parts.push(EOS.to_string());
    (prefix, think_part, response_parts.concat())
}

fn resolve_suppress_ids(
    tok: &Tokenizer,
    ids_opt: Option<&[i32]>,
    prefixes_opt: Option<&[String]>,
    global_prefixes: &[String],
) -> Vec<i32> {
    let mut out = Vec::new();
    if let Some(ids) = ids_opt {
        for &id in ids {
            if id >= 0 && !out.contains(&id) {
                out.push(id);
            }
        }
    }
    for list in [prefixes_opt.unwrap_or(&[]), global_prefixes] {
        for s in list {
            if s.is_empty() {
                continue;
            }
            if let Ok(enc) = tok.encode(s.as_str(), false)
                && let Some(&first) = enc.get_ids().first()
            {
                let fid = first as i32;
                if !out.contains(&fid) {
                    out.push(fid);
                }
            }
        }
    }
    out
}

fn append_text(
    tok: &Tokenizer,
    text: &str,
    train: bool,
    weight: f32,
    first_tok_forb: Option<&[i32]>,
    full_ids: &mut Vec<i32>,
    labels: &mut Vec<i32>,
    row_weights: &mut Vec<f32>,
    forbidden_ids: &mut Vec<Vec<i32>>,
) -> Result<(), String> {
    if text.is_empty() {
        return Ok(());
    }
    let enc = tok.encode(text, false).map_err(|e| format!("tokenize failed: {e}"))?;
    for (idx, &id) in enc.get_ids().iter().enumerate() {
        full_ids.push(id as i32);
        labels.push(if train { id as i32 } else { -100 });
        row_weights.push(if train { weight } else { 0.0 });
        if train && idx == 0 && let Some(forb) = first_tok_forb {
            forbidden_ids.push(forb.to_vec());
        } else {
            forbidden_ids.push(Vec::new());
        }
    }
    Ok(())
}

fn encode_messages(
    tok: &Tokenizer,
    msgs: &[Msg],
    tools: &[Value],
    sample_weight: f32,
    global_ul_prefixes: &[String],
    enable_thinking: bool,
    thinking_effort: &str,
    max_seq_len: usize,
    is_replay: bool,
) -> Result<Option<EncodedSample>, String> {
    if msgs.is_empty() || msgs[0].role != "system" {
        return Ok(None);
    }
    let mut full_ids: Vec<i32> = Vec::new();
    let mut labels: Vec<i32> = Vec::new();
    let mut row_weights: Vec<f32> = Vec::new();
    let mut forbidden_ids: Vec<Vec<i32>> = Vec::new();
    append_text(
        tok,
        &render_system(
            msgs[0].content.as_deref().unwrap_or(""),
            tools,
            enable_thinking,
            thinking_effort,
        ),
        false,
        0.0,
        None,
        &mut full_ids,
        &mut labels,
        &mut row_weights,
        &mut forbidden_ids,
    )?;
    let mut i = 1usize;
    while i < msgs.len() {
        let m = &msgs[i];
        match m.role.as_str() {
            "user" => {
                append_text(
                    tok,
                    &format!("{BOS}<|User|>{}{EOS}", m.content.as_deref().unwrap_or("")),
                    false,
                    0.0,
                    None,
                    &mut full_ids,
                    &mut labels,
                    &mut row_weights,
                    &mut forbidden_ids,
                )?;
                i += 1;
            }
            "assistant" => {
                let should_train = m.train.unwrap_or(true);
                let w = sample_weight * m.weight.unwrap_or(1.0);
                let forb = resolve_suppress_ids(
                    tok,
                    m.suppress_token_ids.as_deref(),
                    m.suppress_after_think.as_deref(),
                    if is_replay { &[] } else { global_ul_prefixes },
                );
                let (prefix, think_part, resp_part) = render_assistant_segments(m, enable_thinking);
                append_text(tok, &prefix, false, 0.0, None, &mut full_ids, &mut labels, &mut row_weights, &mut forbidden_ids)?;
                append_text(tok, &think_part, should_train, w, None, &mut full_ids, &mut labels, &mut row_weights, &mut forbidden_ids)?;
                append_text(
                    tok,
                    &resp_part,
                    should_train,
                    w,
                    if forb.is_empty() { None } else { Some(&forb) },
                    &mut full_ids,
                    &mut labels,
                    &mut row_weights,
                    &mut forbidden_ids,
                )?;
                i += 1;
            }
            "tool" => {
                let mut buf = format!("{BOS}<|Tool|>");
                while i < msgs.len() && msgs[i].role == "tool" {
                    buf.push_str(&format!(
                        "<tool_response>{}</tool_response>",
                        msgs[i].content.as_deref().unwrap_or("")
                    ));
                    i += 1;
                }
                buf.push_str(EOS);
                append_text(tok, &buf, false, 0.0, None, &mut full_ids, &mut labels, &mut row_weights, &mut forbidden_ids)?;
            }
            _ => {
                i += 1;
            }
        }
    }
    if full_ids.len() > max_seq_len || !labels.iter().any(|&x| x >= 0) {
        return Ok(None);
    }
    Ok(Some(EncodedSample {
        ids: full_ids,
        labels,
        row_weights,
        forbidden_ids,
        is_replay,
    }))
}

fn encode_prompt_response(
    tok: &Tokenizer,
    prompt: &str,
    response: &str,
    weight: f32,
    global_ul_prefixes: &[String],
    max_seq_len: usize,
    is_replay: bool,
) -> Result<Option<EncodedSample>, String> {
    let mut full_ids = Vec::new();
    let mut labels = Vec::new();
    let mut row_weights = Vec::new();
    let mut forbidden_ids = Vec::new();
    append_text(tok, prompt, false, 0.0, None, &mut full_ids, &mut labels, &mut row_weights, &mut forbidden_ids)?;
    let resp_with_eos = if response.ends_with(EOS) {
        response.to_string()
    } else {
        format!("{response}{EOS}")
    };
    let forb = resolve_suppress_ids(tok, None, None, if is_replay { &[] } else { global_ul_prefixes });
    append_text(
        tok,
        &resp_with_eos,
        true,
        weight,
        if forb.is_empty() { None } else { Some(&forb) },
        &mut full_ids,
        &mut labels,
        &mut row_weights,
        &mut forbidden_ids,
    )?;
    if full_ids.len() > max_seq_len || !labels.iter().any(|&x| x >= 0) {
        return Ok(None);
    }
    Ok(Some(EncodedSample {
        ids: full_ids,
        labels,
        row_weights,
        forbidden_ids,
        is_replay,
    }))
}

fn encode_sample(
    tok: &Tokenizer,
    sample: &Sample,
    default_tools: &[Value],
    global_ul_prefixes: &[String],
    enable_thinking: bool,
    thinking_effort: &str,
    max_seq_len: usize,
    is_replay: bool,
) -> Result<Option<EncodedSample>, String> {
    let w = sample.weight.unwrap_or(1.0);
    if !sample.messages.is_empty() {
        let tools = sample.tools.as_deref().unwrap_or(default_tools);
        return encode_messages(
            tok,
            &sample.messages,
            tools,
            w,
            global_ul_prefixes,
            enable_thinking,
            thinking_effort,
            max_seq_len,
            is_replay,
        );
    }
    if let (Some(p), Some(r)) = (&sample.prompt, &sample.response) {
        return encode_prompt_response(tok, p, r, w, global_ul_prefixes, max_seq_len, is_replay);
    }
    Ok(None)
}

fn encode_dpo_pair(
    tok: &Tokenizer,
    pair: &DpoPairRaw,
    default_tools: &[Value],
    enable_thinking: bool,
    thinking_effort: &str,
    max_seq_len: usize,
) -> Result<Option<EncodedDpoPair>, String> {
    let w = pair.weight.unwrap_or(1.0);
    let (c_opt, r_opt) = if let (Some(p), Some(c), Some(r)) = (&pair.prompt, &pair.chosen, &pair.rejected) {
        (
            encode_prompt_response(tok, p, c, 1.0, &[], max_seq_len, false)?,
            encode_prompt_response(tok, p, r, 1.0, &[], max_seq_len, false)?,
        )
    } else if let (Some(cm), Some(rm)) = (&pair.chosen_messages, &pair.rejected_messages) {
        let tools = pair.tools.as_deref().unwrap_or(default_tools);
        (
            encode_messages(tok, cm, tools, 1.0, &[], enable_thinking, thinking_effort, max_seq_len, false)?,
            encode_messages(tok, rm, tools, 1.0, &[], enable_thinking, thinking_effort, max_seq_len, false)?,
        )
    } else {
        return Ok(None);
    };
    let (Some(c), Some(r)) = (c_opt, r_opt) else {
        return Ok(None);
    };
    Ok(Some(EncodedDpoPair {
        chosen_ids: c.ids,
        chosen_labels: c.labels,
        rejected_ids: r.ids,
        rejected_labels: r.labels,
        weight: w,
    }))
}

fn load_jsonl<T: for<'de> Deserialize<'de>>(path: &Path) -> Result<Vec<T>, String> {
    let txt = fs::read_to_string(path).map_err(|e| format!("read {}: {e}", path.display()))?;
    let mut out = Vec::new();
    for line in txt.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let s: T = serde_json::from_str(trimmed).map_err(|e| format!("parse {}: {e}", path.display()))?;
        out.push(s);
    }
    Ok(out)
}

fn get_arg(args: &[String], flag: &str) -> Option<String> {
    args.windows(2).find(|w| w[0] == flag).map(|w| w[1].clone())
}

fn has_flag(args: &[String], flag: &str) -> bool {
    args.iter().any(|a| a == flag)
}

fn parse_kl_mode(raw: &str) -> Result<KlMode, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "none" | "" => Ok(KlMode::None),
        "forward" | "fwd" => Ok(KlMode::Forward),
        "reverse" | "rev" => Ok(KlMode::Reverse),
        other => Err(format!("invalid --kl-mode '{other}' (expected none|forward|reverse)")),
    }
}

fn main() -> Result<(), String> {
    let args: Vec<String> = env::args().collect();
    let model_dir = get_arg(&args, "--model-dir").ok_or("missing --model-dir")?;
    let data_dir = get_arg(&args, "--data-dir").unwrap_or_default();
    let out_gguf = get_arg(&args, "--out-gguf").ok_or("missing --out-gguf")?;
    let out_meta = get_arg(&args, "--out-meta");
    let init_lora = get_arg(&args, "--init-lora");
    let tok_path = get_arg(&args, "--tokenizer")
        .unwrap_or_else(|| format!("{model_dir}/tokenizer.json"));

    let mode = get_arg(&args, "--mode").unwrap_or_else(|| "sft".to_string()).to_ascii_lowercase();
    let rank: usize = get_arg(&args, "--rank").and_then(|v| v.parse().ok()).unwrap_or(16);
    let alpha: f32 = get_arg(&args, "--alpha").and_then(|v| v.parse().ok()).unwrap_or(32.0);
    let dropout: f32 = get_arg(&args, "--dropout").and_then(|v| v.parse().ok()).unwrap_or(0.05);
    let epochs: usize = get_arg(&args, "--epochs").and_then(|v| v.parse().ok()).unwrap_or(3);
    let lr: f32 = get_arg(&args, "--lr").and_then(|v| v.parse().ok()).unwrap_or(1.5e-4);
    let grad_accum: usize = get_arg(&args, "--grad-accum").and_then(|v| v.parse().ok()).unwrap_or(4);
    let max_seq_len: usize = get_arg(&args, "--max-seq-len").and_then(|v| v.parse().ok()).unwrap_or(5120);
    let wd: f32 = get_arg(&args, "--weight-decay").and_then(|v| v.parse().ok()).unwrap_or(0.01);
    let max_gnorm: f32 = get_arg(&args, "--max-grad-norm").and_then(|v| v.parse().ok()).unwrap_or(1.0);
    let seed: u64 = get_arg(&args, "--seed").and_then(|v| v.parse().ok()).unwrap_or(42);

    let enable_thinking = get_arg(&args, "--enable-thinking")
        .map(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
        .unwrap_or(true);
    let thinking_effort = get_arg(&args, "--thinking-effort").unwrap_or_else(|| "low".to_string());
    if thinking_effort != "low" && thinking_effort != "high" {
        return Err(format!("invalid --thinking-effort '{thinking_effort}' (expected low|high)"));
    }

    let kl_mode_str = get_arg(&args, "--kl-mode").unwrap_or_else(|| "none".to_string());
    let kl_mode = parse_kl_mode(&kl_mode_str)?;
    let kl_beta: f32 = get_arg(&args, "--kl-beta").and_then(|v| v.parse().ok()).unwrap_or(0.0);
    let replay_kl_beta: f32 = get_arg(&args, "--replay-kl-beta").and_then(|v| v.parse().ok()).unwrap_or(kl_beta);
    let ul_weight: f32 = get_arg(&args, "--ul-weight").and_then(|v| v.parse().ok()).unwrap_or(0.0);
    let ul_prefixes: Vec<String> = get_arg(&args, "--ul-after-think")
        .map(|s| s.split(',').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect())
        .unwrap_or_default();

    let replay_jsonl = get_arg(&args, "--replay-jsonl");
    let replay_ratio: f32 = get_arg(&args, "--replay-ratio").and_then(|v| v.parse().ok()).unwrap_or(0.0);
    let dpo_jsonl = get_arg(&args, "--dpo-jsonl");
    let dpo_beta: f32 = get_arg(&args, "--dpo-beta").and_then(|v| v.parse().ok()).unwrap_or(0.1);
    let rpo_alpha: f32 = get_arg(&args, "--rpo-alpha").and_then(|v| v.parse().ok()).unwrap_or(1.0);
    let dpo_length_norm = has_flag(&args, "--dpo-length-norm");
    let dpo_val_ratio: f32 = get_arg(&args, "--dpo-val-ratio").and_then(|v| v.parse().ok()).unwrap_or(0.1);

    let t0 = Instant::now();
    let tok = Tokenizer::from_file(&tok_path).map_err(|e| format!("load tokenizer: {e}"))?;
    let tools: Vec<Value> = if !data_dir.is_empty() && Path::new(&data_dir).join("tools.json").exists() {
        serde_json::from_str(&fs::read_to_string(Path::new(&data_dir).join("tools.json")).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?
    } else {
        Vec::new()
    };

    let mut rng_state = seed ^ 0xd1b54a32d192ed03u64;
    let mut next_u64 = || {
        rng_state = rng_state.wrapping_add(0x9e3779b97f4a7c15);
        let mut z = rng_state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        z ^ (z >> 31)
    };

    if mode == "dpo" {
        let dpo_path = dpo_jsonl
            .ok_or("missing --dpo-jsonl for --mode dpo")?;
        let raw_pairs: Vec<DpoPairRaw> = load_jsonl(Path::new(&dpo_path))?;
        let mut all_pairs = Vec::new();
        for rp in &raw_pairs {
            if let Some(ep) = encode_dpo_pair(&tok, rp, &tools, enable_thinking, &thinking_effort, max_seq_len)? {
                all_pairs.push(ep);
            }
        }
        if all_pairs.len() < 2 {
            return Err(format!("not enough DPO pairs after encoding: {}", all_pairs.len()));
        }
        for i in (1..all_pairs.len()).rev() {
            let j = (next_u64() as usize) % (i + 1);
            all_pairs.swap(i, j);
        }
        let n_val = ((all_pairs.len() as f32) * dpo_val_ratio).round().max(1.0) as usize;
        let val_pairs = all_pairs.split_off(all_pairs.len().saturating_sub(n_val));
        let train_pairs = all_pairs;
        let max_len = train_pairs
            .iter()
            .chain(val_pairs.iter())
            .map(|p| p.chosen_ids.len().max(p.rejected_ids.len()))
            .max()
            .unwrap_or(64);
        println!("encoded dpo train={} val={} max_len={max_len}", train_pairs.len(), val_pairs.len());

        let cfg = LoraTrainConfig {
            rank,
            alpha,
            dropout,
            max_seq_len: max_len.min(max_seq_len).max(64),
            seed,
        };
        let mut trainer = SparkLoraTrainer::new(&model_dir, cfg)?;
        if let Some(ref lp) = init_lora {
            trainer.load_lora_weights_from_gguf(lp)?;
            println!("loaded init_lora={lp}");
        }
        let eval_dpo = |tr: &SparkLoraTrainer| -> Result<(f32, f32, f32, f32, f32), String> {
            let (mut tot, mut dpo, mut nll, mut mrg, mut acc) = (0.0f64, 0.0f64, 0.0f64, 0.0f64, 0.0f64);
            for p in &val_pairs {
                let st = tr.step_rpo_pair(
                    &p.chosen_ids, &p.chosen_labels, &p.rejected_ids, &p.rejected_labels,
                    dpo_beta, rpo_alpha, dpo_length_norm, 0.0, false, 0, 0,
                )?;
                tot += st.total_loss as f64;
                dpo += st.dpo_loss as f64;
                nll += st.nll_loss as f64;
                mrg += st.margin as f64;
                if st.margin > 0.0 { acc += 1.0; }
            }
            let d = val_pairs.len().max(1) as f64;
            Ok(((tot / d) as f32, (dpo / d) as f32, (nll / d) as f32, (mrg / d) as f32, (acc / d) as f32))
        };
        let (val_before, _, _, mrg_before, acc_before) = eval_dpo(&trainer)?;
        println!("dpo val_before={val_before:.4} margin={mrg_before:.4} acc={acc_before:.3}");

        let total_steps = ((train_pairs.len() * epochs) + grad_accum - 1) / grad_accum;
        let warmup = (total_steps / 10).max(2);
        let lr_at = |step: usize| -> f32 {
            if step < warmup {
                lr * ((step + 1) as f32) / (warmup as f32)
            } else {
                let prog = ((step - warmup) as f32) / ((total_steps.saturating_sub(warmup)).max(1) as f32);
                let mult = (0.5f32 * (1.0f32 + (std::f32::consts::PI * prog).cos())).max(0.1);
                lr * mult
            }
        };

        let mut best_val = val_before;
        let mut best_snap = trainer.snapshot_loras_cpu()?;
        let mut dpo_history = Vec::new();
        let mut opt_step = 0usize;
        for ep in 1..=epochs {
            let tep = Instant::now();
            let mut order: Vec<usize> = (0..train_pairs.len()).collect();
            for i in (1..order.len()).rev() {
                let j = (next_u64() as usize) % (i + 1);
                order.swap(i, j);
            }
            trainer.zero_grads()?;
            let (mut tot, mut dpo, mut nll, mut mrg, mut acc) = (0.0f64, 0.0f64, 0.0f64, 0.0f64, 0.0f64);
            let (mut gn_sum, mut gn_cnt) = (0.0f64, 0usize);
            let mut cur_lr = lr;
            for (step_i, &idx) in order.iter().enumerate() {
                let p = &train_pairs[idx];
                let sw = next_u64();
                let sl = next_u64();
                let st = trainer.step_rpo_pair(
                    &p.chosen_ids, &p.chosen_labels, &p.rejected_ids, &p.rejected_labels,
                    dpo_beta, rpo_alpha, dpo_length_norm, p.weight / (grad_accum as f32), true, sw, sl,
                )?;
                tot += st.total_loss as f64;
                dpo += st.dpo_loss as f64;
                nll += st.nll_loss as f64;
                mrg += st.margin as f64;
                if st.margin > 0.0 { acc += 1.0; }
                if (step_i + 1) % grad_accum == 0 || step_i + 1 == order.len() {
                    cur_lr = lr_at(opt_step);
                    let gn = trainer.step_adamw(cur_lr, wd, max_gnorm)?;
                    gn_sum += gn as f64;
                    gn_cnt += 1;
                    opt_step += 1;
                }
            }
            let (vt, vd, vn, vm, va) = eval_dpo(&trainer)?;
            let td = order.len().max(1) as f64;
            let row = DpoEpochRow {
                epoch: ep,
                train_total: (tot / td) as f32,
                train_dpo: (dpo / td) as f32,
                train_nll: (nll / td) as f32,
                train_margin: (mrg / td) as f32,
                train_acc: (acc / td) as f32,
                val_total: vt,
                val_dpo: vd,
                val_nll: vn,
                val_margin: vm,
                val_acc: va,
                lr: cur_lr,
                gnorm_avg: (gn_sum / (gn_cnt.max(1) as f64)) as f32,
                elapsed_s: tep.elapsed().as_secs_f32(),
            };
            println!("dpo epoch {ep}/{epochs}: {}", serde_json::to_string(&row).unwrap_or_default());
            if vt <= best_val {
                best_val = vt;
                best_snap = trainer.snapshot_loras_cpu()?;
            }
            dpo_history.push(row);
        }
        trainer.restore_loras_cpu(&best_snap)?;
        trainer.save_gguf(&out_gguf)?;
        let meta = TrainMeta {
            engine: "rust/spark-cuda".to_string(),
            mode,
            model_dir,
            data_dir: dpo_path,
            init_lora,
            train_samples: train_pairs.len(),
            replay_samples: 0,
            val_samples: val_pairs.len(),
            epochs,
            lr,
            rank,
            alpha,
            dropout,
            grad_accum,
            max_seq_len: cfg.max_seq_len,
            enable_thinking,
            thinking_effort,
            kl_mode: kl_mode_str,
            kl_beta,
            replay_kl_beta,
            ul_weight,
            dpo_beta,
            rpo_alpha,
            dpo_length_norm,
            val_loss_before: val_before,
            val_loss_best: best_val,
            elapsed_s: t0.elapsed().as_secs_f32(),
            history: Vec::new(),
            dpo_history,
        };
        if let Some(mp) = out_meta {
            if let Some(parent) = Path::new(&mp).parent() {
                fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            fs::write(&mp, serde_json::to_string_pretty(&meta).map_err(|e| e.to_string())?)
                .map_err(|e| e.to_string())?;
        }
        println!("SAVED_GGUF {out_gguf}");
        println!("META {}", serde_json::to_string_pretty(&meta).unwrap_or_default());
        return Ok(());
    }

    if mode != "sft" {
        return Err(format!("invalid --mode '{mode}' (expected sft|dpo)"));
    }
    if data_dir.is_empty() {
        return Err("missing --data-dir for --mode sft".to_string());
    }

    let dp = Path::new(&data_dir);
    let train_raw: Vec<Sample> = load_jsonl(&dp.join("train.jsonl"))?;
    let val_raw: Vec<Sample> = load_jsonl(&dp.join("val.jsonl"))?;

    let mut train_ds = Vec::new();
    for s in &train_raw {
        if let Some(e) = encode_sample(&tok, s, &tools, &ul_prefixes, enable_thinking, &thinking_effort, max_seq_len, false)? {
            train_ds.push(e);
        }
    }
    let mut val_ds = Vec::new();
    for s in &val_raw {
        if let Some(e) = encode_sample(&tok, s, &tools, &ul_prefixes, enable_thinking, &thinking_effort, max_seq_len, false)? {
            val_ds.push(e);
        }
    }
    let mut replay_ds = Vec::new();
    if let Some(ref rp) = replay_jsonl {
        let raw_replay: Vec<Sample> = load_jsonl(Path::new(rp))?;
        for s in &raw_replay {
            if let Some(e) = encode_sample(&tok, s, &[], &[], enable_thinking, &thinking_effort, max_seq_len, true)? {
                replay_ds.push(e);
            }
        }
    }
    if train_ds.is_empty() || val_ds.is_empty() {
        return Err(format!("empty dataset after encoding: train={} val={}", train_ds.len(), val_ds.len()));
    }
    let avg_len = train_ds.iter().map(|x| x.ids.len()).sum::<usize>() / train_ds.len();
    let max_len = train_ds
        .iter()
        .chain(val_ds.iter())
        .chain(replay_ds.iter())
        .map(|x| x.ids.len())
        .max()
        .unwrap_or(0);
    println!(
        "encoded train={}/{} replay={} val={}/{} avg_len={avg_len} max_len={max_len}",
        train_ds.len(), train_raw.len(), replay_ds.len(), val_ds.len(), val_raw.len()
    );

    let cfg = LoraTrainConfig {
        rank,
        alpha,
        dropout,
        max_seq_len: max_len.min(max_seq_len).max(64),
        seed,
    };
    let mut trainer = SparkLoraTrainer::new(&model_dir, cfg)?;
    if let Some(ref lp) = init_lora {
        trainer.load_lora_weights_from_gguf(lp)?;
        println!("loaded init_lora={lp}");
    }
    let (free_b, total_b) = trainer.ctx.mem_info()?;
    println!(
        "trainer ready: trainable={} params, vram_used={:.2}/{:.2} GiB",
        trainer.num_trainable_params(),
        ((total_b - free_b) as f64) / (1024.0 * 1024.0 * 1024.0),
        (total_b as f64) / (1024.0 * 1024.0 * 1024.0),
    );

    let include_kl_eval = kl_mode != KlMode::None && (kl_beta > 0.0 || replay_kl_beta > 0.0);
    let eval_fn = |tr: &SparkLoraTrainer| -> Result<(f32, f32, f32), String> {
        let mut ce_num = 0.0f64;
        let mut kl_num = 0.0f64;
        let mut ul_num = 0.0f64;
        let mut den = 0usize;
        let opts = GuidedLossOptions {
            kl_mode,
            kl_beta: 0.0,
            ul_weight: 0.0,
            normalize_by_weight: true,
            include_kl_in_eval: include_kl_eval,
        };
        for s in &val_ds {
            let st = tr.forward_backward_guided(
                &s.ids,
                &s.labels,
                Some(&s.row_weights),
                Some(&s.forbidden_ids),
                0.0,
                false,
                0,
                opts,
            )?;
            if st.n_valid > 0 {
                ce_num += (st.ce_loss as f64) * (st.n_valid as f64);
                kl_num += (st.kl_loss as f64) * (st.n_valid as f64);
                ul_num += (st.ul_loss as f64) * (st.n_valid as f64);
                den += st.n_valid;
            }
        }
        let d = den.max(1) as f64;
        Ok(((ce_num / d) as f32, (kl_num / d) as f32, (ul_num / d) as f32))
    };

    let (val_before, val_kl_before, val_ul_before) = eval_fn(&trainer)?;
    println!("val_loss_before={val_before:.4} val_kl_before={val_kl_before:.4} val_ul_before={val_ul_before:.4}");

    let replay_per_epoch = if !replay_ds.is_empty() && replay_ratio > 0.0 {
        ((train_ds.len() as f32) * replay_ratio / (1.0 - replay_ratio).max(0.05)).round() as usize
    } else {
        0
    };
    let epoch_len = train_ds.len() + replay_per_epoch;
    let total_steps = ((epoch_len * epochs) + grad_accum - 1) / grad_accum;
    let warmup = (total_steps / 10).max(2);
    let lr_at = |step: usize| -> f32 {
        if step < warmup {
            lr * ((step + 1) as f32) / (warmup as f32)
        } else {
            let prog = ((step - warmup) as f32) / ((total_steps.saturating_sub(warmup)).max(1) as f32);
            let mult = (0.5f32 * (1.0f32 + (std::f32::consts::PI * prog).cos())).max(0.1);
            lr * mult
        }
    };

    let mut best_val = val_before;
    let mut best_snap = trainer.snapshot_loras_cpu()?;
    let mut history = Vec::new();
    let mut opt_step = 0usize;

    for ep in 1..=epochs {
        let tep = Instant::now();
        let mut order: Vec<(bool, usize)> = (0..train_ds.len()).map(|i| (false, i)).collect();
        if replay_per_epoch > 0 {
            let mut r_idx: Vec<usize> = (0..replay_ds.len()).collect();
            for i in (1..r_idx.len()).rev() {
                let j = (next_u64() as usize) % (i + 1);
                r_idx.swap(i, j);
            }
            for k in 0..replay_per_epoch {
                order.push((true, r_idx[k % r_idx.len()]));
            }
        }
        for i in (1..order.len()).rev() {
            let j = (next_u64() as usize) % (i + 1);
            order.swap(i, j);
        }
        trainer.zero_grads()?;
        let (mut ep_tot, mut ep_ce, mut ep_kl, mut ep_ul) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
        let mut ep_cnt = 0usize;
        let mut gn_sum = 0.0f64;
        let mut gn_cnt = 0usize;
        let mut cur_lr = lr;

        for (step_i, &(is_rep, idx)) in order.iter().enumerate() {
            let s = if is_rep { &replay_ds[idx] } else { &train_ds[idx] };
            let sample_seed = next_u64();
            let opts = GuidedLossOptions {
                kl_mode,
                kl_beta: if s.is_replay { replay_kl_beta } else { kl_beta },
                ul_weight: if s.is_replay { 0.0 } else { ul_weight },
                normalize_by_weight: true,
                include_kl_in_eval: false,
            };
            let st = trainer.forward_backward_guided(
                &s.ids,
                &s.labels,
                Some(&s.row_weights),
                Some(&s.forbidden_ids),
                1.0 / (grad_accum as f32),
                true,
                sample_seed,
                opts,
            )?;
            if st.n_valid > 0 {
                ep_tot += st.total_loss as f64;
                ep_ce += st.ce_loss as f64;
                ep_kl += st.kl_loss as f64;
                ep_ul += st.ul_loss as f64;
                ep_cnt += 1;
            }
            if (step_i + 1) % grad_accum == 0 || step_i + 1 == order.len() {
                cur_lr = lr_at(opt_step);
                let gn = trainer.step_adamw(cur_lr, wd, max_gnorm)?;
                gn_sum += gn as f64;
                gn_cnt += 1;
                opt_step += 1;
            }
            if step_i == 0 || (step_i + 1) % 10 == 0 || step_i + 1 == order.len() {
                let (fb, tb) = trainer.ctx.mem_info()?;
                println!(
                    "  ep={ep} {}/{} rep={} len={} tot={:.4} ce={:.4} kl={:.4} ul={:.4} vram={:.2}/{:.2}GiB",
                    step_i + 1,
                    order.len(),
                    if is_rep { 1 } else { 0 },
                    s.ids.len(),
                    st.total_loss,
                    st.ce_loss,
                    st.kl_loss,
                    st.ul_loss,
                    ((tb - fb) as f64) / (1024.0 * 1024.0 * 1024.0),
                    (tb as f64) / (1024.0 * 1024.0 * 1024.0),
                );
            }
        }
        let (val_after, val_kl, val_ul) = eval_fn(&trainer)?;
        let den = ep_cnt.max(1) as f64;
        let row = EpochRow {
            epoch: ep,
            train_loss: (ep_tot / den) as f32,
            train_ce: (ep_ce / den) as f32,
            train_kl: (ep_kl / den) as f32,
            train_ul: (ep_ul / den) as f32,
            val_loss: val_after,
            val_kl,
            val_ul,
            lr: cur_lr,
            gnorm_avg: (gn_sum / (gn_cnt.max(1) as f64)) as f32,
            elapsed_s: tep.elapsed().as_secs_f32(),
        };
        println!("epoch {ep}/{epochs}: {}", serde_json::to_string(&row).unwrap_or_default());
        if val_after <= best_val {
            best_val = val_after;
            best_snap = trainer.snapshot_loras_cpu()?;
        }
        history.push(row);
    }

    trainer.restore_loras_cpu(&best_snap)?;
    trainer.save_gguf(&out_gguf)?;
    let meta = TrainMeta {
        engine: "rust/spark-cuda".to_string(),
        mode,
        model_dir,
        data_dir,
        init_lora,
        train_samples: train_ds.len(),
        replay_samples: replay_per_epoch,
        val_samples: val_ds.len(),
        epochs,
        lr,
        rank,
        alpha,
        dropout,
        grad_accum,
        max_seq_len: cfg.max_seq_len,
        enable_thinking,
        thinking_effort,
        kl_mode: kl_mode_str,
        kl_beta,
        replay_kl_beta,
        ul_weight,
        dpo_beta,
        rpo_alpha,
        dpo_length_norm,
        val_loss_before: val_before,
        val_loss_best: best_val,
        elapsed_s: t0.elapsed().as_secs_f32(),
        history,
        dpo_history: Vec::new(),
    };
    if let Some(mp) = out_meta {
        if let Some(parent) = Path::new(&mp).parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        fs::write(&mp, serde_json::to_string_pretty(&meta).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
    }
    println!("SAVED_GGUF {out_gguf}");
    println!("META {}", serde_json::to_string_pretty(&meta).unwrap_or_default());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn render_system_matches_chat_template_with_and_without_tools() {
        let no_think = render_system("Binary classifier.", &[], false, "low");
        assert!(!no_think.contains("thinking_effort"));
        assert!(!no_think.contains("## Tools"));
        assert!(no_think.contains("you are a helpful assistant.\n\nBinary classifier."));
        assert!(no_think.ends_with(EOS));

        let wrapped = json!({
            "type": "function",
            "function": { "name": "Read", "parameters": { "type": "object" } }
        });
        let raw = json!({ "name": "Glob", "parameters": { "type": "object" } });
        let with_tools = render_system("Optimize.", &[wrapped, raw], true, "high");
        assert!(with_tools.contains("thinking_effort=high"));
        assert!(with_tools.contains("## Tools"));
        assert!(with_tools.contains("{\"name\":\"Read\",\"parameters\":{\"type\":\"object\"}}"));
        assert!(with_tools.contains("{\"name\":\"Glob\",\"parameters\":{\"type\":\"object\"}}"));
        assert!(!with_tools.contains("\"type\":\"function\""));
    }

    #[test]
    fn render_assistant_segments_respects_enable_thinking_and_tools() {
        let msg = Msg {
            role: "assistant".into(),
            content: Some("Yes".into()),
            reasoning_content: None,
            tool_calls: None,
            train: Some(true),
            weight: Some(2.0),
            suppress_token_ids: Some(vec![7]),
            suppress_after_think: None,
        };
        let (p_off, t_off, r_off) = render_assistant_segments(&msg, false);
        assert_eq!(p_off, format!("{BOS}<|Bot|></think>"));
        assert_eq!(t_off, "");
        assert_eq!(r_off, format!("Yes{EOS}"));

        let (p_on, t_on, r_on) = render_assistant_segments(&msg, true);
        assert_eq!(p_on, format!("{BOS}<|Bot|><think>"));
        assert_eq!(t_on, "</think>");
        assert_eq!(r_on, format!("Yes{EOS}"));
    }

    #[test]
    fn encode_dpo_pair_accepts_prerendered_and_message_formats() {
        let tok_path = r"D:\kimi\spark-bench\models\Spark-X2.6-4B-HF\tokenizer.json";
        if !Path::new(tok_path).exists() {
            return;
        }
        let tok = Tokenizer::from_file(tok_path).unwrap();
        let raw = DpoPairRaw {
            prompt: Some(format!("{BOS}<|System|>\nyou are a helpful assistant.{EOS}{BOS}<|User|>hi{EOS}{BOS}<|Bot|></think>")),
            chosen: Some("Yes".into()),
            rejected: Some("No".into()),
            chosen_messages: None,
            rejected_messages: None,
            tools: None,
            weight: Some(1.5),
        };
        let pair = encode_dpo_pair(&tok, &raw, &[], false, "low", 512).unwrap().unwrap();
        assert_eq!(pair.weight, 1.5);
        assert!(pair.chosen_labels.iter().any(|&x| x >= 0));
        assert!(pair.rejected_labels.iter().any(|&x| x >= 0));

        let s = Sample {
            messages: vec![
                Msg { role: "system".into(), content: Some("sys".into()), reasoning_content: None, tool_calls: None, train: None, weight: None, suppress_token_ids: None, suppress_after_think: None },
                Msg { role: "user".into(), content: Some("u".into()), reasoning_content: None, tool_calls: None, train: None, weight: None, suppress_token_ids: None, suppress_after_think: None },
                Msg { role: "assistant".into(), content: Some("Read".into()), reasoning_content: Some("think".into()), tool_calls: None, train: Some(true), weight: Some(3.0), suppress_token_ids: None, suppress_after_think: Some(vec!["Glob".into()]) },
            ],
            prompt: None,
            response: None,
            tools: None,
            weight: Some(2.0),
        };
        let enc = encode_sample(&tok, &s, &[], &[], true, "low", 512, false).unwrap().unwrap();
        let max_w = enc.row_weights.iter().copied().fold(0.0f32, f32::max);
        assert_eq!(max_w, 6.0);
        assert_eq!(enc.forbidden_ids.iter().filter(|v| !v.is_empty()).count(), 1);
    }
}
