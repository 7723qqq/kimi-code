//! Port of packages/app-core/src/lib/toolText.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use serde_json::{json, Map, Value};

use super::computer_use_tool_name::computerUseToolName;
use super::super::contracts::{translate, Translator};
use super::cron_humanize::humanize_cron_schedule;
use super::is_absolute_local_path::isAbsoluteLocalPath;
use super::normalize_tool_name::normalizeToolName;
use super::path_basename::path_basename;

pub fn pick_str(obj: &Value, fields: &[&str]) -> String {
    for f in fields {
        if let Some(s) = obj.get(*f).and_then(Value::as_str) {
            if !s.trim().is_empty() {
                return s.to_string();
            }
        }
    }
    String::new()
}

const TOOL_LABEL_KEYS: &[(&str, &str)] = &[
    ("read", "tools.label.read"),
    ("bash", "tools.label.bash"),
    ("edit", "tools.label.edit"),
    ("multi_edit", "tools.label.edit"),
    ("write", "tools.label.write"),
    ("grep", "tools.label.grep"),
    ("glob", "tools.label.glob"),
    ("ls", "tools.label.ls"),
    ("web_fetch", "tools.label.web_fetch"),
    ("search", "tools.label.search"),
    ("todo", "tools.label.todo"),
    ("task", "tools.label.task"),
    ("agentswarm", "tools.label.swarm"),
    ("askuserquestion", "tools.label.ask_user"),
    ("exitplanmode", "tools.label.plan"),
    ("creategoal", "tools.label.goal_create"),
    ("getgoal", "tools.label.goal_get"),
    ("setgoalbudget", "tools.label.goal_budget"),
    ("updategoal", "tools.label.goal_update"),
    ("waitfor", "tools.label.waitfor"),
    ("tasklist", "tools.label.task_list"),
    ("taskoutput", "tools.label.task_output"),
    ("taskstop", "tools.label.task_stop"),
    ("croncreate", "tools.label.cron_create"),
    ("cronlist", "tools.label.cron_list"),
    ("crondelete", "tools.label.cron_delete"),
    ("notifyuser", "tools.label.notify_user"),
    ("advisor", "tools.label.advisor"),
    ("skill", "tools.label.skill"),
];

const COMPUTER_USE_LABEL_KEYS: &[(&str, &str)] = &[
    ("get_app_state", "tools.label.computerUse.inspectApp"),
    ("click", "tools.label.computerUse.click"),
    ("press_key", "tools.label.computerUse.pressKey"),
    ("type_text", "tools.label.computerUse.typeText"),
    ("list_apps", "tools.label.computerUse.listApps"),
    ("set_value", "tools.label.computerUse.setValue"),
    ("scroll", "tools.label.computerUse.scroll"),
    ("perform_secondary_action", "tools.label.computerUse.elementAction"),
    ("drag", "tools.label.computerUse.drag"),
    ("select_text", "tools.label.computerUse.selectText"),
    ("paste", "tools.label.computerUse.paste"),
    ("drag_paths", "tools.label.computerUse.dragPaths"),
    ("js", "tools.label.computerUse.js"),
    ("js_reset", "tools.label.computerUse.jsReset"),
    ("js_add_node_module_dir", "tools.label.computerUse.jsAddNodeModuleDir"),
    ("list_windows", "tools.label.computerUse.listWindows"),
    ("activate_window", "tools.label.computerUse.activateWindow"),
    ("get_window", "tools.label.computerUse.getWindow"),
    ("get_window_state", "tools.label.computerUse.getWindowState"),
    ("launch_app", "tools.label.computerUse.launchApp"),
    ("debug_tap", "tools.label.computerUse.debugTap"),
];

fn computer_use_label(t: &Translator<'_>, tool: &str, arg: Option<&str>) -> String {
    let Some((_, key)) = COMPUTER_USE_LABEL_KEYS.iter().find(|(k, _)| *k == tool) else {
        let words = tool.replace('_', " ");
        let words = words.trim();
        let mut chars = words.chars();
        return match chars.next() {
            None => String::new(),
            Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        };
    };
    if tool == "get_app_state" {
        if let Some(arg) = arg {
            if let Some(d) = parseArg(arg) {
                match d.get("mode").and_then(Value::as_str) {
                    Some("image") => return t("tools.label.computerUse.screenshotApp", None),
                    Some("ax") => return t("tools.label.computerUse.readApp", None),
                    _ => {}
                }
            }
        }
    }
    t(key, None)
}

