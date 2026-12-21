//! KAP daemon client calls (daemon/client.ts).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::api::*;
use crate::prelude::*;
use crate::pathEncoding::*;
use crate::prelude::*;
use crate::prelude::*;
use crate::prelude::*;
use crate::prelude::*;
use crate::hostRouting;
use crate::conversation;
use crate::formatTokens;
use crate::i18n;
use crate::promptId;
use portable_pty::{native_pty_system, CommandBuilder, MasterPty, PtySize};

pub const SESSION_OCCUPIED_CODE: i64 = 40931;
pub const MAX_UPLOAD_BYTES: u64 = 100 * 1024 * 1024;

pub fn fetch_settings_section(
    http: &Http,
    section: &str,
    current_session: &Option<String>,
) -> Result<Value, String> {
    if let Some(pid) = section.strip_prefix("provider_detail:") {
        return http.request(
            "GET",
            &format!("/api/v1/providers/{}", url_escape_segment(pid)),
            None,
        );
    }
    Ok(match section {
        "account" => json!({
            "userinfo": req_or_error(http, "GET", "/api/v1/oauth/userinfo"),
            "usage": req_or_error(http, "GET", "/api/v1/oauth/usage"),
            "workspaces": req_or_error(http, "GET", "/api/v1/oauth/workspaces"),
            "login": req_or_error(http, "GET", "/api/v1/oauth/login"),
            "auth": req_or_error(http, "GET", "/api/v1/auth"),
            "region": req_or_error(http, "GET", "/api/v1/oauth/region"),
        }),
        "providers" => json!({
            "providers": req_or_error(http, "GET", "/api/v1/providers"),
            "catalog": req_or_error(http, "GET", "/api/v1/catalog/providers"),
            "config": req_or_error(http, "GET", "/api/v1/config"),
            "models": req_or_error(http, "GET", "/api/v1/models"),
        }),
        "mcp" => json!({
            "servers": req_or_error(http, "GET", "/api/v1/mcp/servers"),
            "auth_statuses": req_or_error(http, "GET", "/api/v1/mcp/auth-statuses?verify=false"),
        }),
        "plugins" => json!({
            "plugins": req_or_error(http, "GET", "/api/v1/plugins"),
            "marketplace": req_or_error(http, "GET", "/api/v1/plugins/marketplace"),
            "commands": req_or_error(http, "GET", "/api/v1/plugins/commands"),
        }),
        "worktrees" => json!({
            "list": req_or_error(http, "GET", "/api/v1/worktrees"),
        }),
        "general" => std::thread::scope(|scope| {
            let h1 = scope.spawn(|| req_or_error(http, "GET", "/api/v1/config"));
            let h2 = scope.spawn(|| req_or_error(http, "GET", "/api/v1/meta"));
            let h3 = scope.spawn(|| req_or_error(http, "GET", "/api/v1/locale"));
            json!({
                "config": h1.join().unwrap_or_else(|_| json!({ "error": "config fetch panicked" })),
                "meta": h2.join().unwrap_or_else(|_| json!({ "error": "meta fetch panicked" })),
                "locale": h3.join().unwrap_or_else(|_| json!({ "error": "locale fetch panicked" })),
                "local": read_local_json("desktop-prefs.json"),
                "endpoint": http.addr.clone(),
            })
        }),
        "agent" => std::thread::scope(|scope| {
            let h1 = scope.spawn(|| req_or_error(http, "GET", "/api/v1/config"));
            let h2 = scope.spawn(|| req_or_error(http, "GET", "/api/v1/models"));
            let h3 = scope.spawn(|| req_or_error(http, "GET", "/api/v1/tools/catalog"));
            let h4 = scope.spawn(|| req_or_error(http, "GET", "/api/v1/fs:home"));
            let h5 = scope.spawn(|| req_or_error(http, "GET", "/api/v1/hosts"));
            json!({
                "config": h1.join().unwrap_or_else(|_| json!({ "error": "config fetch panicked" })),
                "models": h2.join().unwrap_or_else(|_| json!({ "error": "models fetch panicked" })),
                "tools": h3.join().unwrap_or_else(|_| json!({ "error": "tools fetch panicked" })),
                "home": h4.join().unwrap_or_else(|_| json!({ "error": "home fetch panicked" })),
                "hosts": h5.join().unwrap_or_else(|_| json!({ "error": "hosts fetch panicked" })),
                "local": read_local_json("desktop-prefs.json"),
            })
        }),
        "advanced" => std::thread::scope(|scope| {
            let h1 = scope.spawn(|| req_or_error(http, "GET", "/api/v1/meta"));
            let h2 = scope.spawn(|| req_or_error(http, "GET", "/api/v1/config"));
            json!({
                "meta": h1.join().unwrap_or_else(|_| json!({ "error": "meta fetch panicked" })),
                "config": h2.join().unwrap_or_else(|_| json!({ "error": "config fetch panicked" })),
                "local": read_local_json("desktop-prefs.json"),
                "endpoint": http.addr.clone(),
            })
        }),
        "lab" => std::thread::scope(|scope| {
            let h1 = scope.spawn(|| req_or_error(http, "GET", "/api/v1/meta"));
            let h2 = scope.spawn(|| req_or_error(http, "GET", "/api/v1/config"));
            json!({
                "meta": h1.join().unwrap_or_else(|_| json!({ "error": "meta fetch panicked" })),
                "config": h2.join().unwrap_or_else(|_| json!({ "error": "config fetch panicked" })),
            })
        }),
        "archived" => std::thread::scope(|scope| {
            let h1 = scope.spawn(|| {
                let mut all_items: Vec<Value> = Vec::new();
                let mut page_token: Option<String> = None;
                for _ in 0..10 {
                    let path = match &page_token {
                        Some(t) => format!(
                            "/api/v1/sessions?archived=true&page_size=100&hosts=include&page_token={}",
                            url_escape_segment(t)
                        ),
                        None => "/api/v1/sessions?archived=true&page_size=100&hosts=include".to_string(),
                    };
                    let page = req_or_error(http, "GET", &path);
                    let Some(items) = page.get("items").and_then(Value::as_array) else {
                        break;
                    };
                    all_items.extend(items.iter().cloned());
                    page_token = page
                        .get("next_page_token")
                        .and_then(Value::as_str)
                        .filter(|x| !x.is_empty())
                        .map(|x| x.to_string());
                    if page_token.is_none() {
                        break;
                    }
                }
                Value::Array(all_items)
            });
            let h2 = scope.spawn(|| req_or_error(http, "GET", "/api/v1/workspaces?hosts=include"));
            let workspaces = h2.join().unwrap_or_else(|_| json!({ "items": [] }));
            remember_workspace_hosts(http, &workspaces);
            json!({
                "items": h1.join().unwrap_or_else(|_| json!({ "error": "archived fetch panicked" })),
                "workspaces": workspaces,
            })
        }),
        "sessionAdmin" => std::thread::scope(|scope| {
            let h1 = scope.spawn(|| {
                let mut all_items: Vec<Value> = Vec::new();
                let mut page_token: Option<String> = None;
                for _ in 0..10 {
                    let path = match &page_token {
                        Some(t) => format!(
                            "/api/v1/sessions?archived=all&page_size=100&hosts=include&page_token={}",
                            url_escape_segment(t)
                        ),
                        None => "/api/v1/sessions?archived=all&page_size=100&hosts=include".to_string(),
                    };
                    let page = req_or_error(http, "GET", &path);
                    let Some(items) = page.get("items").and_then(Value::as_array) else {
                        break;
                    };
                    all_items.extend(items.iter().cloned());
                    page_token = page
                        .get("next_page_token")
                        .and_then(Value::as_str)
                        .filter(|x| !x.is_empty())
                        .map(|x| x.to_string());
                    if page_token.is_none() {
                        break;
                    }
                }
                Value::Array(all_items)
            });
            let h2 = scope.spawn(|| req_or_error(http, "GET", "/api/v1/workspaces?hosts=include"));
            let workspaces = h2.join().unwrap_or_else(|_| json!({ "items": [] }));
            remember_workspace_hosts(http, &workspaces);
            json!({
                "items": h1.join().unwrap_or_else(|_| json!({ "error": "sessionAdmin fetch panicked" })),
                "workspaces": workspaces,
            })
        }),
        "browser" => {
            let electron_state = electron_ui_state_path()
                .and_then(|path| std::fs::read_to_string(path).ok())
                .and_then(|text| serde_json::from_str::<Value>(&text).ok())
                .unwrap_or_else(|| json!({}));
            let history_raw = electron_state
                .get("browserHistory")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let downloads_raw = electron_state
                .get("browserDownloads")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let records = json!({
                "history": bounded_browser_records(&history_raw, true),
                "downloads": bounded_browser_records(&downloads_raw, false),
            });
            let mut local = read_local_json("browser-prefs.json");
            if let Some(obj) = local.as_object_mut() {
                let put = |lk: &str, value: Value, obj: &mut serde_json::Map<String, Value>| {
                    if !obj.contains_key(lk) {
                        obj.insert(lk.to_string(), value);
                    }
                };
                if let Some(v) = electron_state.get("browserAgentControl") {
                    let value = Value::Bool(v.as_bool() != Some(false));
                    put("agentControl", value, obj);
                }
                if let Some(v) = electron_state.get("browserSubagentControl") {
                    let value = Value::Bool(v.as_bool() == Some(true));
                    put("subagentControl", value, obj);
                }
                if let Some(v) = electron_state.get("browserAgentLocalFiles") {
                    let value = Value::Bool(v.as_bool() == Some(true));
                    put("agentLocalFiles", value, obj);
                }
                if let Some(v) = electron_state.get("browserSearchEngine") {
                    let engine = match v.as_str() {
                        Some(s) if ["google", "bing", "duckduckgo", "baidu"].contains(&s) => s,
                        _ => "google",
                    };
                    put("searchEngine", Value::String(engine.to_string()), obj);
                }
                if let Some(v) = electron_state.get("browserAutoplay") {
                    let value = if v.as_str() == Some("allow") { "allow" } else { "block" };
                    put("autoplay", Value::String(value.to_string()), obj);
                }
                if let Some(v) = electron_state.get("browserSound") {
                    let value = if v.as_str() == Some("on") { "on" } else { "muted" };
                    put("sound", Value::String(value.to_string()), obj);
                }
                if let Some(v) = electron_state.get("browserAskWhereToSave") {
                    let value = Value::Bool(v.as_bool() != Some(false));
                    put("askWhereToSave", value, obj);
                }
                if let Some(v) = electron_state.get("browserDefaultZoomFactor") {
                    let zoom = match v.as_f64() {
                        Some(z) if z.is_finite() && (0.5..=2.0).contains(&z) => z,
                        _ => 1.0,
                    };
                    put("defaultZoomFactor", json!(zoom), obj);
                }
                if let Some(v) = electron_state.get("browserCustomUserAgent") {
                    let value = match v.as_str() {
                        Some(s) if is_valid_custom_ua(s) => Value::String(s.to_string()),
                        _ => Value::Null,
                    };
                    put("customUserAgent", value, obj);
                }
                if let Some(v) = electron_state.get("browserUserAgentPresets") {
                    let mut presets: Vec<Value> = Vec::new();
                    let mut seen: Vec<String> = Vec::new();
                    if let Some(arr) = v.as_array() {
                        for entry in arr {
                            if presets.len() >= 20 {
                                break;
                            }
                            let Some(entry_obj) = entry.as_object() else {
                                continue;
                            };
                            let valid_name = entry_obj
                                .get("name")
                                .and_then(Value::as_str)
                                .filter(|name| {
                                    let count = name.chars().count();
                                    count >= 1
                                        && count <= 60
                                        && !name.chars().any(|c| (c as u32) < 0x20 || (c as u32) == 0x7f)
                                        && name.chars().next().map(|c| c > ' ').unwrap_or(false)
                                        && name.chars().last().map(|c| c > ' ').unwrap_or(false)
                                });
                            let (Some(name), Some(ua)) = (
                                valid_name,
                                entry_obj
                                    .get("value")
                                    .and_then(Value::as_str)
                                    .filter(|s| is_valid_custom_ua(s)),
                            ) else {
                                continue;
                            };
                            let key = name.trim().to_lowercase();
                            if seen.contains(&key) {
                                continue;
                            }
                            seen.push(key);
                            presets.push(json!({ "name": name, "value": ua }));
                        }
                    }
                    put("userAgentPresets", Value::Array(presets), obj);
                }
                if let Some(v) = electron_state.get("browserAgentDownloadDirectory") {
                    if let Some(dir) = v
                        .as_str()
                        .filter(|s| !s.is_empty() && s.chars().count() <= 4096)
                    {
                        put("agentDownloadDirectory", Value::String(dir.to_string()), obj);
                    }
                }
                if let Some(v) = electron_state.get("browserAgentDownloadLimitBytes") {
                    if v.is_null() {
                        put("agentDownloadLimitBytes", Value::Null, obj);
                    } else if let Some(n) = v.as_u64().filter(|n| *n >= 1 && *n <= 9_007_199_254_740_991) {
                        put("agentDownloadLimitBytes", json!(n), obj);
                    }
                }
            }
            json!({ "local": local, "records": records })
        }
        "shortcuts" => json!({
            "defaults": shortcut_defaults(),
            "overrides": read_local_json("shortcut-overrides.json"),
        }),
        "skills" => match current_session {
            Some(sid) => req_or_error(http, "GET", &format!("/api/v1/sessions/{sid}/skills")),
            None => json!({ "error": "未选择会话" }),
        },
        "workspaces" => {
            let data = req_or_error(http, "GET", "/api/v1/workspaces?hosts=include");
            remember_workspace_hosts(http, &data);
            data
        }
        "hosts" => json!({
            "hosts": req_or_error(http, "GET", "/api/v1/hosts"),
            "ssh_hosts": req_or_error(http, "GET", "/api/v1/hosts:ssh-hosts"),
        }),
        "remote" => json!({
            "status": req_or_error(http, "GET", "/api/v1/remote-control"),
            "devices": req_or_error(http, "GET", "/api/v1/remote-control/devices"),
        }),
        "capabilities" => req_or_error(http, "GET", "/api/v1/capabilities"),
        "tools" => req_or_error(http, "GET", "/api/v1/tools/catalog"),
        "config" => req_or_error(http, "GET", "/api/v1/config"),
        "locale" => req_or_error(http, "GET", "/api/v1/locale"),
        "superagent" => std::thread::scope(|scope| {
            let handles: Vec<(&'static str, std::thread::ScopedJoinHandle<'_, Value>)> = [
                ("status", "/api/v1/superagent/status"),
                ("policy", "/api/v1/superagent/policy"),
                ("tickets", "/api/v1/superagent/tickets"),
                ("spaces", "/api/v1/superagent/spaces"),
                ("sources", "/api/v1/superagent/sources"),
                ("evaluations", "/api/v1/superagent/evaluations?limit=20"),
                ("health", "/api/v1/superagent/health"),
            ]
            .iter()
            .map(|(key, path)| {
                let http_ref = http;
                (
                    *key,
                    scope.spawn(move || req_or_error(http_ref, "GET", path)),
                )
            })
            .collect();
            let mut obj = serde_json::Map::new();
            for (key, handle) in handles {
                let value = handle.join().unwrap_or_else(|_| json!({ "error": "fetch thread panicked" }));
                obj.insert(key.to_string(), value);
            }
            Value::Object(obj)
        }),
        "health" => match http.request("GET", "/api/v1/healthz", None) {
            Ok(_) => json!({ "ok": true }),
            Err(e) => json!({ "ok": false, "error": e }),
        },
        other => return Err(tr_fmt_named(initial_locale(), "未知设置分区: {other}", &[("other", (other).to_string())])),
    })
}

