// Small display formatters (app-core/src/lib).

fn norm_localized(raw: &Value) -> Option<Value> {
    if !raw.is_object() {
        return None;
    }
    let en = raw.get("en");
    let zh = raw.get("zh");
    if en.map(|v| !v.is_string()).unwrap_or(false) {
        return None;
    }
    if zh.map(|v| !v.is_string()).unwrap_or(false) {
        return None;
    }
    let mut out = json!({});
    if let Some(v) = en.and_then(Value::as_str) {
        out["en"] = Value::String(v.to_string());
    }
    if let Some(v) = zh.and_then(Value::as_str) {
        out["zh"] = Value::String(v.to_string());
    }
    Some(out)
}

fn resolve_localized(v: &Value, locale: Locale) -> Option<String> {
    match locale {
        Locale::Zh => v
            .get("zh")
            .and_then(Value::as_str)
            .or_else(|| v.get("en").and_then(Value::as_str)),
        Locale::En => v.get("en").and_then(Value::as_str),
    }
    .map(|s| s.to_string())
}

fn normalize_effort_descs(raw: &Value) -> Value {
    if !raw.is_object() {
        return json!({ "enable": false, "items": {} });
    }
    let mut items = json!({});
    if let Some(map) = raw
        .get("descriptions")
        .and_then(|d| d.get("items"))
        .and_then(Value::as_object)
    {
        for (effort, value) in map {
            if let Some(loc) = value.as_object().and_then(|_| norm_localized(value)) {
                items.as_object_mut().unwrap().insert(effort.clone(), loc);
            }
        }
    }
    let enable = raw
        .get("descriptions")
        .and_then(|d| d.get("enable"))
        .and_then(Value::as_bool)
        == Some(true);
    json!({ "enable": enable, "items": items })
}

fn normalize_model_switch(raw: &Value) -> Value {
    if !raw.is_object() {
        return json!({ "enable": false, "rules": [] });
    }
    let enable = raw.get("enable").and_then(Value::as_bool) == Some(true);
    let mut rules: Vec<Value> = Vec::new();
    if let Some(arr) = raw.get("rules").and_then(Value::as_array) {
        for entry in arr {
            let Some(obj) = entry.as_object() else {
                continue;
            };
            let parse_ids = |v: Option<&Value>| -> Option<Value> {
                match v {
                    Some(Value::String(s)) => Some(Value::String(s.clone())),
                    Some(Value::Array(a)) => {
                        if a.is_empty()
                            || !a.iter().all(|x| x.is_string())
                        {
                            None
                        } else {
                            Some(Value::Array(a.clone()))
                        }
                    }
                    _ => None,
                }
            };
            let (Some(from), Some(to)) = (parse_ids(obj.get("from")), parse_ids(obj.get("to")))
            else {
                continue;
            };
            let session_type_raw = obj.get("session_type").and_then(Value::as_str);
            if session_type_raw.is_some()
                && !matches!(session_type_raw, Some("old") | Some("new") | Some("all"))
            {
                continue;
            }
            let mut hint: Option<Value> = None;
            let mut invalid = false;
            if let Some(h) = obj.get("hint") {
                match norm_localized(h) {
                    Some(v) => hint = Some(v),
                    None => invalid = true,
                }
            }
            let mut warning: Option<Value> = None;
            if let Some(w) = obj.get("warning") {
                match norm_localized(w) {
                    Some(v) => warning = Some(v),
                    None => invalid = true,
                }
            }
            if invalid {
                continue;
            }
            let mut rule = json!({
                "from": from,
                "to": to,
                "session_type": session_type_raw.unwrap_or("all"),
            });
            if let Some(h) = hint {
                rule["hint"] = h;
            }
            if let Some(w) = warning {
                rule["warning"] = w;
            }
            rules.push(rule);
        }
    }
    json!({ "enable": enable, "rules": rules })
}

fn valid_cache_hint_config(raw: &Value) -> bool {
    if raw.get("version").and_then(Value::as_i64) != Some(1) {
        return false;
    }
    let Some(map) = raw.get("config").and_then(Value::as_object) else {
        return false;
    };
    map.values().all(|r| {
        r.get("min_tokens_to_hint").and_then(Value::as_f64).is_some()
            && r.get("cache_duration").and_then(Value::as_f64).is_some()
    })
}

fn format_idle_duration(idle_secs: i64) -> String {
    let minutes = (idle_secs / 60).max(1);
    if minutes < 60 {
        return format!("{minutes}m");
    }
    let hours = minutes / 60;
    if hours < 24 {
        let rest = minutes % 60;
        return if rest == 0 {
            format!("{hours}h")
        } else {
            format!("{hours}h {rest}m")
        };
    }
    let days = hours / 24;
    let rest_h = hours % 24;
    format!("{days}d {rest_h}h")
}