pub fn toolLabel(t: &Translator<'_>, name: &str, arg: Option<&str>) -> String {
    if let Some(computer_use_tool) = computerUseToolName(name) {
        return computer_use_label(t, &computer_use_tool, arg);
    }
    let normalized = normalizeToolName(name);
    if normalized == "croncreate" {
        if let Some(arg) = arg {
            if let Some(d) = parseArg(arg) {
                if d.get("recurring") == Some(&Value::Bool(false)) {
                    return t("tools.label.cron_create_once", None);
                }
            }
        }
    }
    if let Some((_, key)) = TOOL_LABEL_KEYS.iter().find(|(k, _)| *k == normalized) {
        t(key, None)
    } else {
        name.to_string()
    }
}

pub struct ToolChipInput<'a> {
    pub name: &'a str,
    pub arg: &'a str,
    pub output: Option<&'a [String]>,
    pub timing: Option<&'a str>,
    pub status: Option<&'a str>,
}

const SUMMARY_MAX: usize = 80;

fn clip(s: &str, max: usize) -> String {
    let trimmed = s.trim();
    if trimmed.encode_utf16().count() > max {
        let limit = max.saturating_sub(1);
        let mut units = 0usize;
        let mut end = 0usize;
        for (idx, ch) in trimmed.char_indices() {
            let need = ch.len_utf16();
            if units + need > limit {
                break;
            }
            units += need;
            end = idx + ch.len_utf8();
        }
        format!("{}…", &trimmed[..end])
    } else {
        trimmed.to_string()
    }
}

fn is_empty_arg(arg: &str, d: Option<&Map<String, Value>>) -> bool {
    let s = arg.trim();
    if matches!(s, "" | "{}" | "[]" | "null") {
        return true;
    }
    matches!(d, Some(map) if map.is_empty())
}

fn parseArg(arg: &str) -> Option<Map<String, Value>> {
    let s = arg.trim();
    if !s.starts_with('{') {
        return None;
    }
    match serde_json::from_str::<Value>(s) {
        Ok(Value::Object(map)) => Some(map),
        _ => None,
    }
}

fn close_partial_json(s: &str) -> String {
    let mut out = String::new();
    let mut stack: Vec<char> = Vec::new();
    let mut in_str = false;
    let mut escaped = false;
    for ch in s.chars() {
        out.push(ch);
        if in_str {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_str = false;
            }
        } else {
            match ch {
                '"' => in_str = true,
                '{' | '[' => stack.push(ch),
                '}' | ']' => {
                    stack.pop();
                }
                _ => {}
            }
        }
    }
    if in_str {
        if escaped {
            out.pop();
        }
        out.push('"');
    }
    loop {
        let trimmed = out.trim_end();
        if trimmed.ends_with(',') {
            out = trimmed[..trimmed.len() - 1].to_string();
        } else if trimmed.ends_with(':') {
            out = trimmed[..trimmed.len() - 1].to_string();
        } else {
            break;
        }
    }
    for open in stack.into_iter().rev() {
        out.push(if open == '{' { '}' } else { ']' });
    }
    out
}

pub fn parsePartialArg(arg: &str) -> Option<Map<String, Value>> {
    if let Some(complete) = parseArg(arg) {
        return Some(complete);
    }
    let s = arg.trim();
    if !s.starts_with('{') {
        return None;
    }
    let mut ends: Vec<usize> = (1..=s.len()).filter(|i| s.is_char_boundary(*i)).collect();
    ends.reverse();
    for end in ends {
        let candidate = close_partial_json(&s[..end]);
        if let Ok(Value::Object(map)) = serde_json::from_str::<Value>(&candidate) {
            if !map.is_empty() {
                return Some(map);
            }
        }
    }
    None
}

fn str(v: &Value) -> Option<&str> {
    str_value(v)
}

fn num(v: &Value) -> Option<f64> {
    num_value(v)
}

fn str_value(v: &Value) -> Option<&str> {
    v.as_str().filter(|s| !s.is_empty())
}

fn num_value(v: &Value) -> Option<f64> {
    v.as_f64().filter(|n| n.is_finite())
}