pub fn http_is_network_error(err: &str) -> bool {
    err.starts_with("connect ")
        || err.starts_with("read:")
        || err.starts_with("write:")
}

pub fn submit_with_network_retry<F>(mut send: F) -> Result<Value, String>
where
    F: FnMut() -> Result<Value, String>,
{
    const RETRY_DELAYS_MS: [u64; 2] = [500, 1500];
    let mut attempt = 0usize;
    loop {
        match send() {
            Ok(value) => return Ok(value),
            Err(err) => {
                let Some(delay) = RETRY_DELAYS_MS.get(attempt) else {
                    return Err(err);
                };
                if !http_is_network_error(&err) {
                    return Err(err);
                }
                attempt += 1;
                std::thread::sleep(Duration::from_millis(*delay));
            }
        }
    }
}

pub fn prompt_submit_failed(data: &Value) -> bool {
    data.get("status").and_then(Value::as_str) == Some("failed")
}

pub fn skills_json(skills: &[(String, String, String)]) -> Value {
    Value::Array(
        skills
            .iter()
            .map(|(name, path, args)| {
                let mut entry = json!({ "name": name });
                if !path.is_empty() {
                    entry["path"] = Value::String(path.clone());
                }
                if !args.is_empty() {
                    entry["args"] = Value::String(args.clone());
                }
                entry
            })
            .collect(),
    )
}

