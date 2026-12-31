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


#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionReference {
    pub session_id: String,
    pub title: String,
    pub log_path: String,
}

pub fn session_log_path(home: &str, workspace_id: &str, session_id: &str) -> String {
    let root = home.replace('\\', "/");
    let root = root.trim_end_matches('/');
    format!("{root}/sessions/{workspace_id}/{session_id}/agents/main/wire.jsonl")
}

pub fn sessionLogPath(home: &str, workspace_id: &str, session_id: &str) -> String {
    session_log_path(home, workspace_id, session_id)
}

pub fn render_session_references(references: &[SessionReference]) -> String {
    let lines: Vec<String> = references
        .iter()
        .map(|reference| {
            format!(
                "<session id=\"{}\" title=\"{}\" log=\"{}\" />",
                xml_attr_escape(&reference.session_id),
                xml_attr_escape(&reference.title),
                xml_attr_escape(&reference.log_path)
            )
        })
        .collect();
    format!("<referenced_sessions>\n{}\n</referenced_sessions>", lines.join("\n"))
}

pub fn renderSessionReferences(references: &[SessionReference]) -> String {
    render_session_references(references)
}

pub fn has_unresolved_session_references(
    text: &str,
    is_loaded: impl Fn(&str) -> bool,
) -> bool {
    let refs = session_refs_in_text(text);
    !refs.is_empty() && refs.iter().any(|(id, _)| !is_loaded(id))
}

pub fn hasUnresolvedSessionReferences(text: &str, is_loaded: impl Fn(&str) -> bool) -> bool {
    has_unresolved_session_references(text, is_loaded)
}

#[cfg(test)]
mod session_reference_render_tests {
    use super::*;

    #[core::prelude::v1::test]
    fn renders_reference_xml_and_checks_unresolved_links() {
        assert_eq!(
            session_log_path(r"C:\Users\me", "w1", "s1"),
            "C:/Users/me/sessions/w1/s1/agents/main/wire.jsonl"
        );
        let rendered = render_session_references(&[SessionReference {
            session_id: "s1".into(),
            title: "A & B".into(),
            log_path: "/h/sessions/w/s/agents/main/wire.jsonl".into(),
        }]);
        assert!(rendered.starts_with("<referenced_sessions>\n"));
        assert!(rendered.contains("title=\"A &amp; B\""));
        assert!(rendered.ends_with("</referenced_sessions>"));
        let text = "see kimi-code://sessions/s1";
        assert!(has_unresolved_session_references(text, |id| id == "s2"));
        assert!(!has_unresolved_session_references(text, |id| id == "s1"));
        assert!(!has_unresolved_session_references("no links", |_| false));
    }
}

pub fn xml_attr(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

pub fn session_mention_title(id: &str, title: &str, last_prompt: Option<&str>) -> String {
    let t = title.trim();
    if !t.is_empty() {
        return t.to_string();
    }
    if let Some(prompt) = last_prompt {
        let collapsed = prompt.split_whitespace().collect::<Vec<_>>().join(" ");
        if !collapsed.is_empty() {
            return collapsed;
        }
    }
    id.to_string()
}

pub fn session_mention_candidates(
    sessions: &[SessionRow],
    active_session_id: Option<&str>,
    active_workspace_id: Option<&str>,
    workspace_name: impl Fn(&str) -> Option<String>,
    format_time: impl Fn(&str) -> String,
) -> Vec<SessionMentionCandidate> {
    let mut eligible: Vec<&SessionRow> = sessions
        .iter()
        .filter(|s| {
            !s.workspace_id.is_empty()
                && s.host_id.is_empty()
                && !s.archived
                && active_session_id != Some(s.id.as_str())
        })
        .collect();
    eligible.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
    let mut ordered = Vec::with_capacity(eligible.len());
    for s in eligible.iter().filter(|s| active_workspace_id == Some(s.workspace_id.as_str())) {
        ordered.push(*s);
    }
    for s in eligible.iter().filter(|s| active_workspace_id != Some(s.workspace_id.as_str())) {
        ordered.push(*s);
    }
    ordered
        .into_iter()
        .map(|s| SessionMentionCandidate {
            id: s.id.clone(),
            workspaceId: s.workspace_id.clone(),
            title: session_mention_title(&s.id, &s.title, Some(&s.last_prompt)),
            lastPrompt: if s.last_prompt.is_empty() {
                None
            } else {
                Some(s.last_prompt.clone())
            },
            workspaceName: workspace_name(&s.workspace_id),
            time: format_time(&s.updated_at),
        })
        .collect()
}

pub fn referenced_sessions(text: &str) -> Vec<(String, String)> {
    session_refs_in_text(text)
        .into_iter()
        .map(|(id, name)| (id.clone(), name.unwrap_or(id)))
        .collect()
}

pub fn local_workspace_id(workspace_id: Option<&str>, host_id: Option<&str>) -> Option<String> {
    if host_id.is_some_and(|h| !h.is_empty()) {
        return None;
    }
    workspace_id.filter(|w| !w.is_empty()).map(str::to_string)
}

pub fn loaded_session<'a>(sessions: &'a [SessionRow], session_id: &str) -> Option<&'a SessionRow> {
    sessions.iter().find(|s| s.id == session_id)
}

pub fn referenced_workspace_id(
    sessions: &[SessionRow],
    fetched: &std::collections::HashMap<String, Option<String>>,
    session_id: &str,
) -> Option<String> {
    if let Some(loaded) = loaded_session(sessions, session_id) {
        return local_workspace_id(Some(&loaded.workspace_id), Some(&loaded.host_id));
    }
    fetched.get(session_id).cloned().flatten()
}

pub fn resolve_session_references(
    text: &str,
    sessions: &[SessionRow],
    fetched: &mut std::collections::HashMap<String, Option<String>>,
    fetch_one: impl Fn(&str) -> Option<(Option<String>, Option<String>)>,
) {
    for (session_id, _) in referenced_sessions(text) {
        if loaded_session(sessions, &session_id).is_some() {
            continue;
        }
        match fetch_one(&session_id) {
            Some((ws, host)) => {
                fetched.insert(session_id, local_workspace_id(ws.as_deref(), host.as_deref()));
            }
            None => {
                fetched.remove(&session_id);
            }
        }
    }
}

pub fn with_session_references(
    text: &str,
    home: &str,
    sessions: &[SessionRow],
    fetched: &std::collections::HashMap<String, Option<String>>,
) -> String {
    if home.trim().is_empty() {
        return text.to_string();
    }
    let refs: Vec<SessionReference> = referenced_sessions(text)
        .into_iter()
        .filter_map(|(session_id, title)| {
            let ws = referenced_workspace_id(sessions, fetched, &session_id)?;
            let log_path = session_log_path(home, &ws, &session_id);
            Some(SessionReference {
                session_id,
                title,
                log_path,
            })
        })
        .collect();
    if refs.is_empty() {
        return text.to_string();
    }
    format!("{text}\n\n{}", render_session_references(&refs))
}