fn map_str<'a>(d: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
    d.get(key).and_then(str_value)
}

fn map_num(d: &Map<String, Value>, key: &str) -> Option<f64> {
    d.get(key).and_then(num_value)
}

fn url_host(url: &str) -> String {
    let lower = url.to_ascii_lowercase();
    let rest = if lower.starts_with("http://") {
        &url["http://".len()..]
    } else if lower.starts_with("https://") {
        &url["https://".len()..]
    } else {
        return trim_http_prefix(url).to_string();
    };
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    let host = authority.rsplit('@').next().unwrap_or(authority);
    let after = &rest[authority_end..];
    let path = after.split(['?', '#']).next().unwrap_or("");
    let seg = path.split('/').find(|s| !s.is_empty());
    match seg {
        Some(seg) => format!("{host}/{seg}"),
        None => host.to_string(),
    }
}

fn trim_http_prefix(url: &str) -> &str {
    let lower = url.to_ascii_lowercase();
    if lower.starts_with("http://") {
        &url["http://".len()..]
    } else if lower.starts_with("https://") {
        &url["https://".len()..]
    } else {
        url
    }
}

fn file_path(d: &Map<String, Value>) -> Option<String> {
    for key in ["path", "file_path", "filePath", "filename"] {
        if let Some(s) = map_str(d, key) {
            return Some(s.to_string());
        }
    }
    None
}

fn goal_status_label(t: &Translator<'_>, value: Option<&Value>) -> Option<String> {
    let status = value.and_then(str_value)?;
    let key = match status {
        "active" => Some("status.goalStatusActive"),
        "blocked" => Some("status.goalStatusBlocked"),
        "complete" => Some("status.goalStatusComplete"),
        _ => None,
    };
    Some(match key {
        Some(k) => t(k, None),
        None => status.to_string(),
    })
}

fn goal_budget_summary(t: &Translator<'_>, d: &Map<String, Value>) -> Option<String> {
    let value = map_num(d, "value")?;
    let unit = map_str(d, "unit")?;
    let key = match unit {
        "turns" => Some("tools.goal.turns"),
        "tokens" => Some("tools.goal.tokens"),
        "milliseconds" => Some("tools.goal.milliseconds"),
        "seconds" => Some("tools.goal.seconds"),
        "minutes" => Some("tools.goal.minutes"),
        "hours" => Some("tools.goal.hours"),
        _ => None,
    };
    Some(match key {
        Some(k) => translate(t, k, &[("value", json!(value))]),
        None => translate(
            t,
            "tools.goal.budget",
            &[("value", json!(value)), ("unit", json!(unit))],
        ),
    })
}

const COMPUTER_USE_SILENT_TOOLS: &[&str] = &["list_apps", "js_reset", "js_add_node_module_dir"];
const COMPUTER_USE_VALUE_ARGS: &[&str] = &[
    "ax_filter", "keys", "key", "text", "value", "action", "url", "query", "title", "name", "path",
];

fn one_line(v: Option<&Value>) -> Option<String> {
    let s = v.and_then(str_value)?;
    let joined = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if joined.is_empty() {
        None
    } else {
        Some(joined)
    }
}

fn computer_use_text(v: Option<&Value>) -> Option<String> {
    let text = one_line(v)?;
    if text.starts_with('{') || text.starts_with('[') {
        None
    } else {
        Some(text)
    }
}

fn computer_use_button(t: &Translator<'_>, d: &Map<String, Value>) -> Option<String> {
    let button = map_str(d, "button").or_else(|| map_str(d, "mouse_button"));
    match button {
        Some("right") => Some(t("tools.summary.computerUse.rightButton", None)),
        Some("middle") => Some(t("tools.summary.computerUse.middleButton", None)),
        _ => None,
    }
}

fn computer_use_scroll(t: &Translator<'_>, d: &Map<String, Value>) -> Option<String> {
    let page = (map_num(d, "page").unwrap_or(0.0)).round() as i64;
    if page == 0 {
        return None;
    }
    let key = if page > 0 { "scrollUp" } else { "scrollDown" };
    Some(translate(
        t,
        &format!("tools.summary.computerUse.{key}"),
        &[("count", json!(page.abs()))],
    ))
}