pub fn prompt_content_parts(text: &str, attachments: &[UploadedFile]) -> Value {
    let mut parts: Vec<Value> = Vec::new();
    if !text.trim().is_empty() || attachments.is_empty() {
        parts.push(json!({ "type": "text", "text": text }));
    }
    for att in attachments {
        if att.media_type.starts_with("image/") {
            parts.push(json!({
                "type": "image",
                "source": { "kind": "file", "file_id": att.id },
                "name": att.name,
            }));
        } else if att.media_type.starts_with("video/") {
            parts.push(json!({
                "type": "video",
                "source": { "kind": "file", "file_id": att.id },
                "name": att.name,
            }));
        } else {
            parts.push(json!({
                "type": "file",
                "file_id": att.id,
                "name": att.name,
                "media_type": att.media_type,
                "size": att.size,
            }));
        }
    }
    Value::Array(parts)
}

pub fn submit_prompt(
    http: &Http,
    id: &str,
    text: &str,
    attachments: &[UploadedFile],
    skills: &[(String, String, String)],
    swarm: bool,
    tower: bool,
    tx: &Sender<BackendMsg>,
    occupied_stage: u8,
    prompt_id_override: Option<String>,
) {
    let prompt_id = prompt_id_override.unwrap_or_else(promptId::newPromptId);
    let _ = tx.send(BackendMsg::PromptSent(prompt_id.clone(), id.to_string()));
    let resolved_text = resolve_session_references_http(http, text);
    let mut body = json!({
        "prompt_id": prompt_id.clone(),
        "content": prompt_content_parts(&resolved_text, attachments),
    });
    if !skills.is_empty() {
        body["skills"] = skills_json(skills);
    }
    if swarm {
        body["swarm_mode"] = Value::Bool(true);
    }
    if tower {
        body["tower_mode"] = Value::Bool(true);
    }
    let path = format!("/api/v1/sessions/{id}/prompts");
    match http.request_detailed_retry("POST", &path, Some(body)) {
        Ok(data) => {
            if prompt_submit_failed(&data) {
                let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "发送失败: prompt {pid} failed before its turn started", &[("pid", prompt_id.clone())])));
                return;
            }
            let _ = tx.send(BackendMsg::Status("已提交，运行中…".into()));
            fetch_queued(http, id, tx);
            spawn_poll_until_settled(http, id, tx);
        }
        Err((code, msg, details)) => {
            if code == SESSION_OCCUPIED_CODE {
                let _ = tx.send(BackendMsg::OccupiedBlocked(OccupiedPending {
                    session_id: id.to_string(),
                    holder_display: occupied_holder_display(&details),
                    stage: occupied_stage,
                    retry: OccupiedRetry::Prompt {
                        id: id.to_string(),
                        prompt_id: prompt_id.clone(),
                        text: text.to_string(),
                        attachments: attachments.to_vec(),
                        skills: skills.to_vec(),
                        swarm,
                        tower,
                    },
                }));
                return;
            }
            let e = detailed_error_string(code, &msg);
            let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "发送失败: {e}", &[("e", (e).to_string())])));
        }
    }
}

