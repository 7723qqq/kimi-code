

fn escape_link_text(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for c in value.chars() {
        match c {
            '%' => out.push_str("%25"),
            '&' => out.push_str("%26"),
            '<' => out.push_str("%3C"),
            '>' => out.push_str("%3E"),
            '[' => out.push_str("\\["),
            ']' => out.push_str("\\]"),
            '\n' => out.push_str("%0A"),
            '\r' => out.push_str("%0D"),
            _ => out.push(c),
        }
    }
    out
}

fn unescape_link_text(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.peek() {
                Some('[') | Some(']') => {
                    out.push(chars.next().unwrap());
                }
                _ => out.push(c),
            }
        } else if c == '%' {
            let h1 = chars.next();
            let h2 = chars.next();
            let hex = |o: Option<char>| o.and_then(|x| x.to_digit(16));
            match (hex(h1), hex(h2)) {
                (Some(a), Some(b)) => {
                    let byte = (a * 16 + b) as u8;
                    match byte {
                        0x0A => out.push('\n'),
                        0x0D => out.push('\r'),
                        0x26 => out.push('&'),
                        0x3C => out.push('<'),
                        0x3E => out.push('>'),
                        0x25 => out.push('%'),
                        _ => {
                            out.push('%');
                            if let Some(x) = h1 {
                                out.push(x);
                            }
                            if let Some(x) = h2 {
                                out.push(x);
                            }
                        }
                    }
                }
                _ => {
                    out.push('%');
                    if let Some(x) = h1 {
                        out.push(x);
                    }
                    if let Some(x) = h2 {
                        out.push(x);
                    }
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn escape_link_dest(value: &str) -> String {
    let parts: Vec<&str> = value.split('/').collect();
    let mut encoded: Vec<String> = Vec::with_capacity(parts.len());
    for (index, part) in parts.iter().enumerate() {
        if index != 0 {
            encoded.push(encode_wire_component(part));
            continue;
        }
        let drive = if part.len() >= 2
            && part.as_bytes()[0].is_ascii_alphabetic()
            && part.as_bytes()[1] == b':'
        {
            Some((&part[..2], &part[2..]))
        } else {
            None
        };
        match drive {
            Some((prefix, rest)) if !(rest.is_empty() && parts.len() == 1) => {
                encoded.push(format!("{}{}", prefix, encode_wire_component(rest)));
            }
            _ => encoded.push(encode_wire_component(part)),
        }
    }
    let dest = encoded.join("/");
    if let Some(rest) = dest.strip_prefix("//") {
        format!("/%2F{rest}")
    } else {
        dest
    }
}

fn serialize_path_mention(path: &str, is_folder: bool) -> String {
    let name = path
        .split(['/', '\\'])
        .filter(|segment| !segment.is_empty())
        .last()
        .unwrap_or(path);
    let dest_path = if is_folder && !path.ends_with('/') && !path.ends_with('\\') {
        format!("{path}/")
    } else {
        path.to_string()
    };
    format!(
        "[{}]({})",
        escape_link_text(name),
        escape_link_dest(&dest_path)
    )
}

fn serialize_file_mention(path: &str, is_folder: bool) -> String {
    let name = path
        .split(['/', '\\'])
        .filter(|segment| !segment.is_empty())
        .last()
        .unwrap_or(path);
    let dest = if is_folder && !path.ends_with('/') && !path.ends_with('\\') {
        format!("{path}/")
    } else {
        path.to_string()
    };
    format!(
        "[{}]({})",
        escape_link_text(name),
        escape_link_dest(&dest)
    )
}

fn xml_attr_escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn session_refs_in_text(text: &str) -> Vec<(String, Option<String>)> {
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

fn session_mention_title_of(row: &SessionRow) -> String {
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

fn session_ref_title_fallback(detail: &Value, id: &str) -> String {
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

fn resolve_session_references_http(http: &Http, text: &str) -> String {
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
fn escape_link_text(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for c in value.chars() {
        match c {
            '%' => out.push_str("%25"),
            '&' => out.push_str("%26"),
            '<' => out.push_str("%3C"),
            '>' => out.push_str("%3E"),
            '[' => out.push_str("\\["),
            ']' => out.push_str("\\]"),
            '\n' => out.push_str("%0A"),
            '\r' => out.push_str("%0D"),
            _ => out.push(c),
        }
    }
    out
}

fn unescape_link_text(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.peek() {
                Some('[') | Some(']') => {
                    out.push(chars.next().unwrap());
                }
                _ => out.push(c),
            }
        } else if c == '%' {
            let h1 = chars.next();
            let h2 = chars.next();
            let hex = |o: Option<char>| o.and_then(|x| x.to_digit(16));
            match (hex(h1), hex(h2)) {
                (Some(a), Some(b)) => {
                    let byte = (a * 16 + b) as u8;
                    match byte {
                        0x0A => out.push('\n'),
                        0x0D => out.push('\r'),
                        0x26 => out.push('&'),
                        0x3C => out.push('<'),
                        0x3E => out.push('>'),
                        0x25 => out.push('%'),
                        _ => {
                            out.push('%');
                            if let Some(x) = h1 {
                                out.push(x);
                            }
                            if let Some(x) = h2 {
                                out.push(x);
                            }
                        }
                    }
                }
                _ => {
                    out.push('%');
                    if let Some(x) = h1 {
                        out.push(x);
                    }
                    if let Some(x) = h2 {
                        out.push(x);
                    }
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn escape_link_dest(value: &str) -> String {
    let parts: Vec<&str> = value.split('/').collect();
    let mut encoded: Vec<String> = Vec::with_capacity(parts.len());
    for (index, part) in parts.iter().enumerate() {
        if index != 0 {
            encoded.push(encode_wire_component(part));
            continue;
        }
        let drive = if part.len() >= 2
            && part.as_bytes()[0].is_ascii_alphabetic()
            && part.as_bytes()[1] == b':'
        {
            Some((&part[..2], &part[2..]))
        } else {
            None
        };
        match drive {
            Some((prefix, rest)) if !(rest.is_empty() && parts.len() == 1) => {
                encoded.push(format!("{}{}", prefix, encode_wire_component(rest)));
            }
            _ => encoded.push(encode_wire_component(part)),
        }
    }
    let dest = encoded.join("/");
    if let Some(rest) = dest.strip_prefix("//") {
        format!("/%2F{rest}")
    } else {
        dest
    }
}

fn serialize_path_mention(path: &str, is_folder: bool) -> String {
    let name = path
        .split(['/', '\\'])
        .filter(|segment| !segment.is_empty())
        .last()
        .unwrap_or(path);
    let dest_path = if is_folder && !path.ends_with('/') && !path.ends_with('\\') {
        format!("{path}/")
    } else {
        path.to_string()
    };
    format!(
        "[{}]({})",
        escape_link_text(name),
        escape_link_dest(&dest_path)
    )
}

fn serialize_file_mention(path: &str, is_folder: bool) -> String {
    let name = path
        .split(['/', '\\'])
        .filter(|segment| !segment.is_empty())
        .last()
        .unwrap_or(path);
    let dest = if is_folder && !path.ends_with('/') && !path.ends_with('\\') {
        format!("{path}/")
    } else {
        path.to_string()
    };
    format!(
        "[{}]({})",
        escape_link_text(name),
        escape_link_dest(&dest)
    )
}

fn xml_attr_escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn session_refs_in_text(text: &str) -> Vec<(String, Option<String>)> {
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

fn session_mention_title_of(row: &SessionRow) -> String {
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

fn session_ref_title_fallback(detail: &Value, id: &str) -> String {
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

fn resolve_session_references_http(http: &Http, text: &str) -> String {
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