fn computer_use_details(t: &Translator<'_>, tool: &str, d: &Map<String, Value>) -> Vec<String> {
    match tool {
        "click" => {
            let mut out = Vec::new();
            out.push(computer_use_button(t, d));
            if let Some(count) = map_num(d, "count") {
                if count > 1.0 {
                    out.push(Some(format!("×{}", count.round() as i64)));
                }
            }
            out.into_iter().flatten().collect()
        }
        "scroll" => computer_use_scroll(t, d).into_iter().collect(),
        "drag_paths" => match d.get("paths").and_then(Value::as_array) {
            Some(paths) if !paths.is_empty() => vec![translate(
                t,
                "tools.summary.computerUse.paths",
                &[("count", json!(paths.len()))],
            )],
            _ => Vec::new(),
        },
        _ => Vec::new(),
    }
}

fn computer_use_summary(t: &Translator<'_>, tool: &str, d: &Map<String, Value>) -> String {
    if COMPUTER_USE_SILENT_TOOLS.contains(&tool) {
        return String::new();
    }
    if tool == "js" {
        let code = map_str(d, "code").unwrap_or("");
        let trimmed = code.lines().map(str::trim).find(|l| !l.is_empty());
        return trimmed
            .and_then(|line| computer_use_text(Some(&Value::String(line.to_string()))))
            .unwrap_or_default();
    }
    let mut parts: Vec<String> = Vec::new();
    if let Some(app) = computer_use_text(d.get("app")) {
        parts.push(app);
    }
    if tool != "paste" {
        for key in COMPUTER_USE_VALUE_ARGS {
            if let Some(v) = computer_use_text(d.get(*key)) {
                parts.push(v);
            }
        }
    }
    parts.extend(computer_use_details(t, tool, d));
    parts.join(" · ")
}

fn computer_use_tool_summary(t: &Translator<'_>, tool: &str, arg: &str, full: bool) -> String {
    if let Some(d) = parseArg(arg) {
        return if full {
            String::new()
        } else {
            clip(&computer_use_summary(t, tool, &d), SUMMARY_MAX)
        };
    }
    let text = arg
        .trim_start_matches('·')
        .trim_start()
        .trim()
        .to_string();
    if text == "null" || text.starts_with('{') || text.starts_with('[') || text.starts_with('"') {
        return String::new();
    }
    if full {
        text
    } else {
        clip(&text, SUMMARY_MAX)
    }
}

const COMPUTER_USE_FIELD_KEYS: &[(&str, &str)] = &[
    ("app", "app"), ("pid", "pid"), ("window_id", "windowId"), ("include_screenshot", "includeScreenshot"),
    ("screenshot_id", "screenshotId"), ("mode", "mode"), ("screenshot_detail", "screenshotDetail"),
    ("ax_filter", "axFilter"), ("index", "index"), ("x", "x"), ("y", "y"), ("from_x", "fromX"),
    ("from_y", "fromY"), ("to_x", "toX"), ("to_y", "toY"), ("button", "button"),
    ("mouse_button", "mouseButton"), ("channel", "channel"), ("count", "count"), ("hold_ms", "holdMs"),
    ("steps", "steps"), ("keys", "keys"), ("activate", "activate"), ("text", "text"), ("clear", "clear"),
    ("submit", "submit"), ("format", "format"), ("value", "value"), ("action", "action"), ("page", "page"),
    ("dx", "dx"), ("dy", "dy"), ("start", "start"), ("length", "length"), ("prefix", "prefix"),
    ("suffix", "suffix"), ("selection", "selection"), ("paths", "paths"),
    ("abort_if_cursor_in_window", "abortIfCursorInWindow"), ("code", "code"), ("timeout_ms", "timeoutMs"),
    ("additional_window_ids", "additionalWindowIds"), ("include_text", "includeText"),
    ("running_only", "runningOnly"), ("snapshot_id", "snapshotId"), ("rect", "rect"),
    ("disable_diff", "disableDiff"), ("limit", "limit"), ("offset", "offset"),
    ("allow_foreground_fallback", "allowForegroundFallback"), ("hover_ms", "hoverMs"),
    ("verify_after", "verifyAfter"), ("step_ms", "stepMs"), ("autosubmit", "autosubmit"),
    ("path", "path"), ("seconds", "seconds"),
];

