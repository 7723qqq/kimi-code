//! Port of packages/app-core/src/lib/parseSwarmResult.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use super::text_elements::{firstDelimitedText, textAttributes};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SwarmResultSubagent {
    pub outcome: String,
    pub item: Option<String>,
    pub agent_id: Option<String>,
    pub mode: Option<String>,
    pub state: Option<String>,
    pub body: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SwarmResult {
    pub summary: String,
    pub completed: i64,
    pub failed: i64,
    pub aborted: i64,
    pub total: i64,
    pub subagents: Vec<SwarmResultSubagent>,
    pub resume_hint: Option<String>,
}

fn unescape_attr(value: &str) -> String {
    value
        .replace("&quot;", "\"")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

fn parse_attrs(raw: &str) -> std::collections::HashMap<String, String> {
    textAttributes(raw, &|c: char| c.is_ascii_lowercase() || c == '_')
        .into_iter()
        .map(|(k, v)| (k, unescape_attr(&v)))
        .collect()
}

fn parse_counts(summary: &str) -> (i64, i64, i64) {
    let (mut completed, mut failed, mut aborted) = (0i64, 0i64, 0i64);
    for key in ["completed", "failed", "aborted"] {
        let needle = format!("{key}:");
        let mut from = 0usize;
        while let Some(rel) = summary[from..].find(&needle) {
            let idx = from + rel;
            let mut rest = &summary[idx + needle.len()..];
            rest = rest.trim_start();
            let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
            if !digits.is_empty() {
                if let Ok(n) = digits.parse::<i64>() {
                    match key {
                        "completed" => completed = n,
                        "failed" => failed = n,
                        "aborted" => aborted = n,
                        _ => {}
                    }
                    from = idx + needle.len() + digits.len();
                    continue;
                }
            }
            from = idx + needle.len();
        }
    }
    (completed, failed, aborted)
}

fn parse_subagent(attrs: &str, body: &str) -> SwarmResultSubagent {
    let parsed = parse_attrs(attrs);
    SwarmResultSubagent {
        outcome: parsed.get("outcome").cloned().unwrap_or_else(|| "completed".to_string()),
        item: parsed.get("item").cloned(),
        agent_id: parsed.get("agent_id").cloned(),
        mode: parsed.get("mode").cloned(),
        state: parsed.get("state").cloned(),
        body: body.trim().to_string(),
    }
}

struct RowFrame {
    attrs: String,
    body_start: usize,
}

fn parse_subagents(text: &str) -> Vec<SwarmResultSubagent> {
    let mut subs = Vec::new();
    let mut stack: Vec<Option<RowFrame>> = Vec::new();
    let mut cursor = 0usize;
    let close = "</subagent>";
    while cursor < text.len() {
        let Some(rel) = text[cursor..].find('<') else {
            break;
        };
        let start = cursor + rel;
        cursor = start + 1;
        if text[start..].starts_with(close) {
            cursor = start + close.len();
            let frame = stack.pop().flatten();
            if stack.is_empty() {
                if let Some(frame) = frame {
                    let body = &text[frame.body_start..start];
                    subs.push(parse_subagent(&frame.attrs, body));
                }
            }
        } else if text[start..].starts_with("<subagent") {
            let after = start + "<subagent".len();
            let is_boundary = text[after..]
                .chars()
                .next()
                .map(|c| !(c.is_ascii_alphanumeric() || c == '_'))
                .unwrap_or(true);
            if is_boundary {
                let Some(end_rel) = text[after..].find('>') else {
                    break;
                };
                let end = after + end_rel;
                cursor = end + 1;
                if stack.is_empty() {
                    stack.push(Some(RowFrame {
                        attrs: text[after..end].to_string(),
                        body_start: cursor,
                    }));
                } else {
                    stack.push(None);
                }
            }
        }
    }
    subs
}

pub fn isSwarmRejection(output: Option<&[String]>) -> bool {
    let text = match output {
        Some(lines) => lines.join("\n"),
        None => String::new(),
    };
    parseSwarmResult(Some(&text)).is_none() && !contains_status_word(&text)
}

fn contains_status_word(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    for word in ["aborted", "cancelled", "interrupted"] {
        let bytes = lower.as_bytes();
        let wb = word.as_bytes();
        let mut from = 0usize;
        while let Some(rel) = lower[from..].find(word) {
            let idx = from + rel;
            let before_ok = idx == 0 || !is_word_byte(bytes[idx - 1]);
            let after_idx = idx + wb.len();
            let after_ok = after_idx >= bytes.len() || !is_word_byte(bytes[after_idx]);
            if before_ok && after_ok {
                return true;
            }
            from = idx + wb.len();
        }
    }
    false
}

fn is_word_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

pub fn parseSwarmResultText(text: &str) -> Option<SwarmResult> {
    if !text.contains("<agent_swarm_result>") {
        return None;
    }
    let summary = firstDelimitedText(text, "<summary>", "</summary>")
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
    let (completed, failed, aborted) = parse_counts(&summary);
    let resume_hint = firstDelimitedText(text, "<resume_hint>", "</resume_hint>").map(|s| s.trim().to_string());
    let subagents = parse_subagents(text);
    let total_from_summary = completed + failed + aborted;
    let total = if total_from_summary > 0 {
        total_from_summary
    } else {
        subagents.len() as i64
    };
    Some(SwarmResult {
        summary,
        completed,
        failed,
        aborted,
        total,
        subagents,
        resume_hint,
    })
}

pub fn parseSwarmResult(output: Option<&str>) -> Option<SwarmResult> {
    parseSwarmResultText(output?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn parses_swarm_result_and_rejection() {
        let text = "<agent_swarm_result>\n<summary>completed: 1 failed: 0 aborted: 0</summary>\n<subagent outcome=\"completed\" agent_id=\"a1\">did it</subagent>\n<resume_hint>resume x</resume_hint>\n</agent_swarm_result>";
        let r = parseSwarmResult(Some(text)).unwrap();
        assert_eq!(r.completed, 1);
        assert_eq!(r.total, 1);
        assert_eq!(r.subagents.len(), 1);
        assert_eq!(r.subagents[0].agent_id.as_deref(), Some("a1"));
        assert_eq!(r.subagents[0].body, "did it");
        assert_eq!(r.resume_hint.as_deref(), Some("resume x"));
        assert!(parseSwarmResult(Some("plain output")).is_none());
        assert!(isSwarmRejection(Some(&["plain output".to_string()])));
        assert!(!isSwarmRejection(Some(&["task was aborted".to_string()])));
    }
}