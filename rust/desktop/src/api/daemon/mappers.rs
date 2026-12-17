//! Frame/turn mappers shared by the daemon client.

fn parse_task_row(v: &Value) -> Option<TaskRow> {
    let get = |field: &str| {
        v.get(field)
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string()
    };
    let task_id = get("task_id");
    if task_id.is_empty() {
        return None;
    }
    let status = get("status");
    let state = if status == "running" {
        "running".to_string()
    } else {
        let outcome = get("outcome");
        if outcome.is_empty() {
            "lost".to_string()
        } else {
            outcome
        }
    };
    Some(TaskRow {
        task_id,
        kind: get("kind"),
        state,
        phase: get("phase"),
        detached: v.get("detached").and_then(Value::as_bool).unwrap_or(false),
        description: get("description"),
        child_agent_id: get("child_agent_id"),
        parent_tool_call_id: get("parent_tool_call_id"),
        swarm_index: v.get("swarm_index").and_then(Value::as_i64),
        command: get("command"),
        started_at: get("started_at"),
        ended_at: get("ended_at"),
        result_summary: get("result_summary"),
        error: get("error"),
        state_reason: get("state_reason"),
        model: get("model"),
        thinking: get("thinking"),
        subagent_type: {
            let s = get("subagent_type");
            if !s.is_empty() { s } else { get("subagentType") }
        },
        prompt: get("prompt"),
        text: get("text"),
        output_lines: v
            .get("output_lines")
            .or_else(|| v.get("outputLines"))
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|x| x.as_str().map(|s| s.to_string()))
                    .collect()
            })
            .unwrap_or_default(),
        output_loading: v
            .get("output_loading")
            .or_else(|| v.get("outputLoading"))
            .and_then(Value::as_bool)
            .unwrap_or(false),
        output_unavailable: v
            .get("output_unavailable")
            .or_else(|| v.get("outputUnavailable"))
            .and_then(Value::as_bool)
            .unwrap_or(false),
        suspended_reason: {
            let s = get("suspended_reason");
            if !s.is_empty() { s } else { get("suspendedReason") }
        },
    })
}

fn trim_task_output(text: String) -> String {
    if text.chars().count() <= TASK_OUTPUT_STREAM_MAX_CHARS {
        return text;
    }
    let cut = text.chars().count() - TASK_OUTPUT_STREAM_MAX_CHARS;
    let cut_byte = text
        .char_indices()
        .nth(cut)
        .map(|(i, _)| i)
        .unwrap_or(text.len());
    match text[cut_byte..].find('\n') {
        Some(i) => text[cut_byte + i + 1..].to_string(),
        None => text[cut_byte..].to_string(),
    }
}

fn apply_task_output_chunk(
    prev: Option<&TaskOutputEntry>,
    offset: i64,
    text: &str,
) -> TaskOutputEntry {
    let end_offset = offset + text.len() as i64;
    let merged = match prev {
        Some(TaskOutputEntry::Ready {
            text: prev_text,
            end_offset: prev_end,
        }) if *prev_end == offset => format!("{prev_text}{text}"),
        _ => text.to_string(),
    };
    TaskOutputEntry::Ready {
        text: trim_task_output(merged),
        end_offset,
    }
}

fn parse_pending_questions(request: &Value) -> Vec<PendingQuestionItem> {
    let Some(items) = request.get("questions").and_then(Value::as_array) else {
        return Vec::new();
    };
    items
        .iter()
        .map(|item| {
            let get = |field: &str| {
                item.get(field)
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string()
            };
            PendingQuestionItem {
                id: get("id"),
                question: get("question"),
                body: get("body"),
                options: item
                    .get("options")
                    .and_then(Value::as_array)
                    .map(|opts| {
                        opts.iter()
                            .map(|opt| PendingQuestionOption {
                                id: opt
                                    .get("id")
                                    .and_then(Value::as_str)
                                    .unwrap_or("")
                                    .to_string(),
                                label: opt
                                    .get("label")
                                    .and_then(Value::as_str)
                                    .unwrap_or("")
                                    .to_string(),
                                description: opt
                                    .get("description")
                                    .and_then(Value::as_str)
                                    .unwrap_or("")
                                    .to_string(),
                            })
                            .collect()
                    })
                    .unwrap_or_default(),
                multi_select: item.get("multi_select").and_then(Value::as_bool).unwrap_or(false),
                allow_other: item.get("allow_other").and_then(Value::as_bool).unwrap_or(false),
                other_label: get("other_label"),
                other_description: get("other_description"),
            }
        })
        .collect()
}