pub struct ToolArgField {
    pub key: String,
    pub label: String,
    pub value: String,
}

fn computer_use_field_value(t: &Translator<'_>, key: &str, value: &Value) -> String {
    match value {
        Value::Bool(b) => t(
            &format!("tools.field.computerUseValue.{}", if *b { "yes" } else { "no" }),
            None,
        ),
        Value::String(s) => {
            let mapped = match (key, s.as_str()) {
                ("mode", "full") => Some("modeFull"),
                ("mode", "image") => Some("modeImage"),
                ("mode", "ax") => Some("modeAx"),
                ("button" | "mouse_button", "left") => Some("buttonLeft"),
                ("button" | "mouse_button", "right") => Some("buttonRight"),
                ("button" | "mouse_button", "middle") => Some("buttonMiddle"),
                ("screenshot_detail", "standard") => Some("detailStandard"),
                ("screenshot_detail", "high") => Some("detailHigh"),
                ("selection", "text") => Some("selectionText"),
                ("selection", "cursor_before") => Some("selectionCursorBefore"),
                ("selection", "cursor_after") => Some("selectionCursorAfter"),
                _ => None,
            };
            match mapped {
                Some(k) => t(&format!("tools.field.computerUseValue.{k}"), None),
                None => s.clone(),
            }
        }
        Value::Number(n) => {
            if key == "page" {
                let page = n.as_f64().unwrap_or(0.0);
                if page != 0.0 {
                    let direction = if page > 0.0 { "scrollUp" } else { "scrollDown" };
                    return translate(
                        t,
                        &format!("tools.summary.computerUse.{direction}"),
                        &[("count", json!(page.abs()))],
                    );
                }
            }
            if key == "index" {
                return format!("#{n}");
            }
            n.to_string()
        }
        Value::Array(items) if items.iter().all(Value::is_string) => items
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join("\n"),
        Value::Object(_) | Value::Array(_) => {
            serde_json::to_string_pretty(value).unwrap_or_else(|_| value.to_string())
        }
        Value::Null => "null".to_string(),
    }
}

pub fn computerUseArgFields(t: &Translator<'_>, name: &str, arg: &str) -> Vec<ToolArgField> {
    if computerUseToolName(name).is_none() {
        return Vec::new();
    }
    let Some(d) = parseArg(arg) else {
        return Vec::new();
    };
    let present = |v: &Value| !v.is_null() && !matches!(v, Value::String(s) if s.is_empty());
    let known: Vec<&str> = COMPUTER_USE_FIELD_KEYS
        .iter()
        .map(|(k, _)| *k)
        .filter(|k| d.get(*k).is_some_and(present))
        .collect();
    let unknown: Vec<&str> = d
        .keys()
        .map(String::as_str)
        .filter(|k| !COMPUTER_USE_FIELD_KEYS.iter().any(|(known, _)| known == k))
        .filter(|k| d.get(*k).is_some_and(present))
        .collect();
    known
        .into_iter()
        .chain(unknown)
        .map(|key| {
            let label_key = COMPUTER_USE_FIELD_KEYS
                .iter()
                .find(|(k, _)| *k == key)
                .map(|(_, label)| *label);
            ToolArgField {
                key: key.to_string(),
                label: match label_key {
                    Some(label) => t(&format!("tools.field.computerUse.{label}"), None),
                    None => key.to_string(),
                },
                value: computer_use_field_value(t, key, d.get(key).unwrap_or(&Value::Null)),
            }
        })
        .collect()
}