fn semver_valid(v: &str) -> Option<Vec<u64>> {
    let core = v.trim().trim_start_matches('v').split('-').next().unwrap_or("");
    let core = core.split('+').next().unwrap_or("");
    if core.is_empty() {
        return None;
    }
    let mut parts: Vec<u64> = Vec::new();
    for p in core.split('.') {
        if p.is_empty() || !p.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
        parts.push(p.parse::<u64>().ok()?);
    }
    Some(parts)
}

fn semver_lt(a: &str, b: &str) -> Option<bool> {
    let (pa, pb) = (semver_valid(a)?, semver_valid(b)?);
    let n = pa.len().max(pb.len());
    for i in 0..n {
        let (x, y) = (pa.get(i).copied().unwrap_or(0), pb.get(i).copied().unwrap_or(0));
        if x != y {
            return Some(x < y);
        }
    }
    Some(false)
}

fn norm_goal_judge(judge: &Value) -> Option<Value> {
    if !judge.is_object() {
        return None;
    }
    let phase = judge.get("phase").and_then(Value::as_str).unwrap_or("");
    let mode = judge.get("mode").and_then(Value::as_str).unwrap_or("");
    if (phase != "started" && phase != "completed")
        || (mode != "checkin" && mode != "completion")
    {
        return None;
    }
    let mut out = json!({ "phase": phase, "mode": mode });
    if let Some(path) = judge.get("path").and_then(Value::as_str) {
        if path == "subagent" || path == "transcript" {
            out["path"] = Value::String(path.to_string());
        }
    }
    if let Some(ok) = judge.get("ok").and_then(Value::as_bool) {
        out["ok"] = Value::Bool(ok);
    }
    if let Some(impossible) = judge.get("impossible").and_then(Value::as_bool) {
        out["impossible"] = Value::Bool(impossible);
    }
    if let Some(reason) = judge.get("reason").and_then(Value::as_str) {
        out["reason"] = Value::String(reason.to_string());
    }
    let agent_id = judge
        .get("agent_id")
        .and_then(Value::as_str)
        .or_else(|| judge.get("agentId").and_then(Value::as_str));
    if let Some(agent_id) = agent_id {
        out["agent_id"] = Value::String(agent_id.to_string());
    }
    Some(out)
}
fn norm_localized(raw: &Value) -> Option<Value> {
    if !raw.is_object() {
        return None;
    }
    let en = raw.get("en");
    let zh = raw.get("zh");
    if en.map(|v| !v.is_string()).unwrap_or(false) {
        return None;
    }
    if zh.map(|v| !v.is_string()).unwrap_or(false) {
        return None;
    }
    let mut out = json!({});
    if let Some(v) = en.and_then(Value::as_str) {
        out["en"] = Value::String(v.to_string());
    }
    if let Some(v) = zh.and_then(Value::as_str) {
        out["zh"] = Value::String(v.to_string());
    }
    Some(out)
}

fn resolve_localized(v: &Value, locale: Locale) -> Option<String> {
    match locale {
        Locale::Zh => v
            .get("zh")
            .and_then(Value::as_str)
            .or_else(|| v.get("en").and_then(Value::as_str)),
        Locale::En => v.get("en").and_then(Value::as_str),
    }
    .map(|s| s.to_string())
}

fn normalize_effort_descs(raw: &Value) -> Value {
    if !raw.is_object() {
        return json!({ "enable": false, "items": {} });
    }
    let mut items = json!({});
    if let Some(map) = raw
        .get("descriptions")
        .and_then(|d| d.get("items"))
        .and_then(Value::as_object)
    {
        for (effort, value) in map {
            if let Some(loc) = value.as_object().and_then(|_| norm_localized(value)) {
                items.as_object_mut().unwrap().insert(effort.clone(), loc);
            }
        }
    }
    let enable = raw
        .get("descriptions")
        .and_then(|d| d.get("enable"))
        .and_then(Value::as_bool)
        == Some(true);
    json!({ "enable": enable, "items": items })
}