/// Queue-flush submit (TS pipeline flushQueueHead -> submitPromptInternal):
/// mirrors submit_prompt's POST /prompts (same prompt_content_parts/skills
/// body, same request_detailed_retry network retry, PromptSent binding) but
/// reports a correlated LocalQueueFlushSettled outcome instead of the
/// generic Failed status so the client queue can count failures per entry.
/// Occupied (40931-family) settles as a plain failure here: TS flush calls
/// submitPromptInternal without recoverConflicts, matching this behavior.
pub fn submit_prompt_for_queue_flush(
    http: &Http,
    id: &str,
    text: &str,
    attachments: &[UploadedFile],
    skills: &[(String, String, String)],
    swarm: bool,
    tower: bool,
    tx: &Sender<BackendMsg>,
    entry_id: &str,
) {
    let prompt_id = promptId::newPromptId();
    let _ = tx.send(BackendMsg::PromptSent(prompt_id.clone(), id.to_string()));
    let resolved_text = resolve_session_references_http(http, text);
    let mut body = json!({
        "prompt_id": prompt_id.clone(),
        "content": prompt_content_parts(&resolved_text, attachments),
    });
    if !skills.is_empty() {
        body["skills"] = skills_json(skills);
    }
    if swarm {
        body["swarm_mode"] = Value::Bool(true);
    }
    if tower {
        body["tower_mode"] = Value::Bool(true);
    }
    let path = format!("/api/v1/sessions/{id}/prompts");
    match http.request_detailed_retry("POST", &path, Some(body)) {
        Ok(data) => {
            if prompt_submit_failed(&data) {
                let _ = tx.send(BackendMsg::LocalQueueFlushSettled(
                    entry_id.to_string(),
                    id.to_string(),
                    false,
                    tr_fmt_named(initial_locale(), "发送失败: prompt {pid} failed before its turn started", &[("pid", prompt_id.clone())]),
                ));
                return;
            }
            let _ = tx.send(BackendMsg::LocalQueueFlushSettled(
                entry_id.to_string(),
                id.to_string(),
                true,
                String::new(),
            ));
            let _ = tx.send(BackendMsg::Status("已提交，运行中…".into()));
            fetch_queued(http, id, tx);
            spawn_poll_until_settled(http, id, tx);
        }
        Err((code, msg, _details)) => {
            let e = detailed_error_string(code, &msg);
            let _ = tx.send(BackendMsg::LocalQueueFlushSettled(
                entry_id.to_string(),
                id.to_string(),
                false,
                tr_fmt_named(initial_locale(), "发送失败: {e}", &[("e", e.to_string())]),
            ));
        }
    }
}