fn question_answer_is_recommended(label: &str) -> bool {
    let trimmed = label.trim_end();
    let Some(inner) = trimmed
        .strip_suffix(')')
        .or_else(|| trimmed.strip_suffix('）'))
    else {
        return false;
    };
    let inner = inner.trim_end();
    let Some(open_at) = inner.rfind(['(', '（']) else {
        return false;
    };
    let word = inner[open_at + inner[open_at..].chars().next().map(|c| c.len_utf8()).unwrap_or(1)..].trim();
    word.eq_ignore_ascii_case("recommended") || word == "推荐"
}

fn warning_key_for(
    severity: &str,
    title: &str,
    message: &str,
    details: &[(String, String)],
    copy_link: &Option<(String, String, String)>,
) -> String {
    let details_json = serde_json::to_string(
        &details
            .iter()
            .map(|(label, value)| json!({ "label": label, "value": value }))
            .collect::<Vec<_>>(),
    )
    .unwrap_or_else(|_| "[]".to_string());
    let copy_json = match copy_link {
        Some((label, copied_label, url)) => serde_json::to_string(
            &json!({ "label": label, "copiedLabel": copied_label, "url": url }),
        )
        .unwrap_or_else(|_| "null".to_string()),
        None => "null".to_string(),
    };
    format!("notice:{severity}:{title}:{message}:{details_json}:{copy_json}")
}

fn is_error_warning_text(text: &str, error_label: &str) -> bool {
    if text.starts_with(&format!("{error_label}:")) {
        return true;
    }
    let lower = text.to_lowercase();
    if lower.contains("error") || lower.contains("failed") || text.contains("\u{5931}\u{8d25}") {
        return true;
    }
    let bytes = text.as_bytes();
    let mut i = 0;
    while i + 2 < bytes.len() {
        if bytes[i] == b'4'
            && bytes[i + 1].is_ascii_digit()
            && bytes[i + 2].is_ascii_digit()
            && (i == 0 || !bytes[i - 1].is_ascii_digit())
            && (i + 3 >= bytes.len() || !bytes[i + 3].is_ascii_digit())
        {
            return true;
        }
        i += 1;
    }
    false
}

fn perm_now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn perm_mode_from_str(value: Option<&str>) -> Option<String> {
    match value {
        Some("manual") | Some("auto") | Some("yolo") => value.map(|s| s.to_string()),
        _ => None,
    }
}

fn load_perm_sticky(value: &Value) -> String {
    perm_mode_from_str(value.get("perm_sticky").and_then(Value::as_str))
        .unwrap_or_else(|| "manual".to_string())
}

fn load_perm_sticky_at_ms(value: &Value) -> i64 {
    let raw = value.get("perm_sticky_at").and_then(Value::as_i64);
    if let Some(n) = raw {
        if n > 0 {
            return n;
        }
    }
    if raw.is_none() && value.get("perm_sticky").is_some() {
        return 1;
    }
    0
}

fn load_perm_modes(value: &Value) -> std::collections::HashMap<String, String> {
    let mut out = std::collections::HashMap::new();
    if let Some(obj) = value.get("perm_by_session").and_then(Value::as_object) {
        for (id, mode) in obj {
            if let Some(m) = perm_mode_from_str(mode.as_str()) {
                out.insert(id.clone(), m);
            }
        }
    }
    out
}

fn load_perm_observed(value: &Value) -> Option<Option<String>> {
    match value.get("perm_daemon_default_observed").and_then(Value::as_str) {
        Some("none") => Some(None),
        Some(raw) => perm_mode_from_str(Some(raw)).map(Some),
        None => None,
    }
}

fn managed_ws_target_key(target: &Value) -> String {
    if target.get("kind").and_then(Value::as_str) == Some("business") {
        let bid = target
            .get("business_id")
            .or_else(|| target.get("businessId"))
            .and_then(Value::as_str)
            .unwrap_or("");
        format!("business:{bid}")
    } else {
        "personal".to_string()
    }
}