fn normalize_model_switch(raw: &Value) -> Value {
    if !raw.is_object() {
        return json!({ "enable": false, "rules": [] });
    }
    let enable = raw.get("enable").and_then(Value::as_bool) == Some(true);
    let mut rules: Vec<Value> = Vec::new();
    if let Some(arr) = raw.get("rules").and_then(Value::as_array) {
        for entry in arr {
            let Some(obj) = entry.as_object() else {
                continue;
            };
            let parse_ids = |v: Option<&Value>| -> Option<Value> {
                match v {
                    Some(Value::String(s)) => Some(Value::String(s.clone())),
                    Some(Value::Array(a)) => {
                        if a.is_empty()
                            || !a.iter().all(|x| x.is_string())
                        {
                            None
                        } else {
                            Some(Value::Array(a.clone()))
                        }
                    }
                    _ => None,
                }
            };
            let (Some(from), Some(to)) = (parse_ids(obj.get("from")), parse_ids(obj.get("to")))
            else {
                continue;
            };
            let session_type_raw = obj.get("session_type").and_then(Value::as_str);
            if session_type_raw.is_some()
                && !matches!(session_type_raw, Some("old") | Some("new") | Some("all"))
            {
                continue;
            }
            let mut hint: Option<Value> = None;
            let mut invalid = false;
            if let Some(h) = obj.get("hint") {
                match norm_localized(h) {
                    Some(v) => hint = Some(v),
                    None => invalid = true,
                }
            }
            let mut warning: Option<Value> = None;
            if let Some(w) = obj.get("warning") {
                match norm_localized(w) {
                    Some(v) => warning = Some(v),
                    None => invalid = true,
                }
            }
            if invalid {
                continue;
            }
            let mut rule = json!({
                "from": from,
                "to": to,
                "session_type": session_type_raw.unwrap_or("all"),
            });
            if let Some(h) = hint {
                rule["hint"] = h;
            }
            if let Some(w) = warning {
                rule["warning"] = w;
            }
            rules.push(rule);
        }
    }
    json!({ "enable": enable, "rules": rules })
}

fn valid_cache_hint_config(raw: &Value) -> bool {
    if raw.get("version").and_then(Value::as_i64) != Some(1) {
        return false;
    }
    let Some(map) = raw.get("config").and_then(Value::as_object) else {
        return false;
    };
    map.values().all(|r| {
        r.get("min_tokens_to_hint").and_then(Value::as_f64).is_some()
            && r.get("cache_duration").and_then(Value::as_f64).is_some()
    })
}

fn format_idle_duration(idle_secs: i64) -> String {
    let minutes = (idle_secs / 60).max(1);
    if minutes < 60 {
        return format!("{minutes}m");
    }
    let hours = minutes / 60;
    if hours < 24 {
        let rest = minutes % 60;
        return if rest == 0 {
            format!("{hours}h")
        } else {
            format!("{hours}h {rest}m")
        };
    }
    let days = hours / 24;
    let rest_h = hours % 24;
    format!("{days}d {rest_h}h")
}

fn semver_valid(v: &str) -> Option<Vec<u64>> {
    let core = v.trim().trim_start_matches('v').split('-').next().unwrap_or("");
    let core = core.split('+').next().unwrap_or("");
    if core.is_empty() {
        return None;
    }
    let mut parts: Vec<u64> = Vec::new();
    for p in core.split('.') {
        if p.is_empty() || !p.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
        parts.push(p.parse::<u64>().ok()?);
    }
    Some(parts)
}

fn semver_lt(a: &str, b: &str) -> Option<bool> {
    let (pa, pb) = (semver_valid(a)?, semver_valid(b)?);
    let n = pa.len().max(pb.len());
    for i in 0..n {
        let (x, y) = (pa.get(i).copied().unwrap_or(0), pb.get(i).copied().unwrap_or(0));
        if x != y {
            return Some(x < y);
        }
    }
    Some(false)
}

fn norm_goal_judge(judge: &Value) -> Option<Value> {
    if !judge.is_object() {
        return None;
    }
    let phase = judge.get("phase").and_then(Value::as_str).unwrap_or("");
    let mode = judge.get("mode").and_then(Value::as_str).unwrap_or("");
    if (phase != "started" && phase != "completed")
        || (mode != "checkin" && mode != "completion")
    {
        return None;
    }
    let mut out = json!({ "phase": phase, "mode": mode });
    if let Some(path) = judge.get("path").and_then(Value::as_str) {
        if path == "subagent" || path == "transcript" {
            out["path"] = Value::String(path.to_string());
        }
    }
    if let Some(ok) = judge.get("ok").and_then(Value::as_bool) {
        out["ok"] = Value::Bool(ok);
    }
    if let Some(impossible) = judge.get("impossible").and_then(Value::as_bool) {
        out["impossible"] = Value::Bool(impossible);
    }
    if let Some(reason) = judge.get("reason").and_then(Value::as_str) {
        out["reason"] = Value::String(reason.to_string());
    }
    let agent_id = judge
        .get("agent_id")
        .and_then(Value::as_str)
        .or_else(|| judge.get("agentId").and_then(Value::as_str));
    if let Some(agent_id) = agent_id {
        out["agent_id"] = Value::String(agent_id.to_string());
    }
    Some(out)
}