pub fn submit_side_prompt(
    http: &Http,
    id: &str,
    agent_id: &str,
    text: &str,
    attachments: &[UploadedFile],
    skills: &[(String, String, String)],
    model: &str,
    thinking: &str,
    perm: &str,
    plan: bool,
    swarm: bool,
    tx: &Sender<BackendMsg>,
) {
    let prompt_id = promptId::newPromptId();
    let resolved_text = resolve_session_references_http(http, text);
    let mut body = json!({
        "prompt_id": prompt_id.clone(),
        "agent_id": agent_id,
        "content": prompt_content_parts(&resolved_text, attachments),
    });
    if !skills.is_empty() {
        body["skills"] = skills_json(skills);
    }
    if !model.is_empty() {
        body["model"] = Value::String(model.to_string());
    }
    if !thinking.is_empty() {
        body["thinking"] = Value::String(thinking.to_string());
    }
    if !perm.is_empty() {
        body["permission_mode"] = Value::String(perm.to_string());
    }
    if plan {
        body["plan_mode"] = Value::Bool(true);
    }
    if swarm {
        body["swarm_mode"] = Value::Bool(true);
    }
    let path = format!("/api/v1/sessions/{id}/prompts");
    match submit_with_network_retry(|| http.request("POST", &path, Some(body.clone()))) {
        Ok(data) => {
            if prompt_submit_failed(&data) {
                let _ = tx.send(BackendMsg::SideStatus(tr_fmt_named(initial_locale(), "侧边发送失败: prompt {pid} failed before its turn started", &[("pid", prompt_id.clone())])));
                return;
            }
            let _ = tx.send(BackendMsg::SideSent);
        }
        Err(e) => {
            let _ = tx.send(BackendMsg::SideStatus(tr_fmt_named(initial_locale(), "侧边发送失败: {e}", &[("e", (e).to_string())])));
        }
    }
}

pub fn guess_media_type(path: &str) -> &'static str {
    let lower = path.to_lowercase();
    if lower.ends_with(".png") {
        "image/png"
    } else if lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
        "image/jpeg"
    } else if lower.ends_with(".gif") {
        "image/gif"
    } else if lower.ends_with(".webp") {
        "image/webp"
    } else if lower.ends_with(".svg") {
        "image/svg+xml"
    } else if lower.ends_with(".mp4") {
        "video/mp4"
    } else if lower.ends_with(".mov") {
        "video/quicktime"
    } else if lower.ends_with(".webm") {
        "video/webm"
    } else if lower.ends_with(".txt") || lower.ends_with(".md") {
        "text/plain"
    } else if lower.ends_with(".pdf") {
        "application/pdf"
    } else {
        "application/octet-stream"
    }
}


pub fn upload_file(http: &Http, path: &str) -> Result<UploadedFile, String> {
    let meta = std::fs::metadata(path).map_err(|e| tr_fmt_named(initial_locale(), "读取附件失败: {e}", &[("e", (e).to_string())]))?;
    if meta.len() > MAX_UPLOAD_BYTES {
        return Err(format!(
            "附件过大（{} MB，上限 {} MB）: {path}",
            meta.len() / 1024 / 1024,
            MAX_UPLOAD_BYTES / 1024 / 1024
        ));
    }
    let bytes = std::fs::read(path).map_err(|e| tr_fmt_named(initial_locale(), "读取附件失败: {e}", &[("e", (e).to_string())]))?;
    let filename = Path::new(path)
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "upload".to_string());
    let data = http.request_multipart(
        "/api/v1/files",
        "file",
        &filename,
        guess_media_type(path),
        &bytes,
    )?;
    let file_id = data
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    if file_id.is_empty() {
        return Err(tr_fmt_named(initial_locale(), "上传响应缺少文件 id: {path}", &[("path", (path).to_string())]));
    }
    Ok(UploadedFile {
        id: file_id,
        name: data
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or(&filename)
            .to_string(),
        media_type: data
            .get("media_type")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| guess_media_type(path))
            .to_string(),
        size: data.get("size").and_then(Value::as_i64).unwrap_or(bytes.len() as i64),
    })
}