pub fn toolSummary(t: &Translator<'_>, name: &str, arg: &str, full: bool) -> String {
    if let Some(tool) = computerUseToolName(name) {
        return computer_use_tool_summary(t, &tool, arg, full);
    }
    let c = |s: &str, max: usize| {
        if full {
            s.trim().to_string()
        } else {
            clip(s, max)
        }
    };
    let d = parseArg(arg);
    if !full && is_empty_arg(arg, d.as_ref()) {
        return String::new();
    }
    let fallback = || c(arg.trim_start_matches('·').trim_start(), SUMMARY_MAX);
    let Some(d) = d else {
        return fallback();
    };
    match normalizeToolName(name).as_str() {
        "read" => {
            let Some(path) = file_path(&d) else {
                return fallback();
            };
            let start = map_num(&d, "offset")
                .or_else(|| map_num(&d, "line_start"))
                .or_else(|| map_num(&d, "start_line"));
            let len = map_num(&d, "limit").or_else(|| map_num(&d, "length"));
            let end = map_num(&d, "line_end").or_else(|| map_num(&d, "end_line")).or_else(|| {
                match (start, len) {
                    (Some(s), Some(l)) => Some(s + l),
                    _ => None,
                }
            });
            let fmt_num = |n: f64| {
                if n.fract() == 0.0 {
                    format!("{}", n as i64)
                } else {
                    n.to_string()
                }
            };
            match (start, end) {
                (Some(s), Some(e)) => c(&format!("{path}:{}-{}", fmt_num(s), fmt_num(e)), SUMMARY_MAX),
                (Some(s), None) => c(&format!("{path}:{}", fmt_num(s)), SUMMARY_MAX),
                _ => c(&path, SUMMARY_MAX),
            }
        }
        "readmediafile" => match file_path(&d) {
            Some(path) => c(&path, SUMMARY_MAX),
            None => fallback(),
        },
        "write" => match file_path(&d) {
            Some(path) => c(&format!("{path}  {}", t("tools.chip.created", None)), SUMMARY_MAX),
            None => fallback(),
        },
        "edit" | "multi_edit" => match file_path(&d) {
            Some(path) => c(&path, SUMMARY_MAX),
            None => fallback(),
        },
        "bash" => match map_str(&d, "command").or_else(|| map_str(&d, "cmd")).or_else(|| map_str(&d, "script")) {
            Some(cmd) => cmd.trim().to_string(),
            None => fallback(),
        },
        "grep" | "search" => {
            let pattern = map_str(&d, "pattern").or_else(|| map_str(&d, "query")).or_else(|| map_str(&d, "regex"));
            let path = map_str(&d, "path").or_else(|| map_str(&d, "glob")).or_else(|| map_str(&d, "include"));
            if let (Some(pattern), Some(path)) = (pattern, path) {
                return c(
                    &translate(
                        t,
                        "tools.summary.inScope",
                        &[("value", json!(pattern)), ("scope", json!(path))],
                    ),
                    SUMMARY_MAX,
                );
            }
            match pattern {
                Some(p) => c(p, SUMMARY_MAX),
                None => fallback(),
            }
        }
        "glob" => {
            let pattern = map_str(&d, "pattern").or_else(|| map_str(&d, "glob")).or_else(|| map_str(&d, "query"));
            let path = map_str(&d, "path").or_else(|| map_str(&d, "cwd"));
            if let (Some(pattern), Some(path)) = (pattern, path) {
                return c(
                    &translate(
                        t,
                        "tools.summary.inScope",
                        &[("value", json!(pattern)), ("scope", json!(path))],
                    ),
                    SUMMARY_MAX,
                );
            }
            if let Some(p) = pattern {
                c(p, SUMMARY_MAX)
            } else if let Some(p) = map_str(&d, "path") {
                c(p, SUMMARY_MAX)
            } else {
                fallback()
            }
        }
        "ls" => {
            let dir = map_str(&d, "path")
                .or_else(|| map_str(&d, "dir"))
                .or_else(|| map_str(&d, "directory"))
                .or_else(|| map_str(&d, "cwd"));
            match dir {
                Some(dir) => c(dir, SUMMARY_MAX),
                None => fallback(),
            }
        }
        "web_fetch" => {
            let url = map_str(&d, "url").or_else(|| map_str(&d, "uri"));
            match url {
                Some(url) => c(&url_host(url), SUMMARY_MAX),
                None => fallback(),
            }
        }
        "todo" | "task" => {
            let label = map_str(&d, "description")
                .or_else(|| map_str(&d, "title"))
                .or_else(|| map_str(&d, "prompt"))
                .or_else(|| map_str(&d, "name"))
                .or_else(|| map_str(&d, "subagent_type"));
            if let Some(label) = label {
                return c(label, SUMMARY_MAX);
            }
            let items = d
                .get("todos")
                .and_then(Value::as_array)
                .or_else(|| d.get("items").and_then(Value::as_array));
            if let Some(items) = items {
                return c(
                    &translate(t, "tools.chip.todos", &[("count", json!(items.len()))]),
                    SUMMARY_MAX,
                );
            }
            fallback()
        }
        "creategoal" => {
            if full {
                return fallback();
            }
            let objective = map_str(&d, "objective");
            let criterion = map_str(&d, "completionCriterion");
            if let (Some(objective), Some(criterion)) = (objective, criterion) {
                return c(
                    &translate(
                        t,
                        "tools.goal.objectiveWithCriterion",
                        &[("objective", json!(objective)), ("criterion", json!(criterion))],
                    ),
                    SUMMARY_MAX,
                );
            }
            match objective {
                Some(o) => c(o, SUMMARY_MAX),
                None => fallback(),
            }
        }
        "getgoal" => {
            if full {
                fallback()
            } else {
                String::new()
            }
        }
        "setgoalbudget" => {
            if full {
                return fallback();
            }
            match goal_budget_summary(t, &d) {
                Some(summary) => c(&summary, SUMMARY_MAX),
                None => fallback(),
            }
        }
        "updategoal" => {
            if full {
                return fallback();
            }
            match goal_status_label(t, d.get("status")) {
                Some(status) => c(
                    &translate(t, "tools.goal.status", &[("status", json!(status))]),
                    SUMMARY_MAX,
                ),
                None => fallback(),
            }
        }
        "croncreate" => {
            if full {
                return fallback();
            }
            let Some(cron) = map_str(&d, "cron") else {
                return fallback();
            };
            let recurring = d.get("recurring") != Some(&Value::Bool(false));
            match humanize_cron_schedule(cron, recurring) {
                Some(human) if !human.is_empty() => c(&human, SUMMARY_MAX),
                Some(_) => String::new(),
                None => c("", SUMMARY_MAX),
            }
        }
        "crondelete" => {
            if full {
                fallback()
            } else {
                String::new()
            }
        }
        "skill" => {
            let skill = map_str(&d, "skill").or_else(|| map_str(&d, "name"));
            let Some(skill) = skill else {
                return fallback();
            };
            let args = map_str(&d, "args");
            if full {
                match args {
                    Some(args) => format!("{skill}\n{args}"),
                    None => skill.to_string(),
                }
            } else {
                match args {
                    Some(args) => c(&format!("{skill} · {args}"), SUMMARY_MAX),
                    None => c(skill, SUMMARY_MAX),
                }
            }
        }
        _ => fallback(),
    }
}