fn managed_ws_is_revoked(code: &str) -> bool {
    code == "REASON_BUSINESS_MEMBER_REMOVED" || code == "REASON_BUSINESS_MEMBER_DISABLED"
}
fn parse_task_row(v: &Value) -> Option<TaskRow> {
    let get = |field: &str| {
        v.get(field)
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string()
    };
    let task_id = get("task_id");
    if task_id.is_empty() {
        return None;
    }
    let status = get("status");
    let state = if status == "running" {
        "running".to_string()
    } else {
        let outcome = get("outcome");
        if outcome.is_empty() {
            "lost".to_string()
        } else {
            outcome
        }
    };
    Some(TaskRow {
        task_id,
        kind: get("kind"),
        state,
        phase: get("phase"),
        detached: v.get("detached").and_then(Value::as_bool).unwrap_or(false),
        description: get("description"),
        child_agent_id: get("child_agent_id"),
        parent_tool_call_id: get("parent_tool_call_id"),
        swarm_index: v.get("swarm_index").and_then(Value::as_i64),
        command: get("command"),
        started_at: get("started_at"),
        ended_at: get("ended_at"),
        result_summary: get("result_summary"),
        error: get("error"),
        state_reason: get("state_reason"),
        model: get("model"),
        thinking: get("thinking"),
        subagent_type: {
            let s = get("subagent_type");
            if !s.is_empty() { s } else { get("subagentType") }
        },
        prompt: get("prompt"),
        text: get("text"),
        output_lines: v
            .get("output_lines")
            .or_else(|| v.get("outputLines"))
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|x| x.as_str().map(|s| s.to_string()))
                    .collect()
            })
            .unwrap_or_default(),
        output_loading: v
            .get("output_loading")
            .or_else(|| v.get("outputLoading"))
            .and_then(Value::as_bool)
            .unwrap_or(false),
        output_unavailable: v
            .get("output_unavailable")
            .or_else(|| v.get("outputUnavailable"))
            .and_then(Value::as_bool)
            .unwrap_or(false),
        suspended_reason: {
            let s = get("suspended_reason");
            if !s.is_empty() { s } else { get("suspendedReason") }
        },
    })
}

fn trim_task_output(text: String) -> String {
    if text.chars().count() <= TASK_OUTPUT_STREAM_MAX_CHARS {
        return text;
    }
    let cut = text.chars().count() - TASK_OUTPUT_STREAM_MAX_CHARS;
    let cut_byte = text
        .char_indices()
        .nth(cut)
        .map(|(i, _)| i)
        .unwrap_or(text.len());
    match text[cut_byte..].find('\n') {
        Some(i) => text[cut_byte + i + 1..].to_string(),
        None => text[cut_byte..].to_string(),
    }
}

fn apply_task_output_chunk(
    prev: Option<&TaskOutputEntry>,
    offset: i64,
    text: &str,
) -> TaskOutputEntry {
    let end_offset = offset + text.len() as i64;
    let merged = match prev {
        Some(TaskOutputEntry::Ready {
            text: prev_text,
            end_offset: prev_end,
        }) if *prev_end == offset => format!("{prev_text}{text}"),
        _ => text.to_string(),
    };
    TaskOutputEntry::Ready {
        text: trim_task_output(merged),
        end_offset,
    }
}

fn parse_pending_questions(request: &Value) -> Vec<PendingQuestionItem> {
    let Some(items) = request.get("questions").and_then(Value::as_array) else {
        return Vec::new();
    };
    items
        .iter()
        .map(|item| {
            let get = |field: &str| {
                item.get(field)
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string()
            };
            PendingQuestionItem {
                id: get("id"),
                question: get("question"),
                body: get("body"),
                options: item
                    .get("options")
                    .and_then(Value::as_array)
                    .map(|opts| {
                        opts.iter()
                            .map(|opt| PendingQuestionOption {
                                id: opt
                                    .get("id")
                                    .and_then(Value::as_str)
                                    .unwrap_or("")
                                    .to_string(),
                                label: opt
                                    .get("label")
                                    .and_then(Value::as_str)
                                    .unwrap_or("")
                                    .to_string(),
                                description: opt
                                    .get("description")
                                    .and_then(Value::as_str)
                                    .unwrap_or("")
                                    .to_string(),
                            })
                            .collect()
                    })
                    .unwrap_or_default(),
                multi_select: item.get("multi_select").and_then(Value::as_bool).unwrap_or(false),
                allow_other: item.get("allow_other").and_then(Value::as_bool).unwrap_or(false),
                other_label: get("other_label"),
                other_description: get("other_description"),
            }
        })
        .collect()
}