pub fn fetch_queued(http: &Http, session_id: &str, tx: &Sender<BackendMsg>) {
    if let Ok(data) = http.request(
        "GET",
        &format!("/api/v1/sessions/{session_id}/prompts"),
        None,
    ) {
        let rows: Vec<QueuedRow> = data
            .get("queued")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|q| {
                        let text = q
                            .get("content")
                            .and_then(Value::as_array)
                            .map(|parts| {
                                parts
                                    .iter()
                                    .filter(|p| {
                                        p.get("type").and_then(Value::as_str) == Some("text")
                                    })
                                    .filter_map(|p| p.get("text").and_then(Value::as_str))
                                    .collect::<Vec<_>>()
                                    .join("\n")
                            })
                            .unwrap_or_default();
                        let has_attachment = q
                            .get("content")
                            .and_then(Value::as_array)
                            .map(|parts| {
                                parts.iter().any(|p| {
                                    matches!(
                                        p.get("type").and_then(Value::as_str),
                                        Some("image" | "video" | "file")
                                    )
                                })
                            })
                            .unwrap_or(false);
                        if text.trim().is_empty() && !has_attachment {
                            return None;
                        }
                        Some(QueuedRow {
                            id: q
                                .get("prompt_id")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string(),
                            text,
                            created_at: q
                                .get("created_at")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string(),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        let _ = tx.send(BackendMsg::Queued(rows));
    }
}

pub fn fetch_sessions(http: &Http) -> Result<Vec<SessionRow>, String> {
    let mut rows = Vec::new();
    let mut seen_ids: std::collections::HashSet<String> = std::collections::HashSet::new();
    for archived_flag in ["false", "true"] {
        let mut page_token: Option<String> = None;
        for page_idx in 0..100 {
        let path = match &page_token {
            Some(tok) => format!(
                "/api/v1/sessions?page_size=100&archived={archived_flag}&sort=updated_at_desc&include=git&hosts=include&page_token={}",
                url_escape_segment(tok)
            ),
            None => format!(
                "/api/v1/sessions?page_size=100&archived={archived_flag}&sort=updated_at_desc&include=git&hosts=include"
            ),
        };
        let data = match http.request("GET", &path, None) {
            Ok(d) => d,
            Err(e) => {
                if page_idx == 0 {
                    return Err(e);
                }
                break;
            }
        };
        if let Some(items) = data.get("items").and_then(Value::as_array) {
            for item in items {
                let row_id = item.get("id").and_then(Value::as_str).unwrap_or("").to_string();
                if !row_id.is_empty() && !seen_ids.insert(row_id) {
                    continue;
                }
            let pr = item
                .get("git")
                .and_then(|g| g.get("pull_request"))
                .filter(|p| {
                    matches!(
                        p.get("state").and_then(Value::as_str),
                        Some("open") | Some("closed") | Some("merged")
                    )
                });
            let row_host_id = item
                .get("host_id")
                .or_else(|| item.get("hostId"))
                .and_then(Value::as_str)
                .unwrap_or("");
            http.host_router.setSessionHost(
                item.get("id").and_then(Value::as_str).unwrap_or(""),
                row_host_id,
            );
            http.host_router.setSessionWorkspace(
                item.get("id").and_then(Value::as_str).unwrap_or(""),
                item.get("workspace_id")
                    .or_else(|| item.get("workspaceId"))
                    .and_then(Value::as_str)
                    .unwrap_or(""),
            );
            if let Some(width) = item
                .get("workspace_id")
                .or_else(|| item.get("workspaceId"))
                .and_then(Value::as_str)
                .filter(|w| !w.is_empty())
            {
                http.host_router.setWorkspaceHost(width, row_host_id);
            }
            rows.push(SessionRow {
                id: item.get("id").and_then(Value::as_str).unwrap_or("").into(),
                title: match item
                    .get("title")
                    .and_then(Value::as_str)
                    .filter(|t| !t.is_empty())
                {
                    Some(t) => t.to_string(),
                    None => match item.get("last_prompt").and_then(Value::as_str) {
                        Some(lp) => lp.to_string(),
                        None => item
                            .get("id")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .chars()
                            .take(12)
                            .collect(),
                    },
                },
                busy: item.get("busy").and_then(Value::as_bool).unwrap_or(false),
                activity: item.get("activity").and_then(Value::as_str).unwrap_or("").into(),
                last_prompt: item.get("last_prompt").and_then(Value::as_str).unwrap_or("").into(),
                cwd: item.get("cwd").and_then(Value::as_str).unwrap_or("").into(),
                workspace_id: item
                    .get("workspace_id")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                host_id: row_host_id.to_string(),
                workspace_root: item
                    .get("workspace_root")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .into(),
                updated_at: item
                    .get("updated_at")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .into(),
                model: item
                    .get("agent_config")
                    .and_then(|c| c.get("model"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .into(),
                perm_mode: item
                    .get("agent_config")
                    .and_then(|c| c.get("permission_mode"))
                    .and_then(Value::as_str)
                    .unwrap_or("manual")
                    .into(),
                plan_mode: item
                    .get("agent_config")
                    .and_then(|c| c.get("plan_mode"))
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                thinking_enabled: match item
                    .get("agent_config")
                    .and_then(|c| c.get("thinking"))
                {
                    Some(Value::String(level)) => level != "off",
                    Some(t) => t.get("enabled").and_then(Value::as_bool).unwrap_or(true),
                    None => true,
                },
                thinking_effort: match item
                    .get("agent_config")
                    .and_then(|c| c.get("thinking"))
                {
                    Some(Value::String(level)) => level.clone(),
                    Some(t) => t
                        .get("effort")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string(),
                    None => String::new(),
                },
                swarm_mode: item
                    .get("agent_config")
                    .and_then(|c| c.get("swarm_mode"))
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                tower_mode: item
                    .get("agent_config")
                    .and_then(|c| c.get("tower_mode"))
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                spec_mode: item
                    .get("agent_config")
                    .and_then(|c| c.get("spec_mode"))
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                hello_world_mode: match item.get("agent_config").and_then(|c| c.get("hello_world_mode")) {
                    Some(Value::Bool(b)) => *b,
                    Some(o) => o.get("enabled").and_then(Value::as_bool).unwrap_or(false),
                    None => false,
                },
                archived: item.get("archived").and_then(Value::as_bool).unwrap_or(false),
                pr_number: pr.and_then(|p| p.get("number")).and_then(Value::as_i64).unwrap_or(0),
                pr_title: pr
                    .and_then(|p| p.get("title"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .into(),
                pr_state: pr
                    .and_then(|p| p.get("state"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .into(),
                pr_url: pr
                    .and_then(|p| p.get("url"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .into(),
                git_branch: item
                    .get("git")
                    .and_then(|g| g.get("branch"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .into(),
                git_ahead: item
                    .get("git")
                    .and_then(|g| g.get("ahead"))
                    .and_then(Value::as_i64)
                    .unwrap_or(0),
                git_behind: item
                    .get("git")
                    .and_then(|g| g.get("behind"))
                    .and_then(Value::as_i64)
                    .unwrap_or(0),
                git_additions: item
                    .get("git")
                    .and_then(|g| g.get("additions"))
                    .and_then(Value::as_i64)
                    .unwrap_or(0),
                git_deletions: item
                    .get("git")
                    .and_then(|g| g.get("deletions"))
                    .and_then(Value::as_i64)
                    .unwrap_or(0),
                worktree: item
                    .get("worktree")
                    .cloned()
                    .filter(|w| w.is_object()),
                });
            }
        }
        let has_more = data.get("has_more").and_then(Value::as_bool).unwrap_or(false);
        if !has_more {
            break;
        }
        match data
            .get("next_page_token")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        {
            Some(tok) => page_token = Some(tok.to_string()),
            None => break,
        }
        }
    }
    Ok(rows)
}

pub fn send_sessions(http: &Http, tx: &Sender<BackendMsg>) {
    match fetch_sessions(http) {
        Ok(rows) => {
            let _ = tx.send(BackendMsg::Sessions(rows));
        }
        Err(e) => {
            let _ = tx.send(BackendMsg::Status(tr_fmt_named(initial_locale(), "会话列表加载失败: {e}", &[("e", (e).to_string())])));
        }
    }
}

pub fn normalize_root_key(path: &str) -> String {
    normalize_ws_key(path)
}

pub fn remember_workspace_hosts(http: &Http, data: &Value) {
    let Some(items) = data.get("items").and_then(Value::as_array) else {
        return;
    };
    for item in items {
        let id = item.get("id").and_then(Value::as_str).unwrap_or("");
        if id.is_empty() {
            continue;
        }
        http.host_router.setWorkspaceHost(
            id,
            item.get("host_id")
                .or_else(|| item.get("hostId"))
                .and_then(Value::as_str)
                .unwrap_or(""),
        );
    }
}

pub fn resolve_workspace_id(http: &Http, root: &str) -> Option<String> {
    let want = normalize_root_key(root);
    // hosts=include merges the projects created on every SSH host, each tagged
    // with host_id (kap workspaces.ts:65-101); the tag feeds workspaceHost so
    // later workspace-keyed calls route to the owning host.
    let data = http
        .request("GET", "/api/v1/workspaces?hosts=include", None)
        .ok()?;
    let items = data.get("items").and_then(Value::as_array)?;
    let mut fallback: Option<String> = None;
    for item in items {
        let item_root = item.get("root").and_then(Value::as_str).unwrap_or("");
        if normalize_root_key(item_root) != want {
            continue;
        }
        let id = item.get("id").and_then(Value::as_str).unwrap_or("");
        if id.is_empty() {
            continue;
        }
        http.host_router.setWorkspaceHost(
            id,
            item.get("host_id")
                .or_else(|| item.get("hostId"))
                .and_then(Value::as_str)
                .unwrap_or(""),
        );
        if item.get("kind").and_then(Value::as_str) == Some("managed") {
            return Some(id.to_string());
        }
        if fallback.is_none() {
            fallback = Some(id.to_string());
        }
    }
    fallback
}

pub fn create_session(
    http: &Http,
    root: &str,
    swarm: bool,
    worktree_req: Option<&(String, bool, bool)>,
) -> Result<String, String> {
    let root = if root.is_empty() { workspace_root() } else { root.to_string() };
    let mut agent_config = json!({});
    if swarm {
        agent_config["swarm_mode"] = Value::Bool(true);
    }
    let mut body = json!({ "agent_config": agent_config });
    if let Some((branch, include_local, use_remote)) = worktree_req {
        let mut wt = json!({ "source_branch": branch });
        if *include_local {
            wt["include_local_changes"] = Value::Bool(true);
        }
        if *use_remote {
            wt["use_remote"] = Value::Bool(true);
        }
        body["worktree"] = wt;
    }
    // Passing only workspace_root routes to an implicit bucket; resolve the
    // managed workspace id first so the session attaches to the real workspace.
    let mut workspace_id: Option<String> = None;
    match resolve_workspace_id(http, &root) {
        Some(id) => {
            body["workspace_id"] = Value::String(id.clone());
            workspace_id = Some(id);
        }
        None => {
            body["workspace_root"] = Value::String(root);
        }
    }
    // route_createSession (hostRouting.ts:664-667): a session created inside a
    // workspace owned by a remote host is created on that host.
    let routed_host = workspace_id
        .as_deref()
        .and_then(|id| http.host_router.workspaceHost(id))
        .filter(|hostId| !hostId.is_empty());
    let create_path = http.host_router.routeCreateSessionPath(workspace_id.as_deref());
    let data = http.request("POST", &create_path, Some(body))?;
    let response_host = data
        .get("host_id")
        .or_else(|| data.get("hostId"))
        .and_then(Value::as_str)
        .unwrap_or("");
    // The remote server does not know its own host id, so the routing host is
    // the authority when the response carries none (TS rememberSessions).
    let session_host = if response_host.is_empty() {
        routed_host.as_deref().unwrap_or("")
    } else {
        response_host
    };
    http.host_router.setSessionHost(
        data.get("id").and_then(Value::as_str).unwrap_or(""),
        session_host,
    );
    http.host_router.setSessionWorkspace(
        data.get("id").and_then(Value::as_str).unwrap_or(""),
        data.get("workspace_id")
            .or_else(|| data.get("workspaceId"))
            .and_then(Value::as_str)
            .unwrap_or(""),
    );
    if let Some(width) = data
        .get("workspace_id")
        .or_else(|| data.get("workspaceId"))
        .and_then(Value::as_str)
        .filter(|w| !w.is_empty())
    {
        http.host_router.setWorkspaceHost(width, session_host);
    }
    data.get("id")
        .and_then(Value::as_str)
        .map(|s| s.to_string())
        .ok_or_else(|| "建会话失败: 响应无 id".to_string())
}


pub fn fetch_turns_page(http: &Http, session_id: &str) -> Result<Value, String> {
    fetch_turns_page_for(http, session_id, "main")
}

pub fn fetch_turns_page_for(http: &Http, session_id: &str, agent_id: &str) -> Result<Value, String> {
    http.request_timeout(
        "GET",
        &format!("/api/v1/sessions/{session_id}/agents/{agent_id}/turns?page_size=10"),
        None,
        120,
    )
}

pub fn fetch_cron_rows(http: &Http, session_id: &str) -> Result<Vec<CronRow>, String> {
    let data = http.request(
        "GET",
        &format!("/api/v1/sessions/{session_id}/cron"),
        None,
    )?;
    Ok(parse_cron_rows(&data))
}

pub fn fetch_operation_rows(http: &Http, session_id: &str) -> Result<Vec<OperationRow>, String> {
    let data = http.request(
        "GET",
        &format!("/api/v1/sessions/{session_id}/operations?limit=20"),
        None,
    )?;
    Ok(parse_operation_rows(&data))
}

pub fn parse_cron_rows(data: &Value) -> Vec<CronRow> {
    data.get("tasks")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .map(|t| CronRow {
                    id: t.get("id").and_then(Value::as_str).unwrap_or("").to_string(),
                    cron: t.get("cron").and_then(Value::as_str).unwrap_or("").to_string(),
                    human_schedule: t
                        .get("human_schedule")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string(),
                    prompt: t.get("prompt").and_then(Value::as_str).unwrap_or("").to_string(),
                    next_fire_at: t
                        .get("next_fire_at")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string(),
                })
                .collect()
        })
        .unwrap_or_default()
}

pub fn parse_operation_rows(data: &Value) -> Vec<OperationRow> {
    data.get("operations")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .map(|o| OperationRow {
                    id: o.get("id").and_then(Value::as_str).unwrap_or("").to_string(),
                    kind: o.get("kind").and_then(Value::as_str).unwrap_or("").to_string(),
                    description: o
                        .get("description")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string(),
                })
                .collect()
        })
        .unwrap_or_default()
}

pub fn fetch_older_page(http: &Http, session_id: &str, before_ordinal: i64) -> Result<Value, String> {
    // Mirrors useConversations.loadOlder: page_size=20 before the first loaded ordinal.
    http.request_timeout(
        "GET",
        &format!(
            "/api/v1/sessions/{session_id}/agents/main/turns?before_ordinal={before_ordinal}&page_size=20"
        ),
        None,
        120,
    )
}

pub fn polling_sessions() -> &'static std::sync::Mutex<std::collections::HashSet<String>> {
    static POLLING: std::sync::OnceLock<
        std::sync::Mutex<std::collections::HashSet<String>>,
    > = std::sync::OnceLock::new();
    POLLING.get_or_init(|| std::sync::Mutex::new(std::collections::HashSet::new()))
}

pub fn spawn_poll_until_settled(http: &Http, session_id: &str, tx: &Sender<BackendMsg>) {
    let already = {
        let mut set = match polling_sessions().lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        !set.insert(session_id.to_string())
    };
    if already {
        return;
    }
    let http = http.clone();
    let session_id_owned = session_id.to_string();
    let tx = tx.clone();
    std::thread::spawn(move || {
        poll_until_settled(&http, &session_id_owned, &tx);
        let mut set = match polling_sessions().lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        set.remove(&session_id_owned);
    });
}

pub fn poll_until_settled(http: &Http, session_id: &str, tx: &Sender<BackendMsg>) {
    let deadline = std::time::Instant::now() + Duration::from_secs(1800);
    loop {
        if std::time::Instant::now() >= deadline {
            let _ = tx.send(BackendMsg::Status(
                "回合仍在运行（等待轮询已达 30 分钟上限，后台任务仍在继续）".into(),
            ));
            return;
        }
        match http.request(
            "POST",
            &format!("/api/v1/sessions/{session_id}:wait"),
            Some(json!({ "timeout_ms": 3000 })),
        ) {
            Ok(data) => {
                let pending = data
                    .get("pending_interactions")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                if let Some(first) = pending.first() {
                    let iid = first
                        .get("interaction_id")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    let kind = first.get("kind").and_then(Value::as_str).unwrap_or("approval").to_string();
                    let summary = approval_summary(first.get("request"));
                    let _ = tx.send(BackendMsg::Approval(Some(ApprovalInfo {
                        iid,
                        kind,
                        summary,
                        agent_id: first
                            .get("agent_id")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string(),
                        request: first.get("request").cloned().unwrap_or(Value::Null),
                    })));
                    let _ = tx.send(BackendMsg::Status("等待审批/回答".into()));
                    return;
                }
                let activity = data
                    .get("session")
                    .and_then(|s| s.get("activity"))
                    .and_then(Value::as_str)
                    .unwrap_or("idle")
                    .to_string();
                if activity != "turn" {
                    if let Ok(page) = fetch_turns_page(http, session_id) {
                        let _ = tx.send(BackendMsg::ReconcilePage(page));
                    }
                    fetch_queued(http, session_id, tx);
                    let _ = tx.send(BackendMsg::Approval(None));
                    let _ = tx.send(BackendMsg::Status(tr_fmt_named(initial_locale(), "完成（activity={activity}）", &[("activity", (activity).to_string())])));
                    return;
                }
                let _ = tx.send(BackendMsg::Status("运行中…".into()));
            }
            Err(e) => {
                let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "wait 失败: {e}", &[("e", (e).to_string())])));
                return;
            }
        }
    }
}

pub fn base64_encode(data: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in data.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
        out.push(TABLE[(n >> 18) as usize & 63] as char);
        out.push(TABLE[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 { TABLE[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if chunk.len() > 2 { TABLE[n as usize & 63] as char } else { '=' });
    }
    out
}


#[derive(Clone, Debug)]
pub struct UploadedFile {
    pub id: String,
    pub name: String,
    pub media_type: String,
    pub size: i64,
}
pub fn random_hex16() -> String {
    let mut bytes = [0u8; 16];
    if getrandom::fill(&mut bytes).is_err() {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let millis = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        let mix = millis ^ n.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (std::process::id() as u64) << 32;
        bytes[..8].copy_from_slice(&mix.to_le_bytes());
        bytes[8..].copy_from_slice(&n.wrapping_mul(0xBF58_476D_1CE4_E5B9).to_le_bytes());
    }
    let mut hex = String::with_capacity(32);
    for b in bytes {
        hex.push_str(&format!("{b:02x}"));
    }
    hex
}