const ACTIVITY_FILE_KINDS: &[&str] = &["read", "write", "edit", "multi_edit"];

pub fn activityToolSummary(t: &Translator<'_>, name: &str, arg: &str, full: bool) -> String {
    let parsed = parseArg(arg);
    let d = parsed.clone().or_else(|| parsePartialArg(arg));
    let summary_arg = if parsed.is_some() || d.is_none() {
        arg.to_string()
    } else {
        serde_json::to_string(&d.as_ref().map(|m| Value::Object(m.clone())).unwrap_or(Value::Null))
            .unwrap_or_else(|_| arg.to_string())
    };
    if let Some(d) = d.as_ref() {
        if ACTIVITY_FILE_KINDS.contains(&normalizeToolName(name).as_str()) {
            if let Some(path) = file_path(d) {
                let full_summary = toolSummary(t, name, &summary_arg, true);
                if full {
                    return full_summary;
                }
                let short_path = if isAbsoluteLocalPath(&path) {
                    path_basename(&path)
                } else {
                    path.clone()
                };
                if let Some(index) = full_summary.find(&path) {
                    let replaced = format!(
                        "{}{}{}",
                        &full_summary[..index],
                        short_path,
                        &full_summary[index + path.len()..]
                    );
                    return clip(&replaced, SUMMARY_MAX);
                }
            }
        }
    }
    let summary = toolSummary(t, name, &summary_arg, full);
    let fallback = if full {
        summary_arg.trim().to_string()
    } else {
        clip(summary_arg.trim_start_matches('·').trim_start(), SUMMARY_MAX)
    };
    let trimmed = summary.trim_start();
    if summary == fallback && (trimmed.starts_with('{') || trimmed.starts_with('[') || trimmed.starts_with('"')) {
        String::new()
    } else {
        summary
    }
}

