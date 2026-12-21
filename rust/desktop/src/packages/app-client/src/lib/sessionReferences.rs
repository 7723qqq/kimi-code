//! Port of `packages/app-client/src/lib/sessionReferences.ts`.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SessionMentionCandidate {
    pub id: String,
    pub workspaceId: String,
    pub title: String,
    pub lastPrompt: Option<String>,
    pub workspaceName: Option<String>,
    pub time: String,
}

pub fn session_mention_title_of(row: &SessionRow) -> String {
    let title = row.title.trim();
    if !title.is_empty() {
        return title.to_string();
    }
    let collapsed = row
        .last_prompt
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if !collapsed.is_empty() {
        return collapsed;
    }
    row.id.clone()
}

pub fn resolve_session_references_http(http: &Http, text: &str) -> String {
    if !text.contains("kimi-code://session") {
        return text.to_string();
    }
    let refs = session_refs_in_text(text);
    if refs.is_empty() {
        return text.to_string();
    }
    let home = http
        .request("GET", "/api/v1/meta", None)
        .ok()
        .and_then(|m| {
            m.get("home_dir")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(|s| s.to_string())
        })
        .unwrap_or_else(|| kimi_home().to_string_lossy().replace('\\', "/"));
    if home.trim().is_empty() {
        return text.to_string();
    }
    let root = home.replace('\\', "/");
    let root = root.trim_end_matches('/');
    let loaded = fetch_sessions(http).unwrap_or_default();
    let mut lines: Vec<String> = Vec::new();
    for (id, link_name) in refs {
        let (workspace_id, fallback_title) = match loaded.iter().find(|s| s.id == id) {
            Some(row) => (row.workspace_id.clone(), session_mention_title_of(row)),
            None => {
                let detail = match http.request(
                    "GET",
                    &format!("/api/v1/sessions/{}", url_escape_segment(&id)),
                    None,
                ) {
                    Ok(d) => d,
                    Err(_) => continue,
                };
                let host = detail
                    .get("host_id")
                    .or_else(|| detail.get("hostId"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                if !host.is_empty() {
                    continue;
                }
                let ws = detail
                    .get("workspace_id")
                    .or_else(|| detail.get("workspaceId"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                (ws, session_ref_title_fallback(&detail, &id))
            }
        };
        if workspace_id.is_empty() {
            continue;
        }
        let title = match &link_name {
            Some(n) => n.clone(),
            None => fallback_title,
        };
        let log_path = format!("{root}/sessions/{workspace_id}/{id}/agents/main/wire.jsonl");
        lines.push(format!(
            "<session id=\"{}\" title=\"{}\" log=\"{}\" />",
            xml_attr_escape(&id),
            xml_attr_escape(&title),
            xml_attr_escape(&log_path)
        ));
    }
    if lines.is_empty() {
        return text.to_string();
    }
    format!(
        "{text}\n\n<referenced_sessions>\n{}\n</referenced_sessions>",
        lines.join("\n")
    )
}

pub fn session_refs_in_text(text: &str) -> Vec<(String, Option<String>)> {
    let seg_end = |s: &str| {
        s.find(|c: char| {
            !(c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '%')
        })
        .unwrap_or(s.len())
    };
    let mut found: Vec<(usize, String, Option<String>)> = Vec::new();
    for (prefix, legacy) in [
        ("kimi-code://sessions/", false),
        ("kimi-code://session/", true),
    ] {
        for (pos, _) in text.match_indices(prefix) {
            let after = &text[pos + prefix.len()..];
            let first_end = seg_end(after);
            if first_end == 0 {
                continue;
            }
            let mut id = percent_decode(&after[..first_end]);
            if legacy {
                let rest = &after[first_end..];
                if !rest.starts_with('/') {
                    continue;
                }
                let second = &rest[1..];
                let second_end = seg_end(second);
                if second_end == 0 || second[second_end..].starts_with('/') {
                    continue;
                }
                id = percent_decode(&second[..second_end]);
            }
            let before = &text[..pos];
            let name = if before.ends_with("](") {
                match before[..before.len() - 2].rfind('[') {
                    Some(b) => Some(unescape_link_text(&before[b + 1..before.len() - 2])),
                    None => Some(String::new()),
                }
            } else {
                None
            };
            found.push((pos, id, name));
        }
    }
    found.sort_by_key(|(pos, _, _)| *pos);
    let mut out: Vec<(String, Option<String>)> = Vec::new();
    for (_, id, name) in found {
        if !out.iter().any(|(existing, _)| *existing == id) {
            out.push((id, name));
        }
    }
    out
}

pub fn session_ref_title_fallback(detail: &Value, id: &str) -> String {
    let title = detail
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    if !title.is_empty() {
        return title;
    }
    let last_prompt = detail
        .get("last_prompt")
        .or_else(|| detail.get("lastPrompt"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let collapsed = last_prompt
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if !collapsed.is_empty() {
        return collapsed;
    }
    id.to_string()
}
