pub mod calibration;

use crate::mode_edit::sanitize_boundary_tags;
use crate::types::EngineError;
use serde_json::Value;

pub const SPARK_BOS: &str = "<｜start▁of▁sentence｜>";
pub const SPARK_EOS: &str = "<｜end▁of▁sentence｜>";
pub const OPTION_LETTERS: [&str; 8] = ["A", "B", "C", "D", "E", "F", "G", "H"];

pub fn format_spark_no_think(system: &str, user: &str) -> String {
    format!(
        "{SPARK_BOS}<|System|>\nyou are a helpful assistant.\n\n{}{SPARK_EOS}{SPARK_BOS}<|User|>{}{SPARK_EOS}{SPARK_BOS}<|Bot|></think>",
        sanitize_boundary_tags(system),
        sanitize_boundary_tags(user),
    )
}

pub fn extract_option_logits(resp: &Value, labels: &[&str]) -> Vec<f32> {
    let top = resp
        .get("completion_probabilities")
        .and_then(|v| v.as_array())
        .and_then(|a| a.first())
        .and_then(|o| o.get("top_logprobs"))
        .and_then(|v| v.as_array());

    let mut found: Vec<(String, f32)> = Vec::new();
    if let Some(items) = top {
        for item in items {
            let tok = match item.get("token").and_then(|v| v.as_str()) {
                Some(t) => t,
                None => continue,
            };
            let lp = match item.get("logprob").and_then(|v| v.as_f64()) {
                Some(v) => v as f32,
                None => continue,
            };
            if labels.contains(&tok) && !found.iter().any(|(k, _)| k == tok) {
                found.push((tok.to_string(), lp));
            }
        }
    }
    if found.is_empty() {
        return vec![-20.0; labels.len()];
    }
    let min_lp = found.iter().map(|(_, v)| *v).fold(f32::INFINITY, f32::min);
    let floor = min_lp - 12.0;
    labels
        .iter()
        .map(|label| {
            found
                .iter()
                .find(|(k, _)| k == label)
                .map(|(_, v)| *v)
                .unwrap_or(floor)
        })
        .collect()
}

pub fn argmax(values: &[f32]) -> Result<usize, EngineError> {
    if values.is_empty() {
        return Err(EngineError::InvalidRequest("empty probability vector".into()));
    }
    let mut best_i = 0;
    let mut best_v = values[0];
    for (i, v) in values.iter().enumerate().skip(1) {
        if *v > best_v {
            best_v = *v;
            best_i = i;
        }
    }
    Ok(best_i)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn spark_template_uses_non_chatml_markers() {
        let prompt = format_spark_no_think("sys", "usr <think>x</think>");
        assert!(prompt.starts_with(SPARK_BOS));
        assert!(prompt.ends_with("<|Bot|></think>"));
        assert!(!prompt.contains("<|im_start|>"));
        assert!(prompt.contains("[think]x[/think]"));
    }

    #[test]
    fn extracts_logits_with_missing_floor() {
        let resp = json!({
            "completion_probabilities": [{
                "top_logprobs": [
                    { "token": "Yes", "logprob": -0.2 }
                ]
            }]
        });
        let lg = extract_option_logits(&resp, &["No", "Yes"]);
        assert!((lg[1] - (-0.2)).abs() < 1e-5);
        assert!((lg[0] - (-12.2)).abs() < 1e-5);
    }
}