fn question_answer_is_recommended(label: &str) -> bool {
    let trimmed = label.trim_end();
    let Some(inner) = trimmed
        .strip_suffix(')')
        .or_else(|| trimmed.strip_suffix('）'))
    else {
        return false;
    };
    let inner = inner.trim_end();
    let Some(open_at) = inner.rfind(['(', '（']) else {
        return false;
    };
    let word = inner[open_at + inner[open_at..].chars().next().map(|c| c.len_utf8()).unwrap_or(1)..].trim();
    word.eq_ignore_ascii_case("recommended") || word == "推荐"
}

fn warning_key_for(
    severity: &str,
    title: &str,
    message: &str,
    details: &[(String, String)],
    copy_link: &Option<(String, String, String)>,
) -> String {
    let details_json = serde_json::to_string(
        &details
            .iter()
            .map(|(label, value)| json!({ "label": label, "value": value }))
            .collect::<Vec<_>>(),
    )
    .unwrap_or_else(|_| "[]".to_string());
    let copy_json = match copy_link {
        Some((label, copied_label, url)) => serde_json::to_string(
            &json!({ "label": label, "copiedLabel": copied_label, "url": url }),
        )
        .unwrap_or_else(|_| "null".to_string()),
        None => "null".to_string(),
    };
    format!("notice:{severity}:{title}:{message}:{details_json}:{copy_json}")
}

fn is_error_warning_text(text: &str, error_label: &str) -> bool {
    if text.starts_with(&format!("{error_label}:")) {
        return true;
    }
    let lower = text.to_lowercase();
    if lower.contains("error") || lower.contains("failed") || text.contains("\u{5931}\u{8d25}") {
        return true;
    }
    let bytes = text.as_bytes();
    let mut i = 0;
    while i + 2 < bytes.len() {
        if bytes[i] == b'4'
            && bytes[i + 1].is_ascii_digit()
            && bytes[i + 2].is_ascii_digit()
            && (i == 0 || !bytes[i - 1].is_ascii_digit())
            && (i + 3 >= bytes.len() || !bytes[i + 3].is_ascii_digit())
        {
            return true;
        }
        i += 1;
    }
    false
}

fn perm_now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn perm_mode_from_str(value: Option<&str>) -> Option<String> {
    match value {
        Some("manual") | Some("auto") | Some("yolo") => value.map(|s| s.to_string()),
        _ => None,
    }
}

fn load_perm_sticky(value: &Value) -> String {
    perm_mode_from_str(value.get("perm_sticky").and_then(Value::as_str))
        .unwrap_or_else(|| "manual".to_string())
}

fn load_perm_sticky_at_ms(value: &Value) -> i64 {
    let raw = value.get("perm_sticky_at").and_then(Value::as_i64);
    if let Some(n) = raw {
        if n > 0 {
            return n;
        }
    }
    if raw.is_none() && value.get("perm_sticky").is_some() {
        return 1;
    }
    0
}

fn load_perm_modes(value: &Value) -> std::collections::HashMap<String, String> {
    let mut out = std::collections::HashMap::new();
    if let Some(obj) = value.get("perm_by_session").and_then(Value::as_object) {
        for (id, mode) in obj {
            if let Some(m) = perm_mode_from_str(mode.as_str()) {
                out.insert(id.clone(), m);
            }
        }
    }
    out
}

fn load_perm_observed(value: &Value) -> Option<Option<String>> {
    match value.get("perm_daemon_default_observed").and_then(Value::as_str) {
        Some("none") => Some(None),
        Some(raw) => perm_mode_from_str(Some(raw)).map(Some),
        None => None,
    }
}

fn managed_ws_target_key(target: &Value) -> String {
    if target.get("kind").and_then(Value::as_str) == Some("business") {
        let bid = target
            .get("business_id")
            .or_else(|| target.get("businessId"))
            .and_then(Value::as_str)
            .unwrap_or("");
        format!("business:{bid}")
    } else {
        "personal".to_string()
    }
}

fn managed_ws_is_revoked(code: &str) -> bool {
    code == "REASON_BUSINESS_MEMBER_REMOVED" || code == "REASON_BUSINESS_MEMBER_DISABLED"
}