fn extract_count(line: &str, sign_a: char, sign_b: Option<char>) -> Option<i64> {
    for (i, ch) in line.char_indices() {
        let matches = ch == sign_a || sign_b == Some(ch);
        if matches {
            let rest = &line[i + ch.len_utf8()..];
            let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
            if !digits.is_empty() {
                if let Ok(n) = digits.parse::<i64>() {
                    return Some(n);
                }
            }
        }
    }
    None
}

fn find_added_and_removed(line: &str) -> Option<(i64, i64)> {
    let plus_idx = line.find('+')?;
    let added: String = line[plus_idx + 1..].chars().take_while(|c| c.is_ascii_digit()).collect();
    if added.is_empty() {
        return None;
    }
    let rest = &line[plus_idx + 1 + added.len()..];
    let removed = extract_count(rest, '-', Some('−'))?;
    Some((added.parse().ok()?, removed))
}

pub fn toolChip(t: &Translator<'_>, tool: &ToolChipInput<'_>) -> String {
    match normalizeToolName(tool.name).as_str() {
        "bash" => tool.timing.unwrap_or("").to_string(),
        "read" => match tool.output {
            Some(output) if !output.is_empty() => {
                translate(t, "tools.chip.lines", &[("count", json!(output.len()))])
            }
            _ => String::new(),
        },
        "edit" | "multi_edit" | "write" => {
            if let Some(output) = tool.output {
                for line in output {
                    if let Some((added, removed)) = find_added_and_removed(line) {
                        return format!("+{added} −{removed}");
                    }
                }
                if let Some(summary) = output.iter().find(|l| l.chars().any(|c| c.is_ascii_digit())) {
                    let add = summary
                        .find('+')
                        .and_then(|idx| {
                            let digits: String = summary[idx + 1..].chars().take_while(|c| c.is_ascii_digit()).collect();
                            digits.parse::<i64>().ok()
                        });
                    let rem = extract_count(summary, '-', Some('−'));
                    if add.is_some() || rem.is_some() {
                        let mut parts: Vec<String> = Vec::new();
                        if let Some(a) = add {
                            parts.push(format!("+{a}"));
                        }
                        if let Some(r) = rem {
                            parts.push(format!("−{r}"));
                        }
                        return parts.join(" ");
                    }
                }
                if tool.status == Some("ok") {
                    return t("tools.chip.edited", None);
                }
            }
            String::new()
        }
        "grep" | "search" => match tool.output {
            Some(output) if !output.is_empty() => {
                translate(t, "tools.chip.results", &[("count", json!(output.len()))])
            }
            _ => String::new(),
        },
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use crate::prelude::json;
    use super::*;
    use crate::packages::app_core::src::contracts::noop_translator;

    #[core::prelude::v1::test]
    fn parses_complete_and_partial_args() {
        assert_eq!(parseArg("{\"a\":1}").unwrap()["a"], json!(1));
        assert!(parseArg("[1]").is_none());
        let partial = parsePartialArg("{\"path\":\"foo/bar").unwrap();
        assert_eq!(partial["path"], json!("foo/bar"));
        let partial2 = parsePartialArg("{\"a\":1,\"b\":").unwrap();
        assert_eq!(partial2["a"], json!(1));
    }

    #[core::prelude::v1::test]
    fn summarizes_known_tools() {
        let t: &Translator<'_> = &noop_translator;
        assert_eq!(toolSummary(t, "read", "{\"path\":\"a.rs\",\"offset\":3,\"limit\":5}", false), "a.rs:3-8");
        assert_eq!(toolSummary(t, "bash", "{\"command\":\" ls -la \"}", false), "ls -la");
        assert_eq!(toolSummary(t, "web_fetch", "{\"url\":\"https://example.com/a/b\"}", false), "example.com/a");
        assert!(toolSummary(t, "getgoal", "{}", false).is_empty());
        assert_eq!(activityToolSummary(t, "read", "{\"path\":\"/tmp/x/a.rs\"}", false), "a.rs");
        assert_eq!(
            toolLabel(t, "mcp__kimi-cu__get_app_state", Some("{\"mode\":\"image\"}")),
            "tools.label.computerUse.screenshotApp"
        );
        let outputs = vec!["a".to_string(), "b".to_string()];
        let chip = toolChip(
            t,
            &ToolChipInput { name: "read", arg: "", output: Some(&outputs), timing: None, status: None },
        );
        assert_eq!(chip, "tools.chip.lines");
    }
}