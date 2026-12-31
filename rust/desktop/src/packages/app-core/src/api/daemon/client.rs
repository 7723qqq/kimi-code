//! KAP daemon client calls (daemon/client.ts).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::api::*;
use crate::prelude::*;
use crate::pathEncoding::*;
use crate::hostRouting;
use crate::conversation;
use crate::formatTokens;
use crate::i18n;
use crate::promptId;
use portable_pty::{native_pty_system, CommandBuilder, MasterPty, PtySize};

pub const SESSION_OCCUPIED_CODE: i64 = 40931;
pub const MAX_UPLOAD_BYTES: u64 = 100 * 1024 * 1024;
pub const USER_MENU_USAGE_SECTION_PREFIX: &str = "userMenuUsage:";

pub fn fetch_settings_section(
    http: &Http,
    section: &str,
    current_session: &Option<String>,
) -> Result<Value, String> {
    if section.strip_prefix(USER_MENU_USAGE_SECTION_PREFIX).is_some_and(|seq| seq.parse::<u64>().is_ok()) {
        return http.request("GET", "/api/v1/oauth/usage", None);
    }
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
        "sessionAdmin" => {
            use crate::packages::app_client::src::client::useSessionAdmin::{build_session_admin_query, SessionAdminState};
            let state = SessionAdminState::default();
            fetch_session_admin_page(http, &build_session_admin_query(&state.filters, state.page, state.page_size))?
        },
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
    let tx = SessionBackendSender::session(tx, id, "main");
    if let Err(error) = validate_attachment_owners(http, id, attachments) {
        let _ = tx.send(BackendMsg::Failed(error));
        return;
    }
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
            fetch_queued(http, id, &tx);
            spawn_poll_until_settled(http, id, &tx);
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
/// uses the queue entry's prompt ID for retries and reports a correlated
/// LocalQueueFlushSettled outcome with definitive prompt failure state so
/// the client can count failures and renew IDs after a settled rejection.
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
    let tx = SessionBackendSender::session(tx, id, "main");
    let prompt_id = entry_id.to_string();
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
                    true,
                ));
                return;
            }
            let _ = tx.send(BackendMsg::LocalQueueFlushSettled(
                entry_id.to_string(),
                id.to_string(),
                true,
                String::new(),
                false,
            ));
            let _ = tx.send(BackendMsg::Status("已提交，运行中…".into()));
            fetch_queued(http, id, &tx);
            spawn_poll_until_settled(http, id, &tx);
        }
        Err((code, msg, _details)) => {
            let e = detailed_error_string(code, &msg);
            let _ = tx.send(BackendMsg::LocalQueueFlushSettled(
                entry_id.to_string(),
                id.to_string(),
                false,
                tr_fmt_named(initial_locale(), "发送失败: {e}", &[("e", e.to_string())]),
                false,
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
    let tx = SessionBackendSender::session(tx, id, agent_id);
    if let Err(error) = validate_attachment_owners(http, id, attachments) {
        let _ = tx.send(BackendMsg::SideStatus(error));
        return;
    }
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


pub fn upload_file(http: &Http, path: &str, origin: &AttachmentOrigin) -> Result<UploadedFile, String> {
    let origin = resolve_attachment_origin(http, origin)?;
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
        &origin.route("/api/v1/files"),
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
        origin,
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



pub fn parse_queued_rows(inputs: &Value) -> Vec<QueuedRow> {
    let mut seen = std::collections::HashSet::new();
    inputs.as_array().map(|arr| arr.iter().filter_map(|q| {
        let id = q.get("prompt_id").and_then(Value::as_str).filter(|id| !id.is_empty())?;
        if !seen.insert(id.to_string()) { return None; }
        let content = q.get("content").and_then(Value::as_array);
        let text = content.map(|parts| parts.iter()
            .filter(|p| p.get("type").and_then(Value::as_str) == Some("text"))
            .filter_map(|p| p.get("text").and_then(Value::as_str))
            .collect::<Vec<_>>().join("\n")).unwrap_or_default();
        let has_attachment = content.is_some_and(|parts| parts.iter().any(|p| {
            matches!(p.get("type").and_then(Value::as_str), Some("image" | "video" | "file"))
        }));
        if text.trim().is_empty() && !has_attachment {
            return None;
        }
        let mut raw = q.clone();
        if raw.get("metadata").is_none() {
            if let Some(metadata) = q.get("client_metadata") { raw["metadata"] = metadata.clone(); }
        }
        Some(QueuedRow {
            id: id.to_string(),
            text,
            created_at: q.get("created_at").and_then(Value::as_str).unwrap_or("").to_string(),
            raw,
        })
    }).collect()).unwrap_or_default()
}

pub fn merge_queued_rows(previous: &[QueuedRow], incoming: &[QueuedRow]) -> Vec<QueuedRow> {
    incoming.iter().cloned().map(|mut row| {
        if let Some(old) = previous.iter().find(|old| old.id == row.id) {
            for key in ["skills", "metadata", "swarm_mode", "tower_mode", "plan_mode"] {
                if row.raw.get(key).is_none() {
                    if let Some(value) = old.raw.get(key) { row.raw[key] = value.clone(); }
                }
            }
        }
        row
    }).collect()
}

pub fn fetch_queued(http: &Http, session_id: &str, tx: &Sender<BackendMsg>) {
    let owner = session_snapshot_owner(session_id, "main", "queue", true);
    let tx = SessionBackendSender::new(tx.clone(), Some(owner));
    match http.request("GET", &format!("/api/v1/sessions/{session_id}/prompts"), None) {
        Ok(data) => {
            let rows = parse_queued_rows(data.get("queued").unwrap_or(&Value::Null));
            let _ = tx.send(BackendMsg::Queued(rows));
        }
        Err(error) => {
            let _ = tx.send(BackendMsg::Status(error));
        }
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
    resolve_workspace_id_for_owner(http, root, None).ok().flatten()
}

pub fn execute_workspace_trust(http: &Http, request: WorkspaceTrustRequest, trusted: Option<bool>) -> WorkspaceTrustReply {
    let mut workspace_id = request.target.workspace_id.clone();
    let result = (|| -> Result<bool, String> {
        let target = &request.target;
        if target.root.is_empty() { return Err("workspace trust target is missing its root".into()); }
        let transport = Http { host_router: Default::default(), ..http.clone() };
        if workspace_id.is_none() {
            let data = transport.request("GET", &target.route("/api/v1/workspaces"), None)?;
            let items = data.get("items").and_then(Value::as_array).ok_or("workspace response is missing items")?;
            let root_key = normalize_ws_key(&target.root);
            let mut fallback = None;
            for item in items {
                if normalize_ws_key(item.get("root").and_then(Value::as_str).unwrap_or("")) != root_key { continue; }
                let id = item.get("id").and_then(Value::as_str).filter(|id| !id.is_empty()).ok_or("workspace response is missing id")?;
                let host = item.get("host_id").or_else(|| item.get("hostId")).and_then(Value::as_str).filter(|host| !host.is_empty());
                if host.is_some() && host != target.host_id.as_deref() { return Err("workspace response belongs to another host".into()); }
                if item.get("kind").and_then(Value::as_str) == Some("managed") {
                    fallback = Some(id.to_string());
                    break;
                }
                if fallback.is_none() { fallback = Some(id.to_string()); }
            }
            workspace_id = fallback;
            if workspace_id.is_none() && trusted == Some(true) {
                let key = target.key();
                let digest = format!("{:x}", <sha2::Sha256 as sha2::Digest>::digest(key.as_bytes()));
                let data = transport.request("POST", &target.route("/api/v1/workspaces"), Some(json!({
                    "root": target.root,
                    "idempotency_key": format!("desktop-trust-{digest}"),
                })))?;
                let root = data.get("root").and_then(Value::as_str).ok_or("workspace creation response is missing root")?;
                if normalize_ws_key(root) != root_key { return Err("workspace creation response belongs to another root".into()); }
                let host = data.get("host_id").or_else(|| data.get("hostId")).and_then(Value::as_str).filter(|host| !host.is_empty());
                if host.is_some() && host != target.host_id.as_deref() { return Err("workspace creation response belongs to another host".into()); }
                workspace_id = Some(data.get("id").and_then(Value::as_str).filter(|id| !id.is_empty()).ok_or("workspace creation response is missing id")?.to_string());
            }
        }
        let Some(id) = workspace_id.as_deref() else { return Ok(false); };
        let suffix = if trusted == Some(false) { "untrust" } else { "trust" };
        let path = target.route(&format!("/api/v1/workspaces/{}/{suffix}", url_escape_segment(id)));
        let data = transport.request(if trusted.is_some() { "POST" } else { "GET" }, &path, trusted.map(|_| json!({})))?;
        data.get("trusted").and_then(Value::as_bool).ok_or_else(|| "workspace trust response is missing trusted".into())
    })();
    if let Some(id) = &workspace_id {
        http.host_router.setWorkspaceHost(id, request.target.host_id.as_deref().unwrap_or(""));
    }
    WorkspaceTrustReply { request, workspace_id, result }
}

fn resolve_workspace_id_for_owner(http: &Http, root: &str, owner: Option<Option<&str>>) -> Result<Option<String>, String> {
    let want = normalize_root_key(root);
    // hosts=include merges the projects created on every SSH host, each tagged
    // with host_id (kap workspaces.ts:65-101); the tag feeds workspaceHost so
    // later workspace-keyed calls route to the owning host.
    let data = http.request("GET", "/api/v1/workspaces?hosts=include", None)?;
    let items = data.get("items").and_then(Value::as_array).ok_or("workspace response is missing items")?;
    let mut fallback: Option<String> = None;
    for item in items {
        let item_root = item.get("root").and_then(Value::as_str).unwrap_or("");
        let item_host = item.get("host_id").or_else(|| item.get("hostId")).and_then(Value::as_str).filter(|host| !host.is_empty());
        if owner.is_some_and(|owner| item_host != owner) { continue; }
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
            return Ok(Some(id.to_string()));
        }
        if fallback.is_none() {
            fallback = Some(id.to_string());
        }
    }
    Ok(fallback)
}

pub fn create_session(
    http: &Http,
    root: &str,
    swarm: bool,
    worktree_req: Option<&(String, bool, bool)>,
) -> Result<String, String> {
    create_session_owned(http, root, swarm, worktree_req, None)
}

pub fn create_session_for_attachments(http: &Http, files: &[UploadedFile], swarm: bool, worktree_req: Option<&(String, bool, bool)>) -> Result<String, String> {
    let Some(first) = files.first() else { return create_session(http, "", swarm, worktree_req); };
    if files.iter().any(|file| file.origin.host_id != first.origin.host_id || file.origin.workspace_root != first.origin.workspace_root) {
        return Err("new session attachments have different workspace owners".into());
    }
    create_session_owned(http, &first.origin.workspace_root, swarm, worktree_req, Some(first.origin.host_id.as_deref()))
}

fn create_session_owned(http: &Http, root: &str, swarm: bool, worktree_req: Option<&(String, bool, bool)>, owner: Option<Option<&str>>) -> Result<String, String> {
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
    match resolve_workspace_id_for_owner(http, &root, owner)? {
        Some(id) => {
            body["workspace_id"] = Value::String(id.clone());
            workspace_id = Some(id);
        }
        None => {
            if owner.flatten().is_some() { return Err("attachment workspace owner is no longer available".into()); }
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

pub fn fetch_reconcile_message(http: &Http, session_id: &str, agent_id: &str) -> Result<BackendMsg, String> {
    let owner = session_snapshot_owner(session_id, agent_id, "turns", true);
    let page = fetch_turns_page_for(http, session_id, agent_id)?;
    Ok(BackendMsg::Session(owner, Box::new(BackendMsg::AgentPage(agent_id.to_string(), page))))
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

pub fn parse_pending_interaction(value: &Value) -> Option<ApprovalInfo> {
    let iid = value.get("interaction_id").and_then(Value::as_str).filter(|id| !id.is_empty())?;
    let kind = value.get("kind").and_then(Value::as_str)?;
    if !matches!(kind, "approval" | "question") {
        return None;
    }
    let request = value.get("request").cloned().unwrap_or(Value::Null);
    let summary = if kind == "question" {
        parse_pending_questions(&request).first().map(|q| q.question.clone()).unwrap_or_default()
    } else {
        approval_summary(Some(&request))
    };
    Some(ApprovalInfo {
        iid: iid.to_string(),
        kind: kind.to_string(),
        summary,
        agent_id: value.get("agent_id").and_then(Value::as_str).unwrap_or("main").to_string(),
        request,
    })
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
    let sender = tx.clone();
    let deadline = std::time::Instant::now() + Duration::from_secs(1800);
    loop {
        let interaction_owner = session_snapshot_owner(session_id, "", "interactions", false);
        let mut status_owner = interaction_owner.clone();
        status_owner.agent_id = "main".to_string();
        let tx = SessionBackendSender::new(sender.clone(), Some(status_owner));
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
                let interactions: Vec<ApprovalInfo> = pending.iter().filter_map(parse_pending_interaction).collect();
                let has_pending = !interactions.is_empty();
                let interaction_tx = SessionBackendSender::new(sender.clone(), Some(interaction_owner));
                let _ = interaction_tx.send(BackendMsg::PendingInteractions(interactions));
                if has_pending {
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
                    if let Ok(message) = fetch_reconcile_message(http, session_id, "main") {
                        let _ = tx.send(message);
                    }
                    fetch_queued(http, session_id, &tx);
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


pub fn session_admin_list_path(
    query: &crate::packages::app_client::src::client::useSessionAdmin::ListSessionsInput,
    ids_page: Option<(usize, Option<&str>)>,
) -> String {
    let mut pairs = vec![("archived", query.archived.clone()), ("sort", query.sort.clone()), ("hosts", "include".into())];
    for id in query.workspaceIds.iter().flatten() {
        pairs.push(("workspace_id", id.clone()));
    }
    if let Some(after) = &query.updatedAfter { pairs.push(("updated_after", after.clone())); }
    if let Some(before) = &query.updatedBefore { pairs.push(("updated_before", before.clone())); }
    if let Some((size, token)) = ids_page {
        pairs.push(("fields", "id,archived".into()));
        pairs.push(("page_size", size.to_string()));
        if let Some(token) = token { pairs.push(("page_token", token.to_string())); }
    } else {
        pairs.push(("page", query.page.unwrap_or(1).max(1).to_string()));
        pairs.push(("page_size", query.pageSize.unwrap_or(20).max(1).to_string()));
    }
    append_query("/api/v1/sessions".into(), &pairs)
}

pub fn request_session_admin_list(
    http: &Http,
    query: &crate::packages::app_client::src::client::useSessionAdmin::ListSessionsInput,
    ids_page: Option<(usize, Option<&str>)>,
) -> Result<Value, String> {
    let data = http.request("GET", &session_admin_list_path(query, ids_page), None)?;
    crate::packages::app_client::src::client::useSessionAdmin::parse_session_admin_items(&data)?;
    if let Some(hosts) = data.get("unavailable_hosts").and_then(Value::as_array).filter(|hosts| !hosts.is_empty()) {
        return Err(format!("session admin hosts unavailable: {}", hosts.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", ")));
    }
    for item in data.get("items").and_then(Value::as_array).into_iter().flatten() {
        let id = item.get("id").and_then(Value::as_str).unwrap_or("");
        let host = item.get("host_id").or_else(|| item.get("hostId")).and_then(Value::as_str).unwrap_or("");
        http.host_router.setSessionHost(id, host);
        http.remember_session_host(id, host);
        if let Some(workspace) = item.get("workspace_id").and_then(Value::as_str) {
            http.host_router.setSessionWorkspace(id, workspace);
            http.host_router.setWorkspaceHost(workspace, host);
        } else if host.is_empty() {
            http.host_router.setSessionWorkspace(id, "");
        }
    }
    Ok(data)
}

pub fn fetch_session_admin_workspaces(http: &Http) -> Result<Value, String> {
    let workspaces = http.request("GET", "/api/v1/workspaces?hosts=include", None)?;
    if !workspaces.get("items").is_some_and(Value::is_array) {
        return Err("session admin workspace response is missing items".into());
    }
    remember_workspace_hosts(http, &workspaces);
    Ok(workspaces)
}

pub fn fetch_session_admin_page(
    http: &Http,
    query: &crate::packages::app_client::src::client::useSessionAdmin::ListSessionsInput,
) -> Result<Value, String> {
    let mut page = request_session_admin_list(http, query, None)?;
    page["workspaces"] = fetch_session_admin_workspaces(http)?;
    Ok(page)
}

pub fn archive_session(http: &Http, session_id: &str) -> Result<Value, String> {
    http.request("POST", &format!("/api/v1/sessions/{}:archive", url_escape_segment(session_id)), Some(json!({})))
}

pub fn restore_session(http: &Http, session_id: &str) -> Result<Value, String> {
    http.request("POST", &format!("/api/v1/sessions/{}:restore", url_escape_segment(session_id)), Some(json!({})))
}

pub fn archive_sessions(http: &Http, ids: &[String]) -> Result<Value, String> {
    batch_session_archive(http, ids, "archive")
}

pub fn restore_sessions(http: &Http, ids: &[String]) -> Result<Value, String> {
    batch_session_archive(http, ids, "restore")
}

fn batch_session_archive(http: &Http, ids: &[String], action: &str) -> Result<Value, String> {
    let mut results = Vec::new();
    let mut response = json!({});
    for chunk in ids.chunks(5000) {
        let data = http.host_router.batchByHost(chunk, |host, group| {
            let origin = AttachmentOrigin { host_id: host.map(str::to_string), ..Default::default() };
            let path = origin.route(&format!("/api/v1/sessions:{action}"));
            match http.request("POST", &path, Some(json!({ "ids": group }))) {
                Ok(data) if data.get("results").is_some_and(Value::is_array) => Ok(data),
                result => {
                    let error = result.err().unwrap_or_else(|| "batch session response is missing results".into());
                    Ok(json!({ "results": group.iter().map(|id| json!({ "id": id, "ok": false, "error": { "code": 0, "message": error } })).collect::<Vec<_>>() }))
                }
            }
        })?;
        if response.as_object().is_some_and(|object| object.is_empty()) { response = data.clone(); }
        results.extend(data.get("results").and_then(Value::as_array).cloned().unwrap_or_default());
    }
    let succeeded = results.iter().filter(|result| result.get("ok").and_then(Value::as_bool) == Some(true)).count();
    response["succeeded"] = json!(succeeded);
    response["failed"] = json!(results.len() - succeeded);
    response["results"] = json!(results);
    Ok(response)
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AttachmentOrigin {
    pub session_id: Option<String>,
    pub workspace_root: String,
    pub host_id: Option<String>,
    pub channel: String,
    pub generation: u64,
}

impl AttachmentOrigin {
    pub fn scope_key(&self) -> String {
        json!([self.host_id, self.session_id, self.workspace_root, self.channel]).to_string()
    }

    pub fn accepts(&self, result: &Self) -> bool {
        self.generation == result.generation
            && self.scope_key() == result.scope_key()
            && self.host_id == result.host_id
    }

    pub fn route(&self, path: &str) -> String {
        match self.host_id.as_deref().filter(|host| !host.is_empty()) {
            Some(host) => format!("/api/v1/hosts/{}/proxy{path}", url_escape_segment(host)),
            None => path.to_string(),
        }
    }

    pub fn media_key(&self, file_id: &str) -> String {
        url_escape_segment(&json!([self.host_id, self.session_id, file_id]).to_string())
    }
}

pub fn resolve_attachment_origin(http: &Http, origin: &AttachmentOrigin) -> Result<AttachmentOrigin, String> {
    let host = match origin.session_id.as_deref() {
        Some(session_id) => http.host_router.ownerOf(session_id),
        None => resolve_workspace_id_for_owner(http, &origin.workspace_root, Some(origin.host_id.as_deref()))?
            .and_then(|workspace_id| http.host_router.workspaceHost(&workspace_id)),
    }.filter(|host| !host.is_empty());
    if origin.host_id != host {
        return Err("attachment owner changed before upload".to_string());
    }
    if host.as_deref().is_some_and(|host| http.host_router.hostsKnown() && http.host_router.hostStatus(host).as_deref() != Some("ready")) {
        return Err("attachment host is not ready".to_string());
    }
    Ok(origin.clone())
}

pub fn attachment_media_path(http: &Http, origin: &AttachmentOrigin, file_id: &str) -> Result<String, String> {
    let origin = resolve_attachment_origin(http, origin)?;
    let path = match file_id.strip_prefix("s:") {
        Some(file_id) => {
            let session_id = origin.session_id.as_deref().ok_or("session media requires its origin session")?;
            format!("/api/v1/sessions/{}/media/{}", url_escape_segment(session_id), url_escape_segment(file_id))
        }
        None => format!("/api/v1/files/{}", url_escape_segment(file_id)),
    };
    Ok(origin.route(&path))
}

pub fn validate_attachment_owners(http: &Http, session_id: &str, files: &[UploadedFile]) -> Result<(), String> {
    let host = http.host_router.ownerOf(session_id).filter(|host| !host.is_empty());
    if files.iter().any(|file| file.origin.host_id != host) {
        return Err("attachment owner does not match the prompt session".to_string());
    }
    Ok(())
}

#[derive(Clone, Debug)]
pub struct UploadedFile {
    pub origin: AttachmentOrigin,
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

pub fn resource_config_item_path(name: &str, client_version: &str) -> String {
    format!(
        "/api/v1/resource-configs/{}?client_version={}",
        url_escape_segment(name),
        url_escape_segment(client_version)
    )
}

pub fn resource_config_item_shown_path(name: &str) -> String {
    format!("/api/v1/resource-configs/{}/shown", url_escape_segment(name))
}

pub fn get_resource_config_item(
    http: &Http,
    name: &str,
    client_version: &str,
) -> Result<Option<Value>, String> {
    let path = resource_config_item_path(name, client_version);
    let data = http.request("GET", &path, None)?;
    Ok(data.get("item").filter(|item| !item.is_null()).cloned())
}

pub fn mark_resource_config_item_shown(http: &Http, name: &str, id: &str) -> Result<(), String> {
    let path = resource_config_item_shown_path(name);
    http.request("POST", &path, Some(json!({ "id": id })))?;
    Ok(())
}

pub fn url_metadata_path(url: &str) -> String {
    format!("/api/v1/url-metadata?url={}", url_escape_segment(url))
}

pub fn get_url_metadata(http: &Http, url: &str) -> Result<Value, String> {
    http.request_timeout("GET", &url_metadata_path(url), None, 8)
}

pub fn get_url_metadata_title(http: &Http, url: &str) -> Result<Option<String>, String> {
    let data = get_url_metadata(http, url)?;
    Ok(data.get("title").and_then(Value::as_str).map(str::to_string))
}

fn append_query(base: String, pairs: &[(&str, String)]) -> String {
    if pairs.is_empty() {
        return base;
    }
    let query: Vec<String> = pairs
        .iter()
        .map(|(k, v)| format!("{}={}", url_escape_segment(k), url_escape_segment(v)))
        .collect();
    format!("{base}?{}", query.join("&"))
}

fn encode_path_segments(path: &str) -> String {
    path.split('/')
        .map(url_escape_segment)
        .collect::<Vec<_>>()
        .join("/")
}

fn build_origin_rest_url(origin: &str, api_path: &str) -> String {
    let trimmed = origin.trim_end_matches('/');
    if api_path.starts_with('/') {
        format!("{trimmed}/api/v1{api_path}")
    } else {
        format!("{trimmed}/api/v1/{api_path}")
    }
}

pub fn superagent_events_ws_url(origin: &str) -> String {
    let trimmed = origin.trim_end_matches('/');
    let ws = if let Some(rest) = trimmed.strip_prefix("https://") {
        format!("wss://{rest}")
    } else if let Some(rest) = trimmed.strip_prefix("http://") {
        format!("ws://{rest}")
    } else {
        format!("ws://{trimmed}")
    };
    format!("{ws}/api/v1/superagent/events")
}

// --- Session / Turn / Rating / Context / Prompt / Queue / BTW ---

pub fn find_session_path(session_id: &str) -> String {
    format!("/api/v1/sessions/{}?hosts=include", url_escape_segment(session_id))
}

pub fn find_session(http: &Http, session_id: &str) -> Result<Value, String> {
    http.request("GET", &find_session_path(session_id), None)
}

pub fn evaluate_session_rating(http: &Http, session_id: &str, turn_id: &str) -> Result<Value, String> {
    let path = format!("/api/v1/sessions/{}/rating", url_escape_segment(session_id));
    http.request("POST", &path, Some(json!({ "op": "evaluate", "turn_id": turn_id })))
}

pub fn report_session_rating(http: &Http, session_id: &str, report: Value) -> Result<(), String> {
    let path = format!("/api/v1/sessions/{}/rating", url_escape_segment(session_id));
    http.request("POST", &path, Some(report))?;
    Ok(())
}

pub fn turn_file_changes_path(session_id: &str, turn_number: i64) -> String {
    append_query(
        format!("/api/v1/sessions/{}/file-history/changes", url_escape_segment(session_id)),
        &[("turn_number", turn_number.to_string())],
    )
}

pub fn get_turn_file_changes(http: &Http, session_id: &str, turn_number: i64) -> Result<Option<Vec<Value>>, String> {
    let data = http.request("GET", &turn_file_changes_path(session_id, turn_number), None)?;
    if data.get("recorded").and_then(Value::as_bool) == Some(false) {
        return Ok(None);
    }
    Ok(Some(
        data.get("changes")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default(),
    ))
}

pub fn turn_file_content_path(
    session_id: &str,
    turn_number: i64,
    file_path: &str,
    phase: Option<&str>,
) -> String {
    let mut pairs = vec![
        ("turn_number", turn_number.to_string()),
        ("path", file_path.to_string()),
    ];
    if let Some(p) = phase {
        pairs.push(("phase", p.to_string()));
    }
    append_query(
        format!("/api/v1/sessions/{}/file-history/content", url_escape_segment(session_id)),
        &pairs,
    )
}

pub fn get_turn_file_content(
    http: &Http,
    session_id: &str,
    turn_number: i64,
    file_path: &str,
    phase: Option<&str>,
) -> Result<Option<Value>, String> {
    let data = http.request("GET", &turn_file_content_path(session_id, turn_number, file_path, phase), None)?;
    Ok(data.get("content").filter(|v| !v.is_null()).cloned())
}

pub fn takeover_session_lock(http: &Http, session_id: &str) -> Result<(), String> {
    let path = format!("/api/v1/sessions/{}:takeover", url_escape_segment(session_id));
    http.request("POST", &path, Some(json!({})))?;
    Ok(())
}

pub fn session_context_items_path(
    session_id: &str,
    agent_id: Option<&str>,
    roles: Option<&[&str]>,
    role: Option<&str>,
    offset: Option<i64>,
    limit: Option<i64>,
) -> String {
    let mut pairs = Vec::new();
    if let Some(a) = agent_id {
        pairs.push(("agent_id", a.to_string()));
    }
    if let Some(list) = roles.filter(|r| !r.is_empty()) {
        for r in list {
            pairs.push(("role", (*r).to_string()));
        }
    } else if let Some(r) = role {
        pairs.push(("role", r.to_string()));
    }
    if let Some(o) = offset {
        pairs.push(("offset", o.to_string()));
    }
    if let Some(l) = limit {
        pairs.push(("limit", l.to_string()));
    }
    append_query(
        format!("/api/v1/sessions/{}/context/items", url_escape_segment(session_id)),
        &pairs,
    )
}

pub fn get_session_context_items(
    http: &Http,
    session_id: &str,
    agent_id: Option<&str>,
    roles: Option<&[&str]>,
    role: Option<&str>,
    offset: Option<i64>,
    limit: Option<i64>,
) -> Result<Value, String> {
    http.request(
        "GET",
        &session_context_items_path(session_id, agent_id, roles, role, offset, limit),
        None,
    )
}

pub fn get_session_context_item(
    http: &Http,
    session_id: &str,
    item_id: &str,
    agent_id: Option<&str>,
) -> Result<Value, String> {
    let mut pairs = Vec::new();
    if let Some(a) = agent_id {
        pairs.push(("agent_id", a.to_string()));
    }
    let path = append_query(
        format!(
            "/api/v1/sessions/{}/context/items/{}",
            url_escape_segment(session_id),
            url_escape_segment(item_id)
        ),
        &pairs,
    );
    http.request("GET", &path, None)
}

pub fn steer_prompts(http: &Http, session_id: &str, prompt_ids: &[String]) -> Result<(bool, Vec<String>), String> {
    let path = format!("/api/v1/sessions/{}/prompts:steer", url_escape_segment(session_id));
    let data = http.request("POST", &path, Some(json!({ "prompt_ids": prompt_ids })))?;
    let steered = data.get("steered").and_then(Value::as_bool).unwrap_or(false);
    let ids = data
        .get("prompt_ids")
        .and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(|v| v.as_str().map(str::to_string)).collect())
        .unwrap_or_default();
    Ok((steered, ids))
}

pub fn abort_prompt(http: &Http, session_id: &str, prompt_id: &str) -> Result<bool, String> {
    let path = format!(
        "/api/v1/sessions/{}/prompts/{}:abort",
        url_escape_segment(session_id),
        url_escape_segment(prompt_id)
    );
    let data = http.request_allow("POST", &path, None, 40903)?;
    Ok(data.get("aborted").and_then(Value::as_bool).unwrap_or(false))
}

pub fn abort_queued_prompt(http: &Http, session_id: &str, agent_id: &str, prompt_id: &str) -> Result<bool, String> {
    let path = format!(
        "/api/v1/sessions/{}/agents/{}/queue/{}:abort",
        url_escape_segment(session_id),
        url_escape_segment(agent_id),
        url_escape_segment(prompt_id)
    );
    let data = http.request("POST", &path, Some(json!({})))?;
    Ok(data.get("aborted").and_then(Value::as_bool).unwrap_or(false))
}

pub fn move_queued_prompt(
    http: &Http,
    session_id: &str,
    agent_id: &str,
    prompt_id: &str,
    before_prompt_id: Option<&str>,
) -> Result<(), String> {
    let path = format!(
        "/api/v1/sessions/{}/agents/{}/queue/{}:move",
        url_escape_segment(session_id),
        url_escape_segment(agent_id),
        url_escape_segment(prompt_id)
    );
    let mut body = serde_json::Map::new();
    if let Some(before) = before_prompt_id {
        body.insert("before_prompt_id".to_string(), json!(before));
    }
    http.request("POST", &path, Some(Value::Object(body)))?;
    Ok(())
}

pub fn start_btw(http: &Http, session_id: &str) -> Result<String, String> {
    let path = format!("/api/v1/sessions/{}:btw", url_escape_segment(session_id));
    let data = http.request("POST", &path, Some(json!({})))?;
    Ok(data.get("agent_id").and_then(Value::as_str).unwrap_or("").to_string())
}

pub fn cancel_prompt_prediction(
    http: &Http,
    session_id: &str,
    prediction_id: &str,
    reason: Option<&str>,
) -> Result<bool, String> {
    let path = format!("/api/v1/sessions/{}:cancel-prompt-prediction", url_escape_segment(session_id));
    let mut body = serde_json::Map::new();
    body.insert("prediction_id".to_string(), json!(prediction_id));
    if let Some(r) = reason {
        body.insert("reason".to_string(), json!(r));
    }
    let data = http.request("POST", &path, Some(Value::Object(body)))?;
    Ok(data.get("cancelled").and_then(Value::as_bool).unwrap_or(false))
}

// --- Capabilities & Plugins ---

pub fn get_capability(http: &Http, capability_id: &str) -> Result<Value, String> {
    let path = format!("/api/v1/capabilities/{}", url_escape_segment(capability_id));
    http.request("GET", &path, None)
}

pub fn install_capability(
    http: &Http,
    capability_id: &str,
    stop_running_processes: Option<bool>,
) -> Result<Value, String> {
    let path = format!("/api/v1/capabilities/{}:install", url_escape_segment(capability_id));
    let mut body = serde_json::Map::new();
    if let Some(stop) = stop_running_processes {
        body.insert("stopRunningProcesses".to_string(), json!(stop));
    }
    http.request("POST", &path, Some(Value::Object(body)))
}

pub fn get_plugin_info(http: &Http, plugin_id: &str, locale: Option<&str>) -> Result<Value, String> {
    let mut pairs = Vec::new();
    if let Some(l) = locale {
        pairs.push(("locale", l.to_string()));
    }
    let path = append_query(format!("/api/v1/plugins/{}", url_escape_segment(plugin_id)), &pairs);
    http.request("GET", &path, None)
}

pub fn preview_plugin(http: &Http, input: Value) -> Result<Value, String> {
    http.request_timeout("POST", "/api/v1/plugins/preview", Some(input), 180)
}

pub fn install_plugin(http: &Http, input: Value) -> Result<Value, String> {
    http.request_timeout("POST", "/api/v1/plugins", Some(input), 180)
}

pub fn set_plugin_mcp_server_enabled(
    http: &Http,
    plugin_id: &str,
    server_name: &str,
    enabled: bool,
) -> Result<(), String> {
    let action = if enabled { "enable" } else { "disable" };
    let path = format!(
        "/api/v1/plugins/{}/mcp-servers/{}:{action}",
        url_escape_segment(plugin_id),
        url_escape_segment(server_name)
    );
    http.request("POST", &path, Some(json!({})))?;
    Ok(())
}

pub fn reload_plugins(http: &Http) -> Result<Value, String> {
    http.request("POST", "/api/v1/plugins:reload", Some(json!({})))
}

pub fn check_plugin_updates(http: &Http) -> Result<Vec<Value>, String> {
    let data = http.request("GET", "/api/v1/plugins/updates", None)?;
    Ok(data.get("updates").and_then(Value::as_array).cloned().unwrap_or_default())
}

pub fn list_plugin_commands(http: &Http) -> Result<Vec<Value>, String> {
    let data = http.request("GET", "/api/v1/plugins/commands", None)?;
    Ok(data.get("commands").and_then(Value::as_array).cloned().unwrap_or_default())
}

pub fn activate_plugin_command(
    http: &Http,
    session_id: &str,
    plugin_id: &str,
    command_name: &str,
    args: Option<&str>,
) -> Result<(), String> {
    let path = format!("/api/v1/sessions/{}/plugin-commands:activate", url_escape_segment(session_id));
    let mut body = serde_json::Map::new();
    body.insert("plugin_id".to_string(), json!(plugin_id));
    body.insert("command_name".to_string(), json!(command_name));
    if let Some(a) = args {
        body.insert("args".to_string(), json!(a));
    }
    http.request("POST", &path, Some(Value::Object(body)))?;
    Ok(())
}

// --- Filesystem & Workspaces & Worktrees ---

pub fn list_directory(http: &Http, session_id: &str, input: Value) -> Result<Value, String> {
    let path = format!("/api/v1/sessions/{}/fs:list", url_escape_segment(session_id));
    http.request("POST", &path, Some(input))
}

pub fn list_workspace_directory(http: &Http, workspace: &str, mut input: Value) -> Result<Value, String> {
    if let Some(obj) = input.as_object_mut() {
        obj.insert("workspace".to_string(), json!(workspace));
    } else {
        input = json!({ "workspace": workspace });
    }
    http.request("POST", "/api/v1/workspace/fs:list", Some(input))
}

pub fn grep_files(
    http: &Http,
    session_id: &str,
    pattern: &str,
    regex: Option<bool>,
    case_sensitive: Option<bool>,
) -> Result<Value, String> {
    let path = format!("/api/v1/sessions/{}/fs:grep", url_escape_segment(session_id));
    let mut body = serde_json::Map::new();
    body.insert("pattern".to_string(), json!(pattern));
    if let Some(r) = regex {
        body.insert("regex".to_string(), json!(r));
    }
    if let Some(cs) = case_sensitive {
        body.insert("case_sensitive".to_string(), json!(cs));
    }
    http.request("POST", &path, Some(Value::Object(body)))
}

pub fn get_file_download_path(session_id: &str, file_path: &str, allow_external_symlinks: bool) -> String {
    let suffix = if allow_external_symlinks { "?allow_external_symlinks=true" } else { "" };
    format!(
        "/api/v1/sessions/{}/fs/{}:download{suffix}",
        url_escape_segment(session_id),
        encode_path_segments(file_path)
    )
}

pub fn get_file_download_url(
    origin: &str,
    session_id: &str,
    file_path: &str,
    allow_external_symlinks: bool,
) -> String {
    let api_path = get_file_download_path(session_id, file_path, allow_external_symlinks);
    build_origin_rest_url(origin, api_path.strip_prefix("/api/v1").unwrap_or(&api_path))
}

pub fn download_session_file(
    http: &Http,
    session_id: &str,
    file_path: &str,
    allow_external_symlinks: bool,
) -> Result<Vec<u8>, String> {
    http.request_bytes(&get_file_download_path(session_id, file_path, allow_external_symlinks))
}

pub fn read_host_file_content(http: &Http, file_path: &str) -> Result<Vec<u8>, String> {
    let path = append_query("/api/v1/fs:content".to_string(), &[("path", file_path.to_string())]);
    http.request_bytes(&path)
}

pub fn download_host_file(http: &Http, file_path: &str) -> Result<Vec<u8>, String> {
    read_host_file_content(http, file_path)
}

pub fn set_workspace_primary(http: &Http, workspace_id: &str, dir_path: &str) -> Result<Value, String> {
    let path = format!("/api/v1/workspaces/{}/primary", url_escape_segment(workspace_id));
    http.request("POST", &path, Some(json!({ "path": dir_path })))
}

pub fn add_workspace_dir(
    http: &Http,
    workspace_id: &str,
    dir_path: &str,
    persist: Option<bool>,
) -> Result<Value, String> {
    let path = format!("/api/v1/workspaces/{}/add-dir", url_escape_segment(workspace_id));
    let mut body = serde_json::Map::new();
    body.insert("path".to_string(), json!(dir_path));
    if let Some(p) = persist {
        body.insert("persist".to_string(), json!(p));
    }
    http.request("POST", &path, Some(Value::Object(body)))
}

pub fn lookup_worktree(http: &Http, dir_path: &str) -> Result<Value, String> {
    http.request("POST", "/api/v1/worktrees:lookup", Some(json!({ "path": dir_path })))
}

// --- Providers, Managed Workspaces & OAuth ---

pub fn get_catalog_provider(http: &Http, catalog_id: &str) -> Result<Value, String> {
    let path = format!("/api/v1/catalog/providers/{}", url_escape_segment(catalog_id));
    http.request("GET", &path, None)
}

pub fn refresh_provider(http: &Http, provider_id: &str) -> Result<Value, String> {
    let path = format!("/api/v1/providers/{}:refresh", url_escape_segment(provider_id));
    http.request("POST", &path, None)
}

pub fn refresh_all_providers(http: &Http) -> Result<Value, String> {
    http.request("POST", "/api/v1/providers:refresh", None)
}

pub fn list_managed_workspaces(http: &Http) -> Result<Value, String> {
    http.request("GET", "/api/v1/oauth/workspaces", None)
}

pub fn switch_managed_workspace(http: &Http, business_id: Option<&str>) -> Result<Value, String> {
    let target = match business_id {
        Some(id) => json!({ "kind": "business", "business_id": id }),
        None => json!({ "kind": "personal" }),
    };
    http.request("POST", "/api/v1/oauth/workspaces/switch", Some(json!({ "target": target })))
}

pub fn list_open_platform_models(http: &Http, platform_id: &str, api_key: &str) -> Result<Value, String> {
    http.request(
        "POST",
        "/api/v1/oauth/open-platform/models",
        Some(json!({ "platform_id": platform_id, "api_key": api_key })),
    )
}

pub fn apply_open_platform_login(
    http: &Http,
    platform_id: &str,
    api_key: &str,
    model_id: &str,
    thinking: Option<bool>,
    effort: Option<&str>,
) -> Result<Value, String> {
    let mut body = serde_json::Map::new();
    body.insert("platform_id".to_string(), json!(platform_id));
    body.insert("api_key".to_string(), json!(api_key));
    body.insert("model_id".to_string(), json!(model_id));
    if let Some(th) = thinking {
        body.insert("thinking".to_string(), json!(th));
    }
    if let Some(ef) = effort {
        body.insert("effort".to_string(), json!(ef));
    }
    http.request_timeout("POST", "/api/v1/oauth/open-platform/apply", Some(Value::Object(body)), 60)
}

pub fn start_google_ai_plan_login(http: &Http) -> Result<Value, String> {
    http.request("POST", "/api/v1/oauth/google-ai-plan/login", Some(json!({})))
}

pub fn poll_google_ai_plan_login(http: &Http) -> Result<Value, String> {
    http.request("GET", "/api/v1/oauth/google-ai-plan/login", None)
}

pub fn cancel_google_ai_plan_login(http: &Http) -> Result<(), String> {
    http.request("DELETE", "/api/v1/oauth/google-ai-plan/login", None)?;
    Ok(())
}

// --- Tower, Goal Queue, Locale, HelloWorld, Plan, Export, Optimize, Shell ---

pub fn get_session_tower_status(http: &Http, session_id: &str) -> Result<Value, String> {
    let path = format!("/api/v1/sessions/{}/tower", url_escape_segment(session_id));
    http.request("GET", &path, None)
}

pub fn get_session_goal_queue(http: &Http, session_id: &str) -> Result<Value, String> {
    let path = format!("/api/v1/sessions/{}/goal-queue", url_escape_segment(session_id));
    http.request("GET", &path, None)
}

pub fn append_session_goal_queue_item(
    http: &Http,
    session_id: &str,
    objective: &str,
    completion_criterion: Option<&str>,
) -> Result<Value, String> {
    let path = format!("/api/v1/sessions/{}/goal-queue", url_escape_segment(session_id));
    let body = match completion_criterion {
        Some(c) => json!({ "objective": objective, "completion_criterion": c }),
        None => json!({ "objective": objective }),
    };
    http.request("POST", &path, Some(body))
}

pub fn update_session_goal_queue_item(
    http: &Http,
    session_id: &str,
    goal_id: &str,
    objective: &str,
    completion_criterion: Option<&str>,
) -> Result<Value, String> {
    let path = format!(
        "/api/v1/sessions/{}/goal-queue/{}",
        url_escape_segment(session_id),
        url_escape_segment(goal_id)
    );
    let body = match completion_criterion {
        Some(c) => json!({ "objective": objective, "completion_criterion": c }),
        None => json!({ "objective": objective }),
    };
    http.request("PATCH", &path, Some(body))
}

pub fn remove_session_goal_queue_item(http: &Http, session_id: &str, goal_id: &str) -> Result<Value, String> {
    let path = format!(
        "/api/v1/sessions/{}/goal-queue/{}",
        url_escape_segment(session_id),
        url_escape_segment(goal_id)
    );
    http.request("DELETE", &path, None)
}

pub fn move_session_goal_queue_item(
    http: &Http,
    session_id: &str,
    goal_id: &str,
    direction: &str,
) -> Result<Value, String> {
    let path = format!(
        "/api/v1/sessions/{}/goal-queue/{}:move",
        url_escape_segment(session_id),
        url_escape_segment(goal_id)
    );
    http.request("POST", &path, Some(json!({ "direction": direction })))
}

pub fn restore_session_goal_queue_item(http: &Http, session_id: &str, goal: Value) -> Result<Value, String> {
    let path = format!("/api/v1/sessions/{}/goal-queue:restore", url_escape_segment(session_id));
    http.request("POST", &path, Some(goal))
}

pub fn get_engine_locale(http: &Http) -> Result<String, String> {
    let data = http.request("GET", "/api/v1/locale", None)?;
    Ok(data.get("locale").and_then(Value::as_str).unwrap_or("").to_string())
}

pub fn set_engine_locale(http: &Http, locale: &str) -> Result<String, String> {
    let data = http.request("POST", "/api/v1/locale", Some(json!({ "locale": locale })))?;
    Ok(data.get("locale").and_then(Value::as_str).unwrap_or("").to_string())
}

pub fn waive_session_hello_world(http: &Http, session_id: &str, item: &str) -> Result<Value, String> {
    let path = format!("/api/v1/sessions/{}/hello-world:waive", url_escape_segment(session_id));
    http.request("POST", &path, Some(json!({ "item": item })))
}

pub fn clear_plan(http: &Http, session_id: &str) -> Result<bool, String> {
    let path = format!("/api/v1/sessions/{}:clear-plan", url_escape_segment(session_id));
    let data = http.request("POST", &path, Some(json!({})))?;
    Ok(data.get("cleared").and_then(Value::as_bool).unwrap_or(false))
}

pub fn export_session_markdown(http: &Http, session_id: &str) -> Result<Value, String> {
    let path = format!("/api/v1/sessions/{}/export-md", url_escape_segment(session_id));
    http.request("POST", &path, Some(json!({})))
}

pub fn optimize_prompt_timeout_secs(timeout_ms: Option<u64>) -> u64 {
    let server_ms = timeout_ms.unwrap_or(90_000);
    server_ms.saturating_add(30_000).max(30_000).div_ceil(1000)
}

pub fn optimize_prompt(
    http: &Http,
    session_id: &str,
    text: &str,
    recent_turns: Option<&[String]>,
    timeout_ms: Option<u64>,
    thinking: Option<&str>,
    cancellation: Option<&HttpCancellation>,
) -> Result<String, String> {
    let path = format!("/api/v1/sessions/{}:optimize", url_escape_segment(session_id));
    let mut body = serde_json::Map::new();
    body.insert("text".to_string(), json!(text));
    if let Some(turns) = recent_turns {
        body.insert("recent_turns".to_string(), json!(turns));
    }
    if let Some(ms) = timeout_ms {
        body.insert("timeout_ms".to_string(), json!(ms));
    }
    if let Some(th) = thinking {
        body.insert("thinking".to_string(), json!(th));
    }
    let timeout_secs = optimize_prompt_timeout_secs(timeout_ms);
    let data = match cancellation {
        Some(cancellation) => http.request_timeout_cancellable(
            "POST", &path, Some(Value::Object(body)), timeout_secs, cancellation,
        ),
        None => http.request_timeout("POST", &path, Some(Value::Object(body)), timeout_secs),
    }?;
    data.get("prompt")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|prompt| !prompt.is_empty())
        .map(str::to_string)
        .ok_or_else(|| "invalid prompt optimizer response: missing or empty prompt".to_string())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GoalOptimizeAnswer {
    pub question_id: String,
    pub answers: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum GoalOptimizeResult {
    Questions(Vec<Value>),
    Result {
        objective: String,
        completion_criterion: Option<String>,
    },
}

pub fn goal_optimize_path(session_id: &str) -> String {
    format!("/api/v1/sessions/{}:optimize-goal", url_escape_segment(session_id))
}

pub fn session_goal_path(session_id: &str) -> String {
    format!("/api/v1/sessions/{}/goal", url_escape_segment(session_id))
}

pub fn parse_goal_optimize_response(data: &Value) -> GoalOptimizeResult {
    if data.get("kind").and_then(Value::as_str) == Some("questions") {
        let questions = data
            .get("questions")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .map(|q| {
                        let mut obj = serde_json::Map::new();
                        if let Some(id) = q.get("id") {
                            obj.insert("id".into(), id.clone());
                        }
                        if let Some(text) = q.get("question") {
                            obj.insert("question".into(), text.clone());
                        }
                        if let Some(header) = q.get("header") {
                            obj.insert("header".into(), header.clone());
                        }
                        if let Some(ms) = q.get("multi_select").or_else(|| q.get("multiSelect")) {
                            obj.insert("multiSelect".into(), ms.clone());
                        }
                        if let Some(ao) = q.get("allow_other").or_else(|| q.get("allowOther")) {
                            obj.insert("allowOther".into(), ao.clone());
                        }
                        let options = q
                            .get("options")
                            .and_then(Value::as_array)
                            .map(|opts| {
                                opts.iter()
                                    .map(|o| {
                                        let mut oo = serde_json::Map::new();
                                        if let Some(id) = o.get("id") {
                                            oo.insert("id".into(), id.clone());
                                        }
                                        if let Some(label) = o.get("label") {
                                            oo.insert("label".into(), label.clone());
                                        }
                                        if let Some(desc) = o.get("description") {
                                            oo.insert("description".into(), desc.clone());
                                        }
                                        Value::Object(oo)
                                    })
                                    .collect::<Vec<_>>()
                            })
                            .unwrap_or_default();
                        obj.insert("options".into(), Value::Array(options));
                        Value::Object(obj)
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        return GoalOptimizeResult::Questions(questions);
    }
    GoalOptimizeResult::Result {
        objective: data
            .get("objective")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        completion_criterion: data
            .get("completion_criterion")
            .or_else(|| data.get("completionCriterion"))
            .and_then(Value::as_str)
            .map(str::to_string),
    }
}

pub fn build_goal_optimize_body(
    objective: &str,
    completion_criterion: Option<&str>,
    answers: Option<&[GoalOptimizeAnswer]>,
    timeout_ms: Option<u64>,
    thinking: Option<&str>,
) -> Value {
    let mut body = serde_json::Map::new();
    body.insert("objective".into(), json!(objective));
    if let Some(criterion) = completion_criterion {
        body.insert("completion_criterion".into(), json!(criterion));
    }
    if let Some(items) = answers {
        body.insert(
            "answers".into(),
            Value::Array(
                items
                    .iter()
                    .map(|a| json!({ "question_id": a.question_id, "answers": a.answers }))
                    .collect(),
            ),
        );
    }
    if let Some(ms) = timeout_ms {
        body.insert("timeout_ms".into(), json!(ms));
    }
    if let Some(th) = thinking {
        body.insert("thinking".into(), json!(th));
    }
    Value::Object(body)
}

pub fn optimize_goal(
    http: &Http,
    session_id: &str,
    objective: &str,
    completion_criterion: Option<&str>,
    answers: Option<&[GoalOptimizeAnswer]>,
    timeout_ms: Option<u64>,
    thinking: Option<&str>,
) -> Result<GoalOptimizeResult, String> {
    let path = goal_optimize_path(session_id);
    let body = build_goal_optimize_body(objective, completion_criterion, answers, timeout_ms, thinking);
    let data = http.request_timeout(
        "POST",
        &path,
        Some(body),
        optimize_prompt_timeout_secs(timeout_ms),
    )?;
    Ok(parse_goal_optimize_response(&data))
}

pub fn edit_session_goal(
    http: &Http,
    session_id: &str,
    objective: &str,
    completion_criterion: Option<&str>,
) -> Result<Value, String> {
    let path = session_goal_path(session_id);
    let mut body = serde_json::Map::new();
    body.insert("objective".into(), json!(objective));
    if let Some(criterion) = completion_criterion {
        body.insert("completion_criterion".into(), json!(criterion));
    }
    http.request("PATCH", &path, Some(Value::Object(body)))
}

pub fn run_shell_command(
    http: &Http,
    session_id: &str,
    command: &str,
    command_id: Option<&str>,
) -> Result<Value, String> {
    let path = format!("/api/v1/sessions/{}:shell", url_escape_segment(session_id));
    let mut body = serde_json::Map::new();
    body.insert("command".to_string(), json!(command));
    if let Some(id) = command_id {
        body.insert("command_id".to_string(), json!(id));
    }
    http.request_timeout("POST", &path, Some(Value::Object(body)), 11 * 60)
}

pub fn cancel_shell_command(http: &Http, session_id: &str, command_id: &str) -> Result<bool, String> {
    let path = format!("/api/v1/sessions/{}:cancel-shell", url_escape_segment(session_id));
    let data = http.request("POST", &path, Some(json!({ "command_id": command_id })))?;
    Ok(data.get("cancelled").and_then(Value::as_bool).unwrap_or(false))
}

// --- MCP Server Management ---

pub fn list_mcp_servers(http: &Http, cwd: Option<&str>) -> Result<Value, String> {
    let pairs: Vec<(&str, String)> = cwd.map(|c| vec![("cwd", c.to_string())]).unwrap_or_default();
    http.request("GET", &append_query("/api/v1/mcp/servers".to_string(), &pairs), None)
}

pub fn get_mcp_server(http: &Http, name: &str, cwd: Option<&str>) -> Result<Value, String> {
    let pairs: Vec<(&str, String)> = cwd.map(|c| vec![("cwd", c.to_string())]).unwrap_or_default();
    let path = append_query(format!("/api/v1/mcp/servers/{}", url_escape_segment(name)), &pairs);
    http.request("GET", &path, None)
}

pub fn add_mcp_server(http: &Http, input: Value, cwd: Option<&str>) -> Result<Value, String> {
    let pairs: Vec<(&str, String)> = cwd.map(|c| vec![("cwd", c.to_string())]).unwrap_or_default();
    let path = append_query("/api/v1/mcp/servers".to_string(), &pairs);
    http.request("POST", &path, Some(input))
}

pub fn update_mcp_server(http: &Http, name: &str, input: Value, cwd: Option<&str>) -> Result<Value, String> {
    let pairs: Vec<(&str, String)> = cwd.map(|c| vec![("cwd", c.to_string())]).unwrap_or_default();
    let path = append_query(format!("/api/v1/mcp/servers/{}", url_escape_segment(name)), &pairs);
    http.request("PUT", &path, Some(input))
}

pub fn remove_mcp_server(http: &Http, name: &str, cwd: Option<&str>) -> Result<bool, String> {
    let pairs: Vec<(&str, String)> = cwd.map(|c| vec![("cwd", c.to_string())]).unwrap_or_default();
    let path = append_query(format!("/api/v1/mcp/servers/{}", url_escape_segment(name)), &pairs);
    let data = http.request("DELETE", &path, None)?;
    Ok(data.get("removed").and_then(Value::as_bool).unwrap_or(false))
}

pub fn test_mcp_server(http: &Http, input: Value) -> Result<Value, String> {
    http.request("POST", "/api/v1/mcp/servers:test", Some(input))
}

pub fn inspect_mcp_servers(http: &Http, input: Option<Value>) -> Result<Value, String> {
    http.request("POST", "/api/v1/mcp/servers:inspect", Some(input.unwrap_or_else(|| json!({}))))
}

// --- SuperAgent ---

pub fn get_super_agent_status(http: &Http) -> Result<Value, String> {
    http.request("GET", "/api/v1/superagent/status", None)
}

pub fn get_super_agent_health(http: &Http) -> Result<Value, String> {
    http.request("GET", "/api/v1/superagent/health", None)
}

pub fn list_super_agent_tickets_path(
    state: Option<&str>,
    action: Option<&str>,
    attention_only: Option<bool>,
    limit: Option<i64>,
) -> String {
    let mut pairs = Vec::new();
    if let Some(s) = state {
        pairs.push(("state", s.to_string()));
    }
    if let Some(a) = action {
        pairs.push(("action", a.to_string()));
    }
    if let Some(att) = attention_only {
        pairs.push(("attention_only", att.to_string()));
    }
    if let Some(l) = limit {
        pairs.push(("limit", l.to_string()));
    }
    append_query("/api/v1/superagent/tickets".to_string(), &pairs)
}

pub fn list_super_agent_tickets(
    http: &Http,
    state: Option<&str>,
    action: Option<&str>,
    attention_only: Option<bool>,
    limit: Option<i64>,
) -> Result<Vec<Value>, String> {
    let data = http.request("GET", &list_super_agent_tickets_path(state, action, attention_only, limit), None)?;
    Ok(data.get("tickets").and_then(Value::as_array).cloned().unwrap_or_default())
}

pub fn list_super_agent_spaces(http: &Http) -> Result<Vec<Value>, String> {
    let data = http.request("GET", "/api/v1/superagent/spaces", None)?;
    Ok(data.get("spaces").and_then(Value::as_array).cloned().unwrap_or_default())
}

pub fn create_super_agent_space(http: &Http, input: Value) -> Result<Value, String> {
    let data = http.request("POST", "/api/v1/superagent/spaces", Some(input))?;
    Ok(data.get("space").cloned().unwrap_or(data))
}

pub fn update_super_agent_space(http: &Http, id: &str, input: Value) -> Result<Value, String> {
    let path = format!("/api/v1/superagent/spaces/{}", url_escape_segment(id));
    let data = http.request("PATCH", &path, Some(input))?;
    Ok(data.get("space").cloned().unwrap_or(data))
}

pub fn write_super_agent_space_context(
    http: &Http,
    id: &str,
    context: &str,
    revision: &str,
) -> Result<Value, String> {
    let path = format!("/api/v1/superagent/spaces/{}/context", url_escape_segment(id));
    http.request("POST", &path, Some(json!({ "context": context, "revision": revision })))
}

pub fn get_super_agent_mode(http: &Http, session_id: &str) -> Result<bool, String> {
    let path = format!("/api/v1/sessions/{}:superagent-mode", url_escape_segment(session_id));
    let data = http.request("POST", &path, Some(json!({})))?;
    Ok(data.get("enabled").and_then(Value::as_bool).unwrap_or(false))
}

pub fn set_super_agent_mode(http: &Http, session_id: &str, enabled: bool) -> Result<Value, String> {
    let path = format!("/api/v1/sessions/{}:superagent-mode", url_escape_segment(session_id));
    http.request("POST", &path, Some(json!({ "enabled": enabled })))
}

pub fn get_super_agent_ticket(http: &Http, id: &str) -> Result<Value, String> {
    let path = format!("/api/v1/superagent/tickets/{}", url_escape_segment(id));
    let data = http.request("GET", &path, None)?;
    Ok(data.get("ticket").cloned().unwrap_or(data))
}

pub fn run_super_agent_ticket_action(
    http: &Http,
    id: &str,
    action: &str,
    body: Option<Value>,
) -> Result<bool, String> {
    let path = format!("/api/v1/superagent/tickets/{}:{action}", url_escape_segment(id));
    let data = http.request("POST", &path, Some(body.unwrap_or_else(|| json!({}))))?;
    Ok(data.get("applied").and_then(Value::as_bool).unwrap_or(false))
}

pub fn get_super_agent_policy(http: &Http) -> Result<Value, String> {
    let data = http.request("GET", "/api/v1/superagent/policy", None)?;
    Ok(data.get("policy").cloned().unwrap_or(data))
}

pub fn update_super_agent_policy(http: &Http, policy: Value) -> Result<Value, String> {
    let data = http.request("PATCH", "/api/v1/superagent/policy", Some(policy))?;
    Ok(data.get("policy").cloned().unwrap_or(data))
}

pub fn reset_super_agent_policy(http: &Http) -> Result<Value, String> {
    let data = http.request("POST", "/api/v1/superagent/policy:reset", Some(json!({})))?;
    Ok(data.get("policy").cloned().unwrap_or(data))
}

pub fn list_super_agent_evaluations_path(decision: Option<&str>, limit: Option<i64>) -> String {
    let mut pairs = Vec::new();
    if let Some(d) = decision {
        pairs.push(("decision", d.to_string()));
    }
    if let Some(l) = limit {
        pairs.push(("limit", l.to_string()));
    }
    append_query("/api/v1/superagent/evaluations".to_string(), &pairs)
}

pub fn list_super_agent_evaluations(
    http: &Http,
    decision: Option<&str>,
    limit: Option<i64>,
) -> Result<Vec<Value>, String> {
    let data = http.request("GET", &list_super_agent_evaluations_path(decision, limit), None)?;
    Ok(data.get("evaluations").and_then(Value::as_array).cloned().unwrap_or_default())
}

pub fn pause_super_agent(http: &Http) -> Result<bool, String> {
    let data = http.request("POST", "/api/v1/superagent/pause", Some(json!({})))?;
    Ok(data.get("paused").and_then(Value::as_bool).unwrap_or(false))
}

pub fn resume_super_agent(http: &Http) -> Result<bool, String> {
    let data = http.request("POST", "/api/v1/superagent/resume", Some(json!({})))?;
    Ok(data.get("paused").and_then(Value::as_bool).unwrap_or(false))
}

pub fn list_super_agent_sources(http: &Http) -> Result<Vec<Value>, String> {
    let data = http.request("GET", "/api/v1/superagent/sources", None)?;
    Ok(data.get("sources").and_then(Value::as_array).cloned().unwrap_or_default())
}

pub fn poll_super_agent_source(http: &Http, id: &str) -> Result<Value, String> {
    let path = format!("/api/v1/superagent/sources/{}:poll", url_escape_segment(id));
    http.request("POST", &path, Some(json!({})))
}

pub fn connect_super_agent_events(
    http: &Http,
    handlers: crate::packages::app_core::src::api::daemon::superagent_ws::SuperAgentSocketHandlers,
) -> crate::packages::app_core::src::api::daemon::superagent_ws::SuperAgentSocket {
    let token = http.token();
    let ws_url = superagent_events_ws_url(&format!("http://{}", http.addr));
    let socket = crate::packages::app_core::src::api::daemon::superagent_ws::SuperAgentSocket::new(
        crate::packages::app_core::src::api::daemon::superagent_ws::SuperAgentSocketOptions {
            ws_url,
            token: if token.is_empty() { None } else { Some(token) },
            handlers,
        },
    );
    socket.connect();
    socket
}

#[cfg(test)]
mod daemon_api_contract_tests {
    use super::*;

    #[core::prelude::v1::test]
    fn builds_exact_session_context_download_and_superagent_urls() {
        assert_eq!(
            find_session_path("s/1"),
            "/api/v1/sessions/s%2F1?hosts=include"
        );
        assert_eq!(
            turn_file_changes_path("s1", 3),
            "/api/v1/sessions/s1/file-history/changes?turn_number=3"
        );
        assert_eq!(
            turn_file_content_path("s1", 2, "src/a b.rs", Some("end")),
            "/api/v1/sessions/s1/file-history/content?turn_number=2&path=src%2Fa%20b.rs&phase=end"
        );
        assert_eq!(
            session_context_items_path("s1", Some("main"), Some(&["user", "assistant"]), Some("ignored"), Some(10), Some(25)),
            "/api/v1/sessions/s1/context/items?agent_id=main&role=user&role=assistant&offset=10&limit=25"
        );
        assert_eq!(
            get_file_download_path("s1", "dir/my file.txt", true),
            "/api/v1/sessions/s1/fs/dir/my%20file.txt:download?allow_external_symlinks=true"
        );
        assert_eq!(
            get_file_download_url("http://127.0.0.1:8787/", "s1", "a/b.txt", false),
            "http://127.0.0.1:8787/api/v1/sessions/s1/fs/a/b.txt:download"
        );
        assert_eq!(
            list_super_agent_tickets_path(Some("open"), None, Some(true), Some(20)),
            "/api/v1/superagent/tickets?state=open&attention_only=true&limit=20"
        );
        assert_eq!(
            list_super_agent_evaluations_path(Some("allow"), Some(5)),
            "/api/v1/superagent/evaluations?decision=allow&limit=5"
        );
        assert_eq!(
            superagent_events_ws_url("https://host.example/"),
            "wss://host.example/api/v1/superagent/events"
        );
        assert_eq!(optimize_prompt_timeout_secs(None), 120);
        assert_eq!(optimize_prompt_timeout_secs(Some(1000)), 31);
        assert_eq!(optimize_prompt_timeout_secs(Some(9000)), 39);
        assert_eq!(optimize_prompt_timeout_secs(Some(300_000)), 330);
        assert_eq!(optimize_prompt_timeout_secs(Some(1501)), 32);
        assert_eq!(goal_optimize_path("s 1"), "/api/v1/sessions/s%201:optimize-goal");
        assert_eq!(session_goal_path("s 1"), "/api/v1/sessions/s%201/goal");
        let body = build_goal_optimize_body(
            "Ship v2",
            Some("All tests pass"),
            Some(&[GoalOptimizeAnswer {
                question_id: "q1".into(),
                answers: vec!["a".into()],
            }]),
            Some(45_000),
            Some("high"),
        );
        assert_eq!(body["objective"], "Ship v2");
        assert_eq!(body["completion_criterion"], "All tests pass");
        assert_eq!(body["answers"][0]["question_id"], "q1");
        assert_eq!(body["timeout_ms"], 45_000);
        assert_eq!(body["thinking"], "high");
        match parse_goal_optimize_response(&json!({
            "kind": "questions",
            "questions": [{
                "id": "q1",
                "question": "Scope?",
                "multi_select": true,
                "allow_other": false,
                "options": [{ "id": "o1", "label": "Full", "description": "All" }]
            }]
        })) {
            GoalOptimizeResult::Questions(qs) => {
                assert_eq!(qs.len(), 1);
                assert_eq!(qs[0]["multiSelect"], true);
                assert_eq!(qs[0]["allowOther"], false);
                assert_eq!(qs[0]["options"][0]["description"], "All");
            }
            _ => panic!("expected questions"),
        }
        match parse_goal_optimize_response(&json!({
            "kind": "result",
            "objective": "Better goal",
            "completion_criterion": "Green CI"
        })) {
            GoalOptimizeResult::Result { objective, completion_criterion } => {
                assert_eq!(objective, "Better goal");
                assert_eq!(completion_criterion.as_deref(), Some("Green CI"));
            }
            _ => panic!("expected result"),
        }
    }
}

#[cfg(test)]
mod resource_config_api_tests {
    use super::{resource_config_item_path, resource_config_item_shown_path, url_metadata_path};

    #[core::prelude::v1::test]
    fn builds_encoded_resource_config_paths() {
        assert_eq!(
            resource_config_item_path("desktop_announcement", "1.7.1"),
            "/api/v1/resource-configs/desktop_announcement?client_version=1.7.1"
        );
        assert_eq!(
            resource_config_item_path("a/b c", "1.7.1 beta"),
            "/api/v1/resource-configs/a%2Fb%20c?client_version=1.7.1%20beta"
        );
        assert_eq!(
            resource_config_item_shown_path("desktop_announcement"),
            "/api/v1/resource-configs/desktop_announcement/shown"
        );
        assert_eq!(
            url_metadata_path("https://example.com/a b?x=1"),
            "/api/v1/url-metadata?url=https%3A%2F%2Fexample.com%2Fa%20b%3Fx%3D1"
        );
    }
}

pub fn non_empty(value: Option<&str>) -> Option<&str> {
    value.filter(|s| !s.is_empty())
}

pub fn blob_to_base64(bytes: &[u8]) -> String {
    base64_encode(bytes)
}

pub fn is_text_like_mime(mime: Option<&str>) -> bool {
    let lower = mime.unwrap_or("").to_ascii_lowercase();
    let mime = lower.split(';').next().unwrap_or("").trim();
    mime.is_empty() || mime.starts_with("text/") || [
        "json", "xml", "javascript", "typescript", "x-yaml", "yaml", "svg", "x-sh",
        "x-python", "markdown", "csv", "html", "css",
    ].iter().any(|suffix| mime.ends_with(suffix))
}

pub fn safe_export_file_name(content_disposition: Option<&str>, fallback: &str) -> String {
    let Some(cd) = content_disposition else {
        return fallback.to_string();
    };
    let fields: Vec<_> = cd.split(';').filter_map(|field| field.trim().split_once('=')).collect();
    let encoded = fields.iter().find_map(|(name, value)| {
        (name.trim().eq_ignore_ascii_case("filename*")
            && value.trim().get(..7).is_some_and(|prefix| prefix.eq_ignore_ascii_case("UTF-8''")))
            .then(|| value.trim()[7..].trim().trim_matches('"'))
    });
    let candidate = if let Some(encoded) = encoded {
        let mut bytes = Vec::with_capacity(encoded.len());
        let mut input = encoded.as_bytes().iter().copied();
        while let Some(byte) = input.next() {
            if byte == b'%' {
                let Some(high) = input.next().and_then(|value| (value as char).to_digit(16)) else { return fallback.to_string(); };
                let Some(low) = input.next().and_then(|value| (value as char).to_digit(16)) else { return fallback.to_string(); };
                bytes.push((high * 16 + low) as u8);
            } else {
                bytes.push(byte);
            }
        }
        match String::from_utf8(bytes) {
            Ok(value) => Some(value),
            Err(_) => return fallback.to_string(),
        }
    } else {
        fields.iter().find_map(|(name, value)| name.trim().eq_ignore_ascii_case("filename")
            .then(|| value.trim().trim_matches('"').to_string()))
    };
    let Some(name) = candidate else {
        return fallback.to_string();
    };
    if name.is_empty()
        || name.encode_utf16().count() > 200
        || name == "."
        || name == ".."
        || name.chars().any(|c| c.is_control() || c == '/' || c == '\\')
        || !name.to_lowercase().ends_with(".zip")
    {
        return fallback.to_string();
    }
    name
}

pub fn error_trace_metadata(err: &Value) -> Value {
    let str_opt = |k: &str| err.get(k).and_then(Value::as_str);
    let num_opt = |k: &str| err.get(k).and_then(Value::as_i64);
    serde_json::json!({
        "errorName": str_opt("name").unwrap_or("Error"),
        "errorCode": num_opt("code"),
        "requestId": str_opt("requestId"),
        "phase": str_opt("phase"),
        "httpStatus": num_opt("status"),
    })
}

pub fn from_wire_managed_workspace(entry: &Value) -> Value {
    let kind = entry.get("kind").and_then(Value::as_str).unwrap_or("personal");
    if kind == "business" {
        serde_json::json!({
            "kind": "business",
            "key": entry.get("key").cloned().unwrap_or(Value::Null),
            "businessId": entry.get("business_id").cloned().unwrap_or(Value::Null),
            "name": entry.get("name").cloned().unwrap_or(Value::Null),
            "status": entry.get("status").cloned().unwrap_or(Value::Null),
            "current": entry.get("current").and_then(Value::as_bool).unwrap_or(false),
            "disabled": entry.get("disabled").and_then(Value::as_bool).unwrap_or(false),
            "switchable": entry.get("switchable").and_then(Value::as_bool).unwrap_or(false),
            "nickname": entry.get("nickname").cloned().unwrap_or(Value::Null),
            "roles": entry.get("roles").cloned().unwrap_or_else(|| serde_json::json!([])),
        })
    } else {
        serde_json::json!({
            "kind": "personal",
            "key": entry.get("key").cloned().unwrap_or(Value::Null),
            "name": entry.get("name").cloned().unwrap_or(Value::Null),
            "current": entry.get("current").and_then(Value::as_bool).unwrap_or(false),
            "disabled": entry.get("disabled").and_then(Value::as_bool).unwrap_or(false),
            "switchable": entry.get("switchable").and_then(Value::as_bool).unwrap_or(false),
            "roles": entry.get("roles").cloned().unwrap_or_else(|| serde_json::json!([])),
        })
    }
}

pub fn from_wire_managed_error(data: &Value) -> Value {
    serde_json::json!({
        "kind": "error",
        "message": data.get("message").and_then(Value::as_str).unwrap_or(""),
        "status": data.get("status").cloned().unwrap_or(Value::Null),
        "errorCode": data.get("error_code").cloned().unwrap_or(Value::Null),
    })
}

pub fn from_wire_quota_reset_card(entry: &Value) -> Value {
    serde_json::json!({
        "id": entry.get("id").cloned().unwrap_or(Value::Null),
        "cardName": entry.get("card_name").cloned().unwrap_or(Value::Null),
        "status": entry.get("status").cloned().unwrap_or(Value::Null),
        "expiredAt": entry.get("expired_at").cloned().unwrap_or(Value::Null),
        "usedAt": entry.get("used_at").cloned().unwrap_or(Value::Null),
    })
}

fn mapped_fields(input: &Value, fields: &[(&str, &str)]) -> Value {
    crate::packages::app_core::src::api::daemon::mappers::map_record_fields(input, fields)
}

pub fn map_suggest_result(raw: &Value) -> Value {
    let items: Vec<_> = raw.get("items").and_then(Value::as_array).into_iter().flatten()
        .map(|item| mapped_fields(item, &[
            ("path", "path"), ("name", "name"), ("kind", "kind"), ("score", "score"),
            ("match_positions", "matchPositions"),
        ])).collect();
    serde_json::json!({ "items": items, "truncated": raw.get("truncated").cloned().unwrap_or(Value::Bool(false)) })
}

pub fn to_app_google_ai_plan_login_state(raw: &Value) -> Value {
    mapped_fields(raw, &[("status", "status"), ("auth_url", "authUrl"), ("email", "email"),
        ("error", "error"), ("default_model", "defaultModel")])
}

pub fn to_app_open_platform_model(raw: &Value) -> Value {
    mapped_fields(raw, &[("id", "id"), ("display_name", "displayName"), ("context_length", "contextLength"),
        ("supports_reasoning", "supportsReasoning"), ("supports_image_in", "supportsImageIn"),
        ("supports_video_in", "supportsVideoIn"), ("supports_tool_use", "supportsToolUse"),
        ("supports_thinking_type", "supportsThinkingType"), ("support_efforts", "supportEfforts"),
        ("default_effort", "defaultEffort")])
}

pub fn to_app_cron_task(raw: &Value) -> Value {
    mapped_fields(raw, &[("id", "id"), ("cron", "cron"), ("human_schedule", "humanSchedule"), ("prompt", "prompt"),
        ("created_at", "createdAt"), ("recurring", "recurring"), ("last_fired_at", "lastFiredAt"), ("next_fire_at", "nextFireAt")])
}

pub fn to_app_super_agent_space(raw: &Value) -> Value {
    mapped_fields(raw, &[("id", "id"), ("name", "name"), ("goal", "goal"), ("projects", "projects"),
        ("context", "context"), ("context_revision", "contextRevision"), ("created_at", "createdAt"),
        ("updated_at", "updatedAt")])
}

pub fn to_app_super_agent_space_view(raw: &Value) -> Value {
    let space = raw.get("space").map(to_app_super_agent_space).unwrap_or_else(|| to_app_super_agent_space(raw));
    let counts = raw.get("counts").cloned().unwrap_or_else(|| serde_json::json!({ "open": 0, "ended": 0 }));
    serde_json::json!({ "space": space, "counts": counts })
}

pub fn to_fetch_provider_models_result(raw: &Value) -> Value {
    if raw.get("ok").and_then(Value::as_bool) == Some(true) {
        let models: Vec<_> = raw.get("models").and_then(Value::as_array).into_iter().flatten()
            .map(|model| mapped_fields(model, &[("id", "id"), ("owned_by", "ownedBy")])).collect();
        return json!({ "ok": true, "models": models });
    }
    let mut result = mapped_fields(raw, &[("status", "status"), ("detail", "detail")]);
    result["ok"] = Value::Bool(false);
    result["kind"] = match raw.get("kind").and_then(Value::as_str).unwrap_or("") {
        "not_found" => json!("notFound"), "too_large" => json!("tooLarge"), kind => json!(kind),
    };
    result
}

pub fn to_provider_refresh_result(raw: &Value) -> Value {
    let changed: Vec<_> = raw.get("changed").and_then(Value::as_array).into_iter().flatten()
        .map(|entry| mapped_fields(entry, &[("provider_id", "providerId"), ("provider_name", "providerName"),
            ("added", "added"), ("removed", "removed")])).collect();
    let mut result = mapped_fields(raw, &[("unchanged", "unchanged"), ("failed", "failed")]);
    result["changed"] = json!(changed);
    if let Some(retired) = raw.get("retired_default") {
        result["retiredDefault"] = mapped_fields(retired, &[("from", "from"), ("to", "to"),
            ("from_display_name", "fromDisplayName")]);
    }
    result
}

pub fn to_wire_host_definition(input: &Value) -> Value {
    mapped_fields(input, &[("host", "host"), ("identityFile", "identity_file"),
        ("remoteBin", "remote_bin"), ("name", "name"), ("enabled", "enabled")])
}

pub fn to_wire_provider_fields(input: &Value) -> Value {
    mapped_fields(input, &[("displayName", "display_name"), ("apiKey", "api_key"),
        ("apiKeyEnv", "api_key_env"), ("customHeaders", "custom_headers"), ("env", "env"),
        ("baseUrl", "base_url"), ("defaultModel", "default_model")])
}

pub fn to_wire_provider_model(input: &Value) -> Value {
    mapped_fields(input, &[("model", "model"), ("maxContextSize", "max_context_size"),
        ("displayName", "display_name"), ("capabilities", "capabilities"), ("protocol", "protocol"),
        ("baseUrl", "base_url"), ("maxInputSize", "max_input_size"), ("maxOutputSize", "max_output_size"),
        ("supportEfforts", "support_efforts"), ("defaultEffort", "default_effort"),
        ("offEffort", "off_effort"), ("adaptiveThinking", "adaptive_thinking")])
}

fn app_agent_state_value(input: &Value) -> Value {
    let mut result = mapped_fields(input, &[("status", "status"), ("compacting", "compacting"), ("model", "model"), ("thinking", "thinking"),
        ("permission_mode", "permissionMode"), ("plan_mode", "planMode"), ("spec_mode", "specMode"), ("spec_goal", "specGoal"),
        ("swarm_mode", "swarmMode"), ("hello_world_mode", "helloWorldMode"), ("tower_mode", "towerMode"), ("plan_mode_available", "planModeAvailable"),
        ("swarm_mode_available", "swarmModeAvailable"), ("tower_mode_available", "towerModeAvailable"), ("goal_mode_available", "goalModeAvailable"),
        ("profile_revision", "profileRevision")]);
    if let Some(started) = input.get("compacting_started_at").and_then(Value::as_str) { result["compactingStartedAt"] = json!(crate::packages::app_core::src::api::daemon::mappers::parse_iso_millis(started)); }
    if let Some(pending) = input.get("pending_compaction") { result["pendingCompaction"] = mapped_fields(pending, &[("prompt_id", "promptId"), ("instruction", "instruction")]); }
    result
}

fn to_wire_managed_target(input: &Value) -> Result<Value, String> {
    match input.get("kind").and_then(Value::as_str) {
        Some("personal") => Ok(json!({ "kind": "personal" })),
        Some("business") => Ok(json!({ "kind": "business", "business_id": input.get("businessId").and_then(Value::as_str).ok_or("business workspace target requires businessId")? })),
        _ => Err("managed workspace target kind must be personal or business".into()),
    }
}

fn app_query_path(path: &str, input: &Value, fields: &[(&str, &str)]) -> String {
    let mut pairs = Vec::new();
    for (source, target) in fields {
        let Some(value) = input.get(*source).filter(|value| !value.is_null()) else { continue; };
        let items: Vec<&Value> = match value { Value::Array(items) => items.iter().collect(), other => vec![other] };
        for item in items {
            if item.is_null() { continue; }
            pairs.push((*target, item.as_str().map(str::to_string).unwrap_or_else(|| item.to_string())));
        }
    }
    append_query(path.to_string(), &pairs)
}

#[derive(Clone)]
pub struct DaemonKimiWebApi {
    http: Http,
    host_id: Option<String>,
    include_hosts: bool,
    ui_mode: String,
    disposed: Arc<std::sync::atomic::AtomicBool>,
    cancellation: crate::packages::app_core::src::api::daemon::http::HttpCancellation,
}

impl DaemonKimiWebApi {
    pub fn new(http: Http) -> Self {
        let cancellation = crate::packages::app_core::src::api::daemon::http::HttpCancellation::default();
        let http = Http { token: Arc::new(std::sync::Mutex::new(http.token())), ..http };
        http.attach_lifecycle(cancellation.clone());
        Self {
            http, host_id: None, include_hosts: true, ui_mode: "desktop".into(),
            disposed: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            cancellation,
        }
    }

    pub fn for_host(&self, host_id: &str) -> Self {
        Self { host_id: Some(host_id.to_string()), include_hosts: false, ..self.clone() }
    }

    pub fn dispose(&self) {
        self.disposed.store(true, std::sync::atomic::Ordering::SeqCst);
        self.cancellation.cancel();
    }

    fn request(&self, method: &str, path: &str, body: Option<Value>, timeout: u64) -> Result<Value, String> {
        if self.disposed.load(std::sync::atomic::Ordering::SeqCst) {
            return Err("daemon client disposed".into());
        }
        let path = format!("/api/v1{path}");
        let path = match self.host_id.as_deref() {
            Some(host) => format!("/api/v1/hosts/{}/proxy{path}", url_escape_segment(host)),
            None => path,
        };
        self.http.request_timeout_cancellable(method, &path, body, timeout, &self.cancellation)
    }

    fn path(&self, path: &str) -> String {
        match self.host_id.as_deref() {
            Some(host) => format!("/api/v1/hosts/{}/proxy/api/v1{path}", url_escape_segment(host)),
            None => format!("/api/v1{path}"),
        }
    }

    fn post_with_details(&self, path: &str, body: Value) -> Result<(Value, Value), String> {
        self.cancellation.check()?;
        let bytes = body.to_string().into_bytes();
        let (status, _, bytes) = self.http.request_raw("POST", &self.path(path), &[("Content-Type".into(), "application/json".into()), ("Accept".into(), "application/json".into())], &bytes)?;
        self.cancellation.check()?;
        let envelope: Value = serde_json::from_slice(&bytes).map_err(|error| format!("invalid daemon envelope: {error}"))?;
        let code = envelope.get("code").and_then(Value::as_i64).ok_or("daemon envelope is missing code")?;
        if code != 0 { return Err(format!("api code {code}: {}", envelope.get("msg").and_then(Value::as_str).unwrap_or(""))); }
        if !(200..300).contains(&status) { return Err(format!("HTTP {status}")); }
        Ok((envelope.get("data").cloned().unwrap_or(Value::Null), envelope.get("details").cloned().unwrap_or(Value::Null)))
    }

    fn get(&self, path: &str) -> Result<Value, String> {
        self.request("GET", path, None, 40)
    }

    fn post(&self, path: &str, body: Value) -> Result<Value, String> {
        self.request("POST", path, Some(body), 40)
    }

    fn tag_owner(&self, value: &mut Value) {
        let Some(id) = value.get("id").and_then(Value::as_str).map(str::to_string) else { return; };
        let session = value.get("createdAt").is_some();
        let known = if session { self.http.host_router.ownerOf(&id) } else { self.http.host_router.workspaceHost(&id) };
        let host = self.host_id.clone().or_else(|| value.get("hostId").and_then(Value::as_str).filter(|host| !host.is_empty()).map(str::to_string)).or(known);
        if let Some(host) = host.filter(|host| !host.is_empty()) {
            value["hostId"] = json!(host);
            if session { self.http.host_router.setSessionHost(&id, &host); }
            else { self.http.host_router.setWorkspaceHost(&id, &host); }
        }
        if session {
            if let Some(workspace) = value.get("workspaceId").and_then(Value::as_str) { self.http.host_router.setSessionWorkspace(&id, workspace); }
        }
    }

    fn request_allowed(&self, method: &str, path: &str, body: Option<Value>, allowed: &[i64]) -> Result<Value, String> {
        if self.disposed.load(std::sync::atomic::Ordering::SeqCst) { return Err("daemon client disposed".into()); }
        let path = match self.host_id.as_deref() {
            Some(host) => format!("/api/v1/hosts/{}/proxy/api/v1{path}", url_escape_segment(host)),
            None => format!("/api/v1{path}"),
        };
        let result = self.http.request_timeout_allow(method, &path, body, 40, allowed);
        if self.disposed.load(std::sync::atomic::Ordering::SeqCst) { return Err("daemon client disposed".into()); }
        result
    }

    fn session_value(&self, data: &Value) -> Result<Value, String> {
        let mut session = crate::packages::app_core::src::api::daemon::mappers::to_app_session_value(data)?;
        self.tag_owner(&mut session);
        Ok(session)
    }

    pub fn call(&self, method: &str, params: &Value) -> Result<Value, String> {
        use crate::packages::app_core::src::api::daemon::mappers::{
            to_app_catalog_provider_value, to_app_config_value, to_app_host_value,
            to_app_model_value, to_app_provider_value, to_app_session_value, to_app_workspace_value,
        };
        let args = params.as_array().ok_or_else(|| format!("{method}: expected argument array"))?;
        let arg = |index: usize| args.get(index).cloned().unwrap_or(Value::Null);
        let string = |index: usize| -> Result<&str, String> {
            args.get(index).and_then(Value::as_str).ok_or_else(|| format!("{method}: argument {index} must be a string"))
        };
        let list = |value: &Value, field: &str, map: fn(&Value) -> Value| -> Value {
            Value::Array(value.get(field).and_then(Value::as_array).into_iter().flatten().map(map).collect())
        };
        match method {
            "dispose" => { self.dispose(); Ok(Value::Null) }
            "readHostFileContent" => {
                use crate::packages::app_client::src::client::deps::KimiWebApi;
                let path = string(0)?;
                let blob = self.download_host_file(path, crate::packages::app_core::src::api::daemon::http::HttpBinaryOptions {
                    max_bytes: Some(10 * 1024 * 1024), ..Default::default()
                })?;
                let is_binary = !is_text_like_mime(Some(&blob.mime));
                let content = if is_binary { blob_to_base64(&blob.bytes) } else { String::from_utf8_lossy(&blob.bytes).into_owned() };
                Ok(json!({ "path": path, "content": content, "encoding": if is_binary { "base64" } else { "utf-8" },
                    "mime": blob.mime, "isBinary": is_binary, "size": blob.bytes.len(), "truncated": false }))
            }
            "resolveSessionReferences" => Ok(json!(resolve_session_references_http(&self.http, string(0)?))),
            "getRemoteControlStatus" => self.get("/remote-control"),
            "setRemoteControlEnabled" => self.post("/remote-control", json!({ "enabled": arg(0) })),
            "listRemoteControlDevices" => self.get("/remote-control/devices"),
            "renameRemoteControlDevice" => self.request("PATCH", &format!("/remote-control/devices/{}", url_escape_segment(string(0)?)), Some(json!({ "alias": string(1)? })), 40).map(|_| Value::Null),
            "deactivateRemoteControlDevice" => self.post(&format!("/remote-control/devices/{}/deactivate", url_escape_segment(string(0)?)), json!({})).map(|_| Value::Null),
            "deleteRemoteControlDevice" => self.request("DELETE", &format!("/remote-control/devices/{}", url_escape_segment(string(0)?)), None, 40).map(|_| Value::Null),
            "listSessions" | "listSessionIds" | "listSessionGroups" => {
                let input = arg(0);
                let mut query = mapped_fields(&input, &[("beforeId", "before_id"), ("afterId", "after_id"), ("pageSize", "page_size"),
                    ("pageToken", "page_token"), ("page", "page"), ("busy", "busy"), ("activities", "activity"), ("archived", "archived"),
                    ("hasPrompt", "has_prompt"), ("query", "query"), ("localOnly", "local_only"), ("updatedAfter", "updated_after"),
                    ("updatedBefore", "updated_before"), ("sort", "sort"), ("include", "include"), ("groupPageSize", "group_page_size")]);
                if let Some(workspaces) = input.get("workspaceIds").or_else(|| input.get("workspaceId")) { query["workspace_id"] = workspaces.clone(); }
                let cursor = input.get("workspaceId").is_some() && input.get("workspaceIds").is_none() && (input.get("beforeId").is_some() || input.get("afterId").is_some());
                if self.include_hosts && !(method == "listSessions" && cursor) { query["hosts"] = json!("include"); }
                if method == "listSessionIds" { query["fields"] = json!("id,archived"); }
                if method == "listSessionGroups" { query["view"] = json!("by_workspace"); }
                let fields: Vec<_> = query.as_object().unwrap().keys().map(|key| (key.as_str(), key.as_str())).collect();
                let data = self.get(&app_query_path("/sessions", &query, &fields))?;
                let mut result = mapped_fields(&data, &[("has_more", "hasMore"), ("total", "total"), ("unavailable_hosts", "unavailableHosts")]);
                result["nextPageToken"] = data.get("next_page_token").cloned().unwrap_or(Value::Null);
                if method == "listSessionGroups" {
                    let mut groups = Vec::new();
                    for group in data.get("groups").and_then(Value::as_array).into_iter().flatten() {
                        let mut mapped = mapped_fields(group, &[("workspace_id", "workspaceId"), ("total", "total"), ("host_id", "hostId")]);
                        let mut sessions = Vec::new();
                        for session in group.get("sessions").and_then(Value::as_array).into_iter().flatten() { sessions.push(self.session_value(session)?); }
                        mapped["sessions"] = json!(sessions);
                        groups.push(mapped);
                    }
                    result["groups"] = json!(groups);
                } else if method == "listSessionIds" { result["items"] = data.get("items").cloned().unwrap_or(json!([])); }
                else {
                    let mut sessions = Vec::new();
                    for session in data.get("items").and_then(Value::as_array).into_iter().flatten() { sessions.push(self.session_value(session)?); }
                    if data.get("total").is_none() { result["total"] = json!(sessions.len()); }
                    result["items"] = json!(sessions);
                }
                Ok(result)
            }
            "updateSession" => {
                let input = arg(1);
                let mut body = mapped_fields(&input, &[("title", "title")]);
                if let Some(cwd) = input.get("cwd") { body["metadata"] = json!({ "cwd": cwd }); }
                let config = mapped_fields(&input, &[("model", "model"), ("permissionMode", "permission_mode"), ("planMode", "plan_mode"),
                    ("specMode", "spec_mode"), ("swarmMode", "swarm_mode"), ("helloWorldMode", "hello_world_mode"), ("towerMode", "tower_mode"),
                    ("towerBase", "tower_base"), ("goalObjective", "goal_objective"), ("goalCompletionCriterion", "goal_completion_criterion"),
                    ("goalControl", "goal_control"), ("thinking", "thinking")]);
                if config.as_object().is_some_and(|config| !config.is_empty()) { body["agent_config"] = config; }
                let data = self.post(&format!("/sessions/{}/profile", url_escape_segment(string(0)?)), body)?;
                let mut result = json!({ "session": self.session_value(data.get("session").unwrap_or(&data))? });
                if let Some(agent) = data.get("agent") { result["agent"] = app_agent_state_value(agent); }
                Ok(result)
            }
            "archiveSession" | "takeoverSessionLock" | "deleteSession" => {
                let action = match method { "archiveSession" => "archive", "deleteSession" => "delete", _ => "takeover" };
                let body = mapped_fields(&arg(1), &[("removeWorktree", "remove_worktree"), ("deleteBranch", "delete_branch")]);
                let data = self.post(&format!("/sessions/{}:{action}", url_escape_segment(string(0)?)), body)?;
                if method == "deleteSession" {
                    let mut result = mapped_fields(&data, &[("deleted", "deleted")]);
                    if let Some(worktree) = data.get("worktree") { result["worktree"] = mapped_fields(worktree, &[("outcome", "outcome"), ("branch_deleted", "branchDeleted"), ("other_sessions", "otherSessions"), ("reason", "reason"), ("output", "output")]); }
                    Ok(result)
                } else { Ok(if method == "takeoverSessionLock" { Value::Null } else { data }) }
            }
            "archiveSessions" | "restoreSessions" => self.post(if method == "archiveSessions" { "/sessions:archive" } else { "/sessions:restore" }, json!({ "ids": arg(0) })),
            "sessionWorktreeAction" => {
                let action = match string(1)? { "retry" => "retry", "cancel" => "cancel", "useLocal" => "use_local", "recreate" => "recreate", _ => return Err("invalid session worktree action".into()) };
                let body = if action == "retry" { mapped_fields(&arg(2), &[("includeLocalChanges", "include_local_changes"), ("useRemote", "use_remote")]) } else { json!({}) };
                self.session_value(&self.post(&format!("/sessions/{}/worktree:{action}", url_escape_segment(string(0)?)), body)?)
            }
            "getSessionWarnings" => Ok(self.get(&format!("/sessions/{}/warnings", url_escape_segment(string(0)?)))?.get("warnings").cloned().unwrap_or(json!([]))),
            "getAgentTurns" => {
                let input = arg(2);
                let name = if input.get("debugContext").and_then(Value::as_bool) == Some(true) { "debug-turns" } else { "turns" };
                let path = app_query_path(&format!("/sessions/{}/agents/{}/{name}", url_escape_segment(string(0)?), url_escape_segment(string(1)?)), &input, &[("beforeOrdinal", "before_ordinal"), ("pageSize", "page_size")]);
                self.request("GET", &path, None, 120).map(|data| mapped_fields(&data, &[("turns", "turns"), ("has_more", "has_more")]))
            }
            "getSessionContextSummary" => self.get(&app_query_path(&format!("/sessions/{}/context/summary", url_escape_segment(string(0)?)), &json!({ "agentId": arg(1) }), &[("agentId", "agent_id")])),
            "getSessionContextItems" => {
                let mut input = arg(1);
                if input.is_null() { input = json!({}); }
                if input.get("roles").and_then(Value::as_array).is_some_and(|roles| !roles.is_empty()) { input["role"] = input["roles"].clone(); }
                self.get(&app_query_path(&format!("/sessions/{}/context/items", url_escape_segment(string(0)?)), &input, &[("agentId", "agent_id"), ("role", "role"), ("offset", "offset"), ("limit", "limit")]))
            }
            "getSessionContextItem" => self.get(&app_query_path(&format!("/sessions/{}/context/items/{}", url_escape_segment(string(0)?), url_escape_segment(string(1)?)), &json!({ "agentId": arg(2) }), &[("agentId", "agent_id")])),
            "getTurnFileChanges" => {
                let data = self.get(&app_query_path(&format!("/sessions/{}/file-history/changes", url_escape_segment(string(0)?)), &json!({ "turnNumber": arg(1) }), &[("turnNumber", "turn_number")]))?;
                Ok(if data.get("recorded").and_then(Value::as_bool) == Some(false) { json!("unrecorded") } else { data.get("changes").cloned().unwrap_or(json!([])) })
            }
            "getTurnFileContent" => Ok(self.get(&app_query_path(&format!("/sessions/{}/file-history/content", url_escape_segment(string(0)?)), &json!({ "turnNumber": arg(1), "path": arg(2), "phase": arg(3) }), &[("turnNumber", "turn_number"), ("path", "path"), ("phase", "phase")]))?.get("content").cloned().unwrap_or(Value::Null)),
            "submitPrompt" | "steerPrompt" => {
                let mut input = arg(1);
                if method == "steerPrompt" && input.get("promptId").is_some() { input["delivery"] = json!("steer"); }
                let body = crate::packages::app_core::src::api::daemon::mappers::to_wire_prompt_submission_value(&input)?;
                let session = url_escape_segment(string(0)?);
                let data = if let Some(id) = input.get("promptId").and_then(Value::as_str) {
                    self.request("PUT", &format!("/sessions/{session}/prompts/{}", url_escape_segment(id)), Some(body), 40)?
                } else {
                    self.post(&format!("/sessions/{session}/{}", if method == "steerPrompt" { "steer" } else { "prompts" }), body)?
                };
                Ok(mapped_fields(&data, &[("prompt_id", "promptId"), ("user_message_id", "userMessageId"), ("origin", "origin"), ("status", "status"),
                    ("accepted_as", "acceptedAs"), ("submitted", "submitted"), ("aborted", "aborted")]))
            }
            "listQueuedPrompts" => self.get(&format!("/sessions/{}/prompts", url_escape_segment(string(0)?))),
            "steerPrompts" => Ok(mapped_fields(&self.post(&format!("/sessions/{}/prompts:steer", url_escape_segment(string(0)?)), json!({ "prompt_ids": arg(1) }))?, &[("steered", "steered"), ("prompt_ids", "promptIds")])),
            "abortPrompt" => self.request_allowed("POST", &format!("/sessions/{}/prompts/{}:abort", url_escape_segment(string(0)?), url_escape_segment(string(1)?)), None, &[40903]).map(|data| mapped_fields(&data, &[("aborted", "aborted")])),
            "abortQueuedPrompt" | "moveQueuedPrompt" => {
                let action = if method == "abortQueuedPrompt" { "abort" } else { "move" };
                let mut body = json!({});
                if method == "moveQueuedPrompt" { if let Some(id) = args.get(3) { body["before_prompt_id"] = id.clone(); } }
                let data = self.post(&format!("/sessions/{}/agents/{}/queue/{}:{action}", url_escape_segment(string(0)?), url_escape_segment(string(1)?), url_escape_segment(string(2)?)), body)?;
                Ok(if method == "moveQueuedPrompt" { Value::Null } else { mapped_fields(&data, &[("aborted", "aborted")]) })
            }
            "cancelSession" => self.post(&format!("/sessions/{}:cancel", url_escape_segment(string(0)?)), mapped_fields(&arg(1), &[("agentId", "agent_id"), ("includeBackground", "include_background")])),
            "continueSession" => self.post(&format!("/sessions/{}:continue", url_escape_segment(string(0)?)), json!({})),
            "compactSession" => {
                let mut body = json!({});
                if let Some(instruction) = args.get(1).and_then(Value::as_str).filter(|value| !value.is_empty()) { body["instruction"] = json!(instruction); }
                Ok(mapped_fields(&self.post(&format!("/sessions/{}:compact", url_escape_segment(string(0)?)), body)?, &[("accepted_as", "acceptedAs"), ("prompt_id", "promptId")]))
            }
            "undoSession" => Ok(self.post(&format!("/sessions/{}:undo", url_escape_segment(string(0)?)), mapped_fields(&json!({ "turnId": arg(1), "agentId": arg(2) }), &[("turnId", "turn_id"), ("agentId", "agent_id")]))?.get("removed_turn_ids").cloned().unwrap_or(json!([]))),
            "forkSession" => self.session_value(&self.request("POST", &format!("/sessions/{}:fork", url_escape_segment(string(0)?)), Some(mapped_fields(&arg(1), &[("title", "title"), ("turnIndex", "turn_index")])), 300)?),
            "generateSessionTitle" => {
                let mut body = mapped_fields(&arg(1), &[("source", "source")]);
                if arg(1).get("force").and_then(Value::as_bool) == Some(true) { body["force"] = json!(true); }
                Ok(self.post(&format!("/sessions/{}/title/generate", url_escape_segment(string(0)?)), body).ok().and_then(|data| data.get("title").cloned()).filter(|title| title.as_str().is_some_and(|title| !title.is_empty())).unwrap_or(Value::Null))
            }
            "startBtw" => Ok(mapped_fields(&self.post(&format!("/sessions/{}:btw", url_escape_segment(string(0)?)), json!({}))?, &[("agent_id", "agentId")])),
            "closeAgent" => { self.request_allowed("POST", &format!("/sessions/{}/agents/{}:close", url_escape_segment(string(0)?), url_escape_segment(string(1)?)), Some(json!({})), &[40401])?; Ok(json!({ "closed": true })) }
            "predictNextPrompt" => Ok(self.post(&format!("/sessions/{}:predict-prompt", url_escape_segment(string(0)?)), mapped_fields(&arg(1), &[("predictionId", "prediction_id"), ("expectedTurnId", "expected_turn_id")]))?.get("prediction").cloned().unwrap_or(Value::Null)),
            "cancelPromptPrediction" => {
                let mut body = json!({ "prediction_id": string(1)? });
                if let Some(reason) = args.get(2) { body["reason"] = reason.clone(); }
                Ok(self.post(&format!("/sessions/{}:cancel-prompt-prediction", url_escape_segment(string(0)?)), body)?.get("cancelled").cloned().unwrap_or(json!(false)))
            }
            "listImportableSessions" => {
                let data = self.get(&app_query_path("/sessions:importable", &arg(0), &[("target", "target"), ("clientKinds", "client_kinds"), ("q", "q"), ("sessionId", "session_id"), ("limit", "limit"), ("cursor", "cursor")]))?;
                let mut result = mapped_fields(&data, &[("total", "total"), ("next_cursor", "nextCursor")]);
                result["groups"] = list(&data, "groups", |group| {
                    let mut group_value = mapped_fields(group, &[("key", "key"), ("cwd", "cwd"), ("workspace_id", "workspaceId"), ("total", "total")]);
                    group_value["items"] = Value::Array(group.get("items").and_then(Value::as_array).into_iter().flatten().map(|item| mapped_fields(item,
                        &[("id", "id"), ("title", "title"), ("client_kind", "clientKind"), ("workspace_id", "workspaceId"), ("cwd", "cwd"), ("updated_at", "updatedAt"), ("archived", "archived")])).collect()); group_value
                });
                Ok(result)
            }
            "getSessionImportHint" => Ok(mapped_fields(&self.get(&app_query_path("/sessions:import-hint", &json!({ "target": arg(0) }), &[("target", "target")]))?, &[("client_kinds", "clientKinds")])),
            "importSessions" => self.post("/sessions:import", json!({ "ids": arg(0), "target": arg(1) })),
            "listManagedWorkspaces" => {
                let data = self.get("/oauth/workspaces")?;
                Ok(if data.get("kind").and_then(Value::as_str) == Some("error") { from_wire_managed_error(&data) }
                    else { json!({ "kind": "ok", "workspaces": list(&data, "workspaces", from_wire_managed_workspace) }) })
            }
            "switchManagedWorkspace" => {
                let target = to_wire_managed_target(&arg(0))?;
                let data = self.post("/oauth/workspaces/switch", json!({ "target": target }))?;
                if data.get("kind").and_then(Value::as_str) == Some("error") { return Ok(from_wire_managed_error(&data)); }
                let mut result = mapped_fields(&data, &[("kind", "kind"), ("provider", "provider"), ("warning", "warning")]);
                result["target"] = mapped_fields(&data["target"], &[("kind", "kind"), ("business_id", "businessId")]);
                Ok(result)
            }
            "listQuotaResetCards" => {
                let data = self.get(&app_query_path("/oauth/quota-reset-cards", &arg(0), &[("pageSize", "page_size"), ("pageToken", "page_token"), ("language", "language")]))?;
                Ok(if data.get("kind").and_then(Value::as_str) == Some("error") { from_wire_managed_error(&data) } else {
                    let mut result = mapped_fields(&data, &[("kind", "kind"), ("next_page_token", "nextPageToken")]);
                    result["availableCards"] = list(&data, "available_cards", from_wire_quota_reset_card);
                    result["historyCards"] = list(&data, "history_cards", from_wire_quota_reset_card); result
                })
            }
            "getQuotaResetCardEligibility" | "useQuotaResetCard" => {
                let path = format!("/oauth/quota-reset-cards/{}/{}", url_escape_segment(string(0)?), if method == "useQuotaResetCard" { "use" } else { "eligibility" });
                let data = if method == "useQuotaResetCard" { self.post(&path, mapped_fields(&arg(1), &[("language", "language")]))? }
                    else { self.get(&app_query_path(&path, &arg(1), &[("language", "language")]))? };
                if data.get("kind").and_then(Value::as_str) == Some("error") { return Ok(from_wire_managed_error(&data)); }
                let mut result = mapped_fields(&data, &[("kind", "kind"), ("usable", "usable"), ("reason", "reason"), ("is_legacy_plan", "isLegacyPlan"),
                    ("reset_code_5h", "resetCode5h"), ("reset_code_7d", "resetCode7d"), ("quota_refreshed", "quotaRefreshed")]);
                if let Some(card) = data.get("card") { result["card"] = from_wire_quota_reset_card(card); }
                Ok(result)
            }
            "getHealth" => {
                let data = self.get("/healthz")?;
                Ok(json!({ "status": "ok", "uptimeSec": data.get("uptime_sec").cloned().unwrap_or(json!(0)) }))
            }
            "getMeta" => {
                let data = self.get("/meta")?;
                let mut meta = mapped_fields(&data, &[("kimi_agent_protocol_version", "protocolVersion"),
                    ("server_version", "serverVersion"), ("server_id", "serverId"), ("started_at", "startedAt"),
                    ("home_dir", "homeDir"), ("capabilities", "capabilities"), ("open_in_apps", "openInApps"),
                    ("dangerous_bypass_auth", "dangerousBypassAuth"), ("experimental_flags", "experimentalFlags"),
                    ("web_title", "webTitle")]);
                if let Some(beta) = data.get("experimental_beta") {
                    meta["experimentalBeta"] = mapped_fields(beta, &[("profile", "profile"), ("enabled", "enabled"),
                        ("source", "source"), ("env", "env"), ("config_value", "configValue")]);
                }
                if let Some(features) = data.get("experimental_features").and_then(Value::as_array) {
                    meta["experimentalFeatures"] = Value::Array(features.iter().map(|feature| mapped_fields(feature,
                        &[("id", "id"), ("title", "title"), ("description", "description"), ("stage", "stage"),
                        ("effect_timing", "effectTiming"), ("env", "env"), ("enabled", "enabled"),
                        ("active", "active"), ("source", "source"), ("config_value", "configValue")])).collect());
                }
                meta["protocolVersion"] = data.get("kimi_agent_protocol_version").cloned().unwrap_or(json!(""));
                meta["homeDir"] = data.get("home_dir").cloned().unwrap_or(json!(""));
                meta["webTitle"] = data.get("web_title").cloned().unwrap_or(json!(""));
                meta["openInApps"] = data.get("open_in_apps").filter(|value| value.is_array()).cloned().unwrap_or(json!([]));
                meta["dangerousBypassAuth"] = json!(data.get("dangerous_bypass_auth").and_then(Value::as_bool) == Some(true));
                meta["experimentalFlags"] = data.get("experimental_flags").cloned().unwrap_or(json!({}));
                if meta.get("experimentalBeta").is_some() && meta["experimentalBeta"].get("profile").is_none() { meta["experimentalBeta"]["profile"] = json!("cli"); }
                meta["backend"] = json!("v2");
                Ok(meta)
            }
            "listHosts" => {
                let data = self.get("/hosts")?;
                let hosts = data.get("hosts").and_then(Value::as_array).ok_or("hosts response is missing hosts")?;
                let records = hosts.iter().filter_map(|host| Some((host.get("id")?.as_str()?.to_string(),
                    host.get("status")?.as_str()?.to_string()))).collect::<Vec<_>>();
                self.http.apply_ws_hosts(&records);
                Ok(Value::Array(hosts.iter().map(to_app_host_value).collect()))
            }
            "putHost" => self.request("PUT", &format!("/hosts/{}", url_escape_segment(string(0)?)),
                Some(to_wire_host_definition(&arg(1))), 40).map(|_| Value::Null),
            "deleteHost" => self.request("DELETE", &format!("/hosts/{}", url_escape_segment(string(0)?)), None, 40).map(|_| Value::Null),
            "connectHost" => Ok(to_app_host_value(&self.request("POST", "/hosts:connect", Some(json!({ "id": string(0)? })), 120)?)),
            "testHost" => Ok(mapped_fields(&self.request("POST", "/hosts:test", Some(to_wire_host_definition(&arg(0))), 60)?,
                &[("connected", "connected"), ("remote_version", "remoteVersion"), ("connect_error", "connectError"),
                    ("connect_failure", "connectFailure")])),
            "listHostSshConfig" => {
                let data = self.get("/hosts:ssh-hosts")?;
                Ok(json!({ "configPath": data.get("config_path"), "exists": data.get("exists"),
                    "hosts": list(&data, "hosts", |host| mapped_fields(host, &[("alias", "alias"),
                        ("host_name", "hostName"), ("user", "user"), ("port", "port")])) }))
            }
            "copyProvidersToHost" => self.request("POST", "/hosts:copy-providers", Some(json!({ "id": string(0)? })), 180),
            "listModels" => Ok(list(&self.get("/models")?, "items", to_app_model_value)),
            "listProviders" => Ok(list(&self.get("/providers")?, "items", to_app_provider_value)),
            "listCatalogProviders" => Ok(list(&self.get("/catalog/providers")?, "items", to_app_catalog_provider_value)),
            "getCatalogProvider" => Ok(to_app_catalog_provider_value(&self.get(&format!("/catalog/providers/{}", url_escape_segment(string(0)?)))?)),
            "getProvider" => {
                let data = self.get(&format!("/providers/{}", url_escape_segment(string(0)?)))?;
                let mut provider = to_app_provider_value(&data);
                if let Some(key) = data.get("api_key") { provider["apiKey"] = key.clone(); }
                Ok(provider)
            }
            "addProvider" | "updateProvider" => {
                let input = arg(usize::from(method == "updateProvider"));
                let mut body = to_wire_provider_fields(&input);
                body["type"] = input.get("type").cloned().ok_or("provider type is required")?;
                body["models"] = Value::Array(input.get("models").and_then(Value::as_array).into_iter().flatten().map(to_wire_provider_model).collect());
                if method == "addProvider" {
                    body["id"] = input.get("id").cloned().unwrap_or(json!(""));
                    if body.get("default_model").is_some_and(|model| !model.is_string()) { body.as_object_mut().unwrap().remove("default_model"); }
                    Ok(to_app_provider_value(&self.post("/providers", body)?))
                } else {
                    let data = self.request("PUT", &format!("/providers/{}", url_escape_segment(string(0)?)), Some(body), 40)?;
                    Ok(json!({ "provider": to_app_provider_value(&data["provider"]) }))
                }
            }
            "deleteProvider" | "deleteProviderRegistry" => {
                let id = string(0)?;
                let collection = if method == "deleteProvider" { "providers" } else { "provider_registries" };
                self.request("DELETE", &format!("/{collection}/{}", url_escape_segment(id)), None, 40)?;
                Ok(if method == "deleteProvider" { json!({ "deleted": id }) } else { Value::Null })
            }
            "refreshProvider" | "refreshAllProviders" | "refreshOAuthProviderModels" => {
                let path = match method {
                    "refreshProvider" => format!("/providers/{}:refresh", url_escape_segment(string(0)?)),
                    "refreshAllProviders" => "/providers:refresh".into(), _ => "/providers:refresh_oauth".into(),
                };
                Ok(to_provider_refresh_result(&self.request("POST", &path, None, 40)?))
            }
            "fetchProviderModels" => {
                let input = arg(0);
                let mut body = mapped_fields(&input, &[("type", "type"), ("baseUrl", "base_url"),
                    ("providerId", "provider_id"), ("headers", "headers"), ("timeoutMs", "timeout_ms")]);
                if let Some(key) = input.get("apiKey").and_then(Value::as_str).filter(|key| !key.trim().is_empty()) { body["api_key"] = json!(key); }
                let timeout = input.get("timeoutMs").and_then(Value::as_u64).unwrap_or(15_000).min(30_000).saturating_add(5_000).div_ceil(1_000);
                Ok(to_fetch_provider_models_result(&self.request("POST", "/providers:fetch_models", Some(body), timeout)?))
            }
            "importCatalogProvider" | "importCustomRegistry" => {
                let input = arg(0);
                let body = mapped_fields(&input, &[("catalogId", "catalog_id"), ("url", "url"),
                    ("apiKey", "api_key"), ("baseUrl", "base_url"), ("id", "id"), ("displayName", "display_name")]);
                let path = if method == "importCatalogProvider" { "/providers:import_catalog" } else { "/providers:import_registry" };
                let data = self.post(path, body)?;
                let mut result = mapped_fields(&data, &[("models_imported", "modelsImported")]);
                if method == "importCatalogProvider" { result["provider"] = to_app_provider_value(&data["provider"]); }
                else { result["providers"] = list(&data, "providers", to_app_provider_value); }
                Ok(result)
            }
            "getConfig" => to_app_config_value(&self.get("/config")?),
            "setConfig" => to_app_config_value(&self.post("/config", to_wire_config_patch(&arg(0)))?),
            "getClientConfig" => Ok(self.get(&format!("/client-configs/{}", url_escape_segment(string(0)?)))?.get("config").cloned().unwrap_or(Value::Null)),
            "getResourceConfigItem" => Ok(self.get(&format!("/resource-configs/{}?client_version={}",
                url_escape_segment(string(0)?), url_escape_segment(string(1)?)))?.get("item").cloned().unwrap_or(Value::Null)),
            "markResourceConfigItemShown" => self.post(&format!("/resource-configs/{}/shown", url_escape_segment(string(0)?)), json!({ "id": string(1)? })).map(|_| Value::Null),
            "getUiPreferences" => self.get("/ui-preferences"),
            "patchUiPreferences" => self.request("PATCH", "/ui-preferences", Some(json!({ "ops": arg(0), "client_id": string(1)? })), 40),
            "importUiPreferences" => self.post("/ui-preferences:import", json!({ "values": arg(0), "client_id": string(1)? })),
            "getAuth" => Ok(mapped_fields(&self.get("/auth")?, &[("models_ready", "modelsReady"),
                ("providers_count", "providersCount"), ("managed_provider", "managedProvider")])),
            "startOAuthLogin" => {
                let body = if args.first().is_some_and(Value::is_string) { json!({ "region": string(0)? }) } else { json!({}) };
                let data = match self.post("/oauth/login", body.clone()) {
                    Err(error) if body.get("region").is_some() && error.starts_with("api code 40001:") => self.post("/oauth/login", json!({}))?,
                    result => result?,
                };
                Ok(mapped_fields(&data, &[("flow_id", "flowId"), ("provider", "provider"), ("status", "status"),
                    ("verification_uri", "verificationUri"), ("verification_uri_complete", "verificationUriComplete"),
                    ("user_code", "userCode"), ("expires_in", "expiresIn"), ("interval", "interval"), ("expires_at", "expiresAt")]))
            }
            "pollOAuthLogin" => {
                let data = self.get("/oauth/login")?;
                Ok(if data.is_null() { Value::Null } else { mapped_fields(&data, &[("flow_id", "flowId"),
                    ("status", "status"), ("resolved_at", "resolvedAt"), ("error_message", "errorMessage")]) })
            }
            "cancelOAuthLogin" => self.request("DELETE", "/oauth/login", None, 40),
            "logout" => Ok(mapped_fields(&self.post("/oauth/logout", mapped_fields(&arg(0), &[("reason", "reason")]))?, &[("logged_out", "loggedOut")])),
            "getOAuthRegion" => Ok(self.request("GET", "/oauth/region", None, 5).ok().and_then(|data| data.get("region").cloned())
                .filter(|region| matches!(region.as_str(), Some("mainland-cn" | "global"))).unwrap_or(Value::Null)),
            "getUsage" => self.get("/oauth/usage"),
            "getUserInfo" => self.get("/oauth/userinfo"),
            "listOpenPlatformModels" => Ok(list(&self.post("/oauth/open-platform/models", json!({ "platform_id": string(0)?, "api_key": string(1)? }))?, "models", to_app_open_platform_model)),
            "applyOpenPlatformLogin" => Ok(mapped_fields(&self.request("POST", "/oauth/open-platform/apply", Some(mapped_fields(&arg(0),
                &[("platformId", "platform_id"), ("apiKey", "api_key"), ("modelId", "model_id"), ("thinking", "thinking"), ("effort", "effort")])), 60)?,
                &[("default_model", "defaultModel"), ("default_thinking", "defaultThinking")])),
            "startGoogleAIPlanLogin" => Ok(to_app_google_ai_plan_login_state(&self.post("/oauth/google-ai-plan/login", json!({}))?)),
            "pollGoogleAIPlanLogin" => Ok(to_app_google_ai_plan_login_state(&self.get("/oauth/google-ai-plan/login")?)),
            "cancelGoogleAIPlanLogin" => self.request("DELETE", "/oauth/google-ai-plan/login", None, 40).map(|_| Value::Null),
            "listSkills" | "listSkillsForWorkspace" => {
                let kind = if method == "listSkills" { "sessions" } else { "workspaces" };
                let data = self.get(&format!("/{kind}/{}/skills", url_escape_segment(string(0)?)))?;
                Ok(Value::Array(data.get("skills").and_then(Value::as_array).into_iter().flatten()
                    .filter(|skill| skill.get("scopes").is_none_or(|scopes| scopes.as_array().is_some_and(|scopes| scopes.iter().any(|scope| scope.as_str() == Some(self.ui_mode.as_str())))))
                    .map(|skill| mapped_fields(skill, &[("name", "name"), ("description", "description"), ("path", "path"),
                        ("source", "source"), ("workspace_dir", "workspaceDir")])).collect()))
            }
            "createFeedback" => self.post("/feedback", arg(0)),
            "updateFeedback" => self.request("PATCH", &format!("/feedback/{}", arg(0).as_u64().ok_or("updateFeedback: feedbackId must be a nonnegative integer")?), Some(arg(1)), 40),
            "uploadFeedbackSession" => {
                let mut body = json!({ "session_id": string(1)? });
                if let Some(host) = arg(3).get("hostId") { body["host_id"] = host.clone(); }
                self.request("POST", &format!("/feedback/{}/attachments/session", arg(0).as_u64().ok_or("uploadFeedbackSession: feedbackId must be a nonnegative integer")?), Some(body), 300)
            }
            "evaluateSessionRating" => {
                let data = self.post(&format!("/sessions/{}/rating", url_escape_segment(string(0)?)), json!({ "op": "evaluate", "turn_id": string(1)? }))?;
                Ok(match data.get("appearance").filter(|appearance| !appearance.is_null()) { Some(appearance) => mapped_fields(appearance, &[("id", "appearanceId"), ("survey", "survey")]), None => Value::Null })
            }
            "reportSessionRating" => {
                let input = arg(1);
                let mut body = mapped_fields(&input, &[("op", "op"), ("appearanceId", "appearance_id")]);
                if input.get("op").and_then(Value::as_str) == Some("respond") { body["response"] = input.get("response").cloned().unwrap_or(Value::Null); }
                self.post(&format!("/sessions/{}/rating", url_escape_segment(string(0)?)), body).map(|_| Value::Null)
            }
            "respondApproval" | "respondQuestion" | "dismissQuestion" => {
                let response = arg(2);
                let mut body = match method {
                    "respondApproval" => {
                        let mut body = mapped_fields(&response, &[("decision", "decision"), ("scope", "scope"), ("feedback", "feedback"), ("selectedLabel", "selected_label")]);
                        body["kind"] = json!("approval"); body
                    }
                    "respondQuestion" => {
                        let mut body = mapped_fields(&response, &[("method", "method"), ("note", "note")]);
                        body["kind"] = json!("question");
                        let mut answers = serde_json::Map::new();
                        for (id, answer) in response.get("answers").and_then(Value::as_object).into_iter().flatten() {
                            let kind = answer.get("kind").and_then(Value::as_str).ok_or("question answer requires kind")?;
                            let mut output = match kind {
                                "single" => mapped_fields(answer, &[("optionId", "option_id")]),
                                "multi" => mapped_fields(answer, &[("optionIds", "option_ids")]),
                                "other" => mapped_fields(answer, &[("text", "text")]),
                                "multiWithOther" => mapped_fields(answer, &[("optionIds", "option_ids"), ("otherText", "other_text")]),
                                "skipped" => json!({}),
                                _ => return Err(format!("invalid question answer kind: {kind}")),
                            };
                            output["kind"] = json!(if kind == "multiWithOther" { "multi_with_other" } else { kind });
                            answers.insert(id.clone(), output);
                        }
                        body["answers"] = Value::Object(answers); body
                    }
                    _ => json!({ "kind": "question", "dismissed": true }),
                };
                let data = self.post(&format!("/sessions/{}/interactions/{}", url_escape_segment(string(0)?), url_escape_segment(string(1)?)), body)?;
                Ok(mapped_fields(&data, &[("outcome", "outcome"), ("ended_at", "endedAt")]))
            }
            "getWorkspaceProjectConfigDirs" => Ok(self.get(&app_query_path("/workspaces/project-config-dirs", &json!({ "root": string(0)? }), &[("root", "root")]))?.get("additional_dirs").cloned().unwrap_or(json!([]))),
            "getEdgeStatus" => {
                let data = self.get("/edge/status")?;
                let mut result = mapped_fields(&data, &[("active", "active"), ("gpu_loaded", "gpuLoaded"), ("quant", "quant"), ("backend", "backend"),
                    ("guard_mode", "guardMode"), ("model_path", "modelPath"), ("lora_path", "loraPath")]);
                result["wireMatrix"] = list(&data, "wire_matrix", |entry| mapped_fields(entry, &[("label", "label"), ("provider_family", "providerFamily"),
                    ("allow_prefill_thinking", "allowPrefillThinking"), ("supports_thinking_shaping", "supportsThinkingShaping"), ("refiner_injection_channel", "refinerInjectionChannel"),
                    ("thinking_fold_strategy", "thinkingFoldStrategy"), ("cache_read_multiplier", "cacheReadMultiplier"), ("cache_write_multiplier", "cacheWriteMultiplier")]));
                Ok(result)
            }
            "listToolCatalog" => Ok(self.get("/tools/catalog")?.get("tools").cloned().unwrap_or(json!([]))),
            "activateSkill" => {
                let mut body = mapped_fields(&arg(4), &[("skillPath", "path"), ("metadata", "metadata"), ("promptId", "prompt_id")]);
                if let Some(text) = args.get(2).and_then(Value::as_str).filter(|text| !text.is_empty()) { body["args"] = json!(text); }
                if let Some(attachments) = args.get(3).and_then(Value::as_array).filter(|attachments| !attachments.is_empty()) {
                    body["attachments"] = Value::Array(attachments.iter().map(crate::packages::app_core::src::api::daemon::mappers::to_wire_message_content_value).collect());
                }
                let data = self.post(&format!("/sessions/{}/skills/{}:activate", url_escape_segment(string(0)?), url_escape_segment(string(1)?)), body)?;
                Ok(mapped_fields(&data, &[("activated", "activated"), ("skill_name", "skillName")]))
            }
            "listCapabilities" => Ok(list(&self.get("/capabilities")?, "capabilities", crate::packages::app_core::src::api::daemon::mappers::to_app_capability_status_value)),
            "getCapability" | "installCapability" | "requestCapabilityPermissions" => {
                let id = url_escape_segment(string(0)?);
                let data = match method {
                    "installCapability" => self.post(&format!("/capabilities/{id}:install"), mapped_fields(&arg(1), &[("stopRunningProcesses", "stopRunningProcesses")]))?,
                    "requestCapabilityPermissions" => self.request("POST", &format!("/capabilities/{id}:request-permissions"), Some(json!({})), 250)?,
                    _ => self.get(&format!("/capabilities/{id}"))?,
                };
                Ok(crate::packages::app_core::src::api::daemon::mappers::to_app_capability_status_value(&data))
            }
            "listPlugins" => Ok(list(&self.get("/plugins")?, "plugins", crate::packages::app_core::src::api::daemon::mappers::to_app_plugin_summary_value)),
            "getPluginInfo" => Ok(crate::packages::app_core::src::api::daemon::mappers::to_app_plugin_info_value(&self.get(&app_query_path(
                &format!("/plugins/{}", url_escape_segment(string(0)?)), &json!({ "locale": arg(1) }), &[("locale", "locale")]))?)),
            "previewPlugin" | "installPlugin" => {
                let input = arg(0);
                let mut body = if method == "installPlugin" && input.is_string() { json!({ "source": input }) }
                    else { mapped_fields(&input, &[("marketplaceId", "marketplaceId"), ("expectedVersion", "expectedVersion"),
                        ("expectedSha256", "expectedSha256"), ("marketplaceSource", "marketplaceSource")]) };
                if method == "previewPlugin" { if let Some(locale) = input.get("locale") { body["locale"] = locale.clone(); } }
                let data = self.request("POST", if method == "previewPlugin" { "/plugins/preview" } else { "/plugins" }, Some(body), 180)?;
                Ok(if method == "previewPlugin" { crate::packages::app_core::src::api::daemon::mappers::to_app_plugin_capabilities_value(&data) }
                    else { crate::packages::app_core::src::api::daemon::mappers::to_app_plugin_summary_value(&data) })
            }
            "listPluginMarketplace" => Ok(list(&self.get(&app_query_path("/plugins/marketplace", &json!({ "source": arg(0) }), &[("source", "source")]))?,
                "entries", crate::packages::app_core::src::api::daemon::mappers::to_app_plugin_marketplace_entry_value)),
            "setPluginEnabled" => self.post(&format!("/plugins/{}:{}", url_escape_segment(string(0)?), if arg(1).as_bool() == Some(true) { "enable" } else { "disable" }), json!({})),
            "setPluginMcpServerEnabled" => self.post(&format!("/plugins/{}/mcp-servers/{}:{}", url_escape_segment(string(0)?), url_escape_segment(string(1)?),
                if arg(2).as_bool() == Some(true) { "enable" } else { "disable" }), json!({})),
            "removePlugin" => self.post(&format!("/plugins/{}:remove", url_escape_segment(string(0)?)), json!({})),
            "reloadPlugins" => self.post("/plugins:reload", json!({})),
            "checkPluginUpdates" => Ok(self.get("/plugins/updates")?.get("updates").cloned().unwrap_or(json!([]))),
            "listPluginCommands" => Ok(self.get("/plugins/commands")?.get("commands").cloned().unwrap_or(json!([]))),
            "activatePluginCommand" => self.post(&format!("/sessions/{}/plugin-commands:activate", url_escape_segment(string(0)?)),
                mapped_fields(&arg(1), &[("pluginId", "plugin_id"), ("commandName", "command_name"), ("args", "args")])),
            "getMcpAuthStatuses" => {
                let data = self.get(&app_query_path("/mcp/auth-statuses", &json!({ "verify": "false", "cwd": arg(0).get("cwd") }), &[("verify", "verify"), ("cwd", "cwd")]))?;
                Ok(Value::Array(data.as_array().into_iter().flatten().map(|status| mapped_fields(status, &[("name", "name"), ("authStatus", "authStatus")])).collect()))
            }
            "inspectMcpAuthStatuses" => {
                let mut input = json!({ "targets": arg(0) });
                if let Some(cwd) = arg(1).get("cwd") { input["cwd"] = cwd.clone(); }
                let data = self.post("/mcp/servers:inspect", input)?;
                Ok(Value::Array(data.as_array().into_iter().flatten().map(|item| mapped_fields(item, &[("runtimeName", "name"), ("authStatus", "authStatus")])).collect()))
            }
            "beginMcpAuth" | "resetMcpAuth" => {
                let path = app_query_path(if method == "beginMcpAuth" { "/mcp/auth:begin" } else { "/mcp/auth:reset" }, &arg(1), &[("cwd", "cwd")]);
                let data = self.post(&path, crate::packages::app_core::src::api::daemon::mappers::to_wire_mcp_server_locator_value(&arg(0))?)?;
                Ok(if method == "resetMcpAuth" { Value::Null } else if data.get("status").and_then(Value::as_str) == Some("already-authorized") {
                    json!({ "status": "already-authorized" })
                } else { let mut result = mapped_fields(&data, &[("flowId", "flowId"), ("authorizationUrl", "authorizationUrl")]); result["status"] = json!("authorization-required"); result })
            }
            "completeMcpAuth" => self.request("POST", "/mcp/auth:complete", Some(mapped_fields(&arg(0), &[("flowId", "flowId"), ("timeoutMs", "timeoutMs")])),
                arg(0).get("timeoutMs").and_then(Value::as_u64).map(|ms| ms.div_ceil(1000)).unwrap_or(40)).map(|_| Value::Null),
            "cancelMcpAuth" => self.post("/mcp/auth:cancel", json!({ "flowId": string(0)? })).map(|_| Value::Null),
            "listMcpServers" => self.get(&app_query_path("/mcp/servers", &json!({ "cwd": arg(0) }), &[("cwd", "cwd")])),
            "getMcpServer" | "removeMcpServer" => self.request(if method == "getMcpServer" { "GET" } else { "DELETE" },
                &app_query_path(&format!("/mcp/servers/{}", url_escape_segment(string(0)?)), &json!({ "cwd": arg(1) }), &[("cwd", "cwd")]), None, 40),
            "addMcpServer" => self.post(&app_query_path("/mcp/servers", &json!({ "cwd": arg(1) }), &[("cwd", "cwd")]), arg(0)),
            "updateMcpServer" => self.request("PUT", &app_query_path(&format!("/mcp/servers/{}", url_escape_segment(string(0)?)),
                &json!({ "cwd": arg(2) }), &[("cwd", "cwd")]), Some(arg(1)), 40),
            "testMcpServer" => self.post("/mcp/servers:test", arg(0)),
            "inspectMcpServers" => self.post("/mcp/servers:inspect", args.first().filter(|input| !input.is_null()).cloned().unwrap_or(json!({}))),
            "listWorkspaces" => {
                let data = self.get(if self.include_hosts { "/workspaces?hosts=include" } else { "/workspaces" })?;
                let mut workspaces = Vec::new();
                for item in data.get("items").and_then(Value::as_array).into_iter().flatten() {
                    let mut workspace = to_app_workspace_value(item)?;
                    self.tag_owner(&mut workspace);
                    workspaces.push(workspace);
                }
                Ok(Value::Array(workspaces))
            }
            "deleteWorkspace" => self.request("DELETE", &format!("/workspaces/{}", url_escape_segment(string(0)?)), None, 40).map(|_| Value::Null),
            "addWorkspace" | "updateWorkspace" | "setWorkspacePrimary" => {
                let input = arg(usize::from(method != "addWorkspace"));
                let body = if method == "setWorkspacePrimary" { json!({ "path": string(1)? }) }
                    else { mapped_fields(&input, &[("root", "root"), ("name", "name"), ("additionalDirs", "additional_dirs"), ("idempotencyKey", "idempotency_key")]) };
                let path = if method == "addWorkspace" { "/workspaces".to_string() }
                    else { format!("/workspaces/{}{}", url_escape_segment(string(0)?), if method == "setWorkspacePrimary" { "/primary" } else { "" }) };
                let mut result = to_app_workspace_value(&self.request(if method == "updateWorkspace" { "PATCH" } else { "POST" }, &path, Some(body), 40)?)?;
                self.tag_owner(&mut result);
                Ok(result)
            }
            "getWorkspaceTrust" => self.get(&format!("/workspaces/{}/trust", url_escape_segment(string(0)?))),
            "trustWorkspace" => self.post(&format!("/workspaces/{}/trust", url_escape_segment(string(0)?)), json!({})),
            "getWorkspaceGitBranches" => {
                let data = self.get(&format!("/workspaces/{}/git/branches", url_escape_segment(string(0)?)))?;
                let mut result = mapped_fields(&data, &[("is_repo", "isRepo"), ("head_branch", "headBranch"), ("dirty", "dirty"),
                    ("remotes", "remotes"), ("worktree_unavailable_reason", "worktreeUnavailableReason")]);
                result["branches"] = list(&data, "branches", |branch| mapped_fields(branch, &[("name", "name"),
                    ("committed_at", "committedAt"), ("remote_ref", "remoteRef"), ("remote", "remote"), ("remote_source", "remoteSource")]));
                Ok(result)
            }
            "listWorktrees" => {
                let refresh = arg(0).get("refreshSizes").and_then(Value::as_bool) == Some(true);
                let data = self.request("GET", if refresh { "/worktrees?refresh=sizes" } else { "/worktrees" }, None, if refresh { 120 } else { 40 })?;
                Ok(json!({ "items": list(&data, "items", |item| mapped_fields(item, &[("path", "path"), ("name", "name"),
                    ("repo_root", "repoRoot"), ("workspace_id", "workspaceId"), ("workspace_name", "workspaceName"),
                    ("branch", "branch"), ("origin", "origin"), ("size_bytes", "sizeBytes"), ("sessions", "sessions")])),
                    "totalSizeBytes": data.get("total_size_bytes") }))
            }
            "inspectWorktrees" => {
                let data = self.post("/worktrees:inspect", json!({ "paths": arg(0) }))?;
                Ok(json!({ "items": list(&data, "items", |item| mapped_fields(item, &[("path", "path"), ("branch", "branch"),
                    ("uncommitted_files", "uncommittedFiles"), ("unpushed_commits", "unpushedCommits"), ("sessions", "sessions")])),
                    "errors": data.get("errors").cloned().unwrap_or(json!({})) }))
            }
            "removeWorktree" => {
                let data = self.request("POST", "/worktrees:remove", Some(mapped_fields(&arg(0),
                    &[("path", "path"), ("deleteBranch", "delete_branch"), ("batchCount", "batch_count")])), 120)?;
                Ok(json!({ "removed": true, "branchDeleted": data.get("branch_deleted") }))
            }
            "listWorkspaceWorktrees" => {
                let data = self.get(&format!("/workspaces/{}/worktrees", url_escape_segment(string(0)?)))?;
                let mut result = mapped_fields(&data, &[("repo_root", "repoRoot"), ("current_checkout_root", "currentCheckoutRoot"),
                    ("bare", "bare"), ("repo_branch", "repoBranch"), ("repo_head", "repoHead"), ("worktrees", "worktrees")]);
                if result.get("worktrees").is_none() { result["worktrees"] = json!([]); }
                Ok(result)
            }
            "createWorktree" => {
                let data = self.post(&format!("/workspaces/{}/worktrees", url_escape_segment(string(0)?)), mapped_fields(&arg(1),
                    &[("name", "name"), ("base", "base"), ("branch", "branch")]))?;
                Ok(mapped_fields(&data, &[("worktree", "worktree"), ("repo_root", "repoRoot"), ("source_root", "sourceRoot"),
                    ("cwd", "cwd"), ("cwd_fallback", "cwdFallback"), ("copied_files", "copiedFiles"), ("source_dirty", "sourceDirty")]))
            }
            "inspectWorktreeRemoval" | "removeWorkspaceWorktree" => {
                let input = arg(1);
                let mut body = mapped_fields(&input, &[("path", "path"), ("deleteBranch", "delete_branch"),
                    ("excludeSessionId", "exclude_session_id"), ("force", "force")]);
                if let Some(discard) = input.get("discard") {
                    body["discard"] = if discard.is_object() { mapped_fields(discard,
                        &[("uncommittedFiles", "uncommitted_files"), ("uniqueCommits", "unique_commits")]) } else { discard.clone() };
                }
                let action = if method == "inspectWorktreeRemoval" { "inspect-removal" } else { "remove" };
                let data = self.post(&format!("/workspaces/{}/worktrees:{action}", url_escape_segment(string(0)?)), body)?;
                Ok(if method == "removeWorkspaceWorktree" { data } else { mapped_fields(&data, &[("path", "path"), ("missing", "missing"),
                    ("branch", "branch"), ("uncommitted_files", "uncommittedFiles"), ("unique_commits", "uniqueCommits"),
                    ("open_session_ids", "openSessionIds"), ("closed_session_count", "closedSessionCount"),
                    ("has_submodules", "hasSubmodules"), ("locked", "locked")]) })
            }
            "createSession" => {
                let input = arg(0);
                let mut body = mapped_fields(&input, &[("title", "title"), ("workspaceId", "workspace_id")]);
                body["metadata"] = mapped_fields(&input, &[("cwd", "cwd")]);
                let config = mapped_fields(&input, &[("model", "model"), ("planMode", "plan_mode")]);
                if config.as_object().is_some_and(|config| !config.is_empty()) { body["agent_config"] = config; }
                if let Some(worktree) = input.get("worktree") {
                    body["worktree"] = mapped_fields(worktree, &[("sourceBranch", "source_branch"),
                        ("includeLocalChanges", "include_local_changes"), ("useRemote", "use_remote")]);
                }
                let path = if self.host_id.is_none() { self.http.host_router.routeCreateSessionPath(input.get("workspaceId").and_then(Value::as_str)) } else { "/api/v1/sessions".into() };
                let data = self.request("POST", path.strip_prefix("/api/v1").unwrap_or(&path), Some(body), 40)?;
                let mut result = to_app_session_value(&data)?;
                if let Some(workspace) = input.get("workspaceId").and_then(Value::as_str) {
                    if let Some(host) = self.http.host_router.workspaceHost(workspace).filter(|host| !host.is_empty()) { result["hostId"] = json!(host); }
                }
                self.tag_owner(&mut result);
                Ok(result)
            }
            "getSession" | "findSession" | "moveSession" | "restoreSession" | "reloadSession" => {
                let id = url_escape_segment(string(0)?);
                let data = match method {
                    "findSession" => self.get(&format!("/sessions/{id}?hosts=include"))?,
                    "moveSession" => self.post(&format!("/sessions/{id}:move"), json!({ "work_dir": string(1)? }))?,
                    "restoreSession" => self.post(&format!("/sessions/{id}:restore"), json!({}))?,
                    "reloadSession" => self.post(&format!("/sessions/{id}:reload"), json!({}))?,
                    _ => self.get(&format!("/sessions/{id}"))?,
                };
                let mut result = to_app_session_value(&data)?;
                self.tag_owner(&mut result);
                Ok(result)
            }
            "getUrlMetadata" => Ok(mapped_fields(&self.request("GET", &format!("/url-metadata?url={}", url_escape_segment(string(0)?)), None, 8)?,
                &[("url", "url"), ("title", "title"), ("site_name", "siteName")])),
            "getFsHome" => Ok(match self.get("/fs:home") {
                Ok(data) => json!({ "home": data.get("home"), "recentRoots": data.get("recent_roots").cloned().unwrap_or(json!([])) }),
                Err(_) => json!({ "home": "", "recentRoots": [] }),
            }),
            "browseFs" => {
                let path = args.first().and_then(Value::as_str).map(|path| format!("?path={}", url_escape_segment(path))).unwrap_or_default();
                let data = self.get(&format!("/fs:browse{path}"))?;
                Ok(json!({ "path": data.get("path"), "parent": data.get("parent"),
                    "entries": list(&data, "entries", |entry| mapped_fields(entry, &[("name", "name"), ("path", "path"), ("is_dir", "isDir")])) }))
            }
            "mkdirFs" => self.post("/fs:mkdir", json!({ "path": string(0)? })),
            "listDirectory" | "listWorkspaceDirectory" => {
                let input = arg(1);
                let mut body = mapped_fields(&input, &[("path", "path"), ("depth", "depth"), ("showHidden", "show_hidden"),
                    ("allowIgnoredGlobs", "allow_ignored_globs"), ("allowExternalSymlinks", "allow_external_symlinks")]);
                let path = if method == "listWorkspaceDirectory" { body["workspace"] = json!(string(0)?); "/workspace/fs:list".to_string() }
                    else { if let Some(status) = input.get("includeGitStatus") { body["include_git_status"] = status.clone(); }
                        format!("/sessions/{}/fs:list", url_escape_segment(string(0)?)) };
                let data = self.post(&path, body)?;
                let mut result = mapped_fields(&data, &[("truncated", "truncated")]);
                result["items"] = list(&data, "items", crate::packages::app_core::src::api::daemon::mappers::to_app_fs_entry_value);
                if let Some(children) = data.get("children_by_path").and_then(Value::as_object) {
                    result["childrenByPath"] = Value::Object(children.iter().map(|(path, entries)| (path.clone(), Value::Array(entries.as_array().into_iter().flatten()
                        .map(crate::packages::app_core::src::api::daemon::mappers::to_app_fs_entry_value).collect()))).collect());
                }
                Ok(result)
            }
            "readFile" => Ok(mapped_fields(&self.post(&format!("/sessions/{}/fs:read", url_escape_segment(string(0)?)),
                mapped_fields(&arg(1), &[("path", "path"), ("offset", "offset"), ("length", "length"), ("allowExternalSymlinks", "allow_external_symlinks")]))?,
                &[("path", "path"), ("content", "content"), ("encoding", "encoding"), ("size", "size"), ("truncated", "truncated"),
                    ("etag", "etag"), ("mime", "mime"), ("language_id", "languageId"), ("line_count", "lineCount"), ("is_binary", "isBinary")])),
            "getFileDownloadUrl" => {
                let path = get_file_download_path(string(0)?, string(1)?, arg(2).get("allowExternalSymlinks").and_then(Value::as_bool) == Some(true));
                let path = self.path(path.strip_prefix("/api/v1").unwrap_or(&path));
                Ok(json!(format!("http://{}{}", self.http.addr, self.http.routed_path(&path))))
            }
            "searchFiles" | "suggestFiles" | "suggestFilesAtRoots" => {
                let mut body = mapped_fields(&arg(1), &[("query", "query"), ("limit", "limit"), ("showHidden", "show_hidden")]);
                body[if method == "suggestFilesAtRoots" { "roots" } else { "workspace" }] = arg(0);
                let path = match method { "searchFiles" => "/workspace/fs:search", "suggestFiles" => "/workspace/fs:suggest", _ => "/fs:suggest" };
                Ok(map_suggest_result(&self.post(path, body)?))
            }
            "grepFiles" => Ok(mapped_fields(&self.post(&format!("/sessions/{}/fs:grep", url_escape_segment(string(0)?)),
                mapped_fields(&arg(1), &[("pattern", "pattern"), ("regex", "regex"), ("caseSensitive", "case_sensitive")]))?,
                &[("files", "files"), ("files_scanned", "filesScanned"), ("truncated", "truncated"), ("elapsed_ms", "elapsedMs")])),
            "getGitStatus" | "getGitStatusBatch" => {
                let batch = method == "getGitStatusBatch";
                let data = self.post(&format!("/sessions/{}/fs:git_status{}", url_escape_segment(string(0)?), if batch { ":batch" } else { "" }),
                    mapped_fields(&arg(1), &[("root", "root"), ("roots", "roots"), ("paths", "paths"), ("includePullRequest", "include_pull_request"), ("includeUntracked", "include_untracked")]))?;
                Ok(if batch { crate::packages::app_core::src::api::daemon::mappers::to_git_status_batch_value(&data) }
                    else { crate::packages::app_core::src::api::daemon::mappers::to_git_status_entry_value(&data) })
            }
            "getPullRequest" => {
                let (data, details) = self.post_with_details(&format!("/sessions/{}/fs:pull_request", url_escape_segment(string(0)?)), mapped_fields(&arg(1), &[("root", "root")]))?;
                let mut result = mapped_fields(&details, &[("pull_request_status", "status"), ("pull_request_error", "error")]);
                result["pullRequest"] = if data.is_null() { Value::Null } else { mapped_fields(&data, &[("number", "number"), ("state", "state"), ("url", "url")]) };
                Ok(result)
            }
            "getPullRequestBatch" => {
                let data = self.post(&format!("/sessions/{}/fs:pull_request:batch", url_escape_segment(string(0)?)), mapped_fields(&arg(1), &[("roots", "roots")]))?;
                let statuses: serde_json::Map<String, Value> = data.get("statuses").and_then(Value::as_object).into_iter().flatten().map(|(root, lookup)|
                    (root.clone(), mapped_fields(lookup, &[("pull_request_status", "status"), ("pull_request_error", "error")]))).collect();
                Ok(json!({ "results": data.get("results").cloned().unwrap_or(json!({})), "statuses": statuses, "errors": data.get("errors").cloned().unwrap_or(json!({})) }))
            }
            "getFileDiff" => {
                let mut body = mapped_fields(&arg(2), &[("root", "root")]);
                body["path"] = json!(string(1)?);
                let data = self.post(&format!("/sessions/{}/fs:diff", url_escape_segment(string(0)?)), body)?;
                Ok(json!({ "path": data.get("path"), "diff": data.get("diff"), "truncated": data.get("truncated").cloned().filter(|value| !value.is_null()).unwrap_or(json!(false)) }))
            }
            "openFile" | "revealFile" => self.post(&format!("/sessions/{}/fs:{}", url_escape_segment(string(0)?), if method == "openFile" { "open" } else { "reveal" }),
                mapped_fields(&arg(1), if method == "openFile" { &[("path", "path"), ("line", "line")][..] } else { &[("path", "path")][..] })),
            "openInApp" => {
                let mut body = json!({ "app_id": string(1)?, "path": string(2)? });
                if let Some(line) = args.get(3).filter(|value| !value.is_null()) { body["line"] = line.clone(); }
                self.post(&format!("/sessions/{}/fs:open-in", url_escape_segment(string(0)?)), body).map(|_| Value::Null)
            }
            "getSessionSpec" | "getSessionTowerStatus" | "getSessionHelloWorld" => self.get(&format!("/sessions/{}/{}", url_escape_segment(string(0)?),
                match method { "getSessionSpec" => "spec", "getSessionTowerStatus" => "tower", _ => "hello-world" })),
            "resumeSessionSpec" => self.post(&format!("/sessions/{}/spec::resume", url_escape_segment(string(0)?)), json!({})),
            "advanceSessionHelloWorld" | "waiveSessionHelloWorld" => {
                let mut body = json!({}); body[if method == "advanceSessionHelloWorld" { "stage" } else { "item" }] = arg(1);
                self.post(&format!("/sessions/{}/hello-world:{}", url_escape_segment(string(0)?), if method == "advanceSessionHelloWorld" { "stage" } else { "waive" }), body)
            }
            "clearPlan" | "initSession" | "exportSessionMarkdown" => {
                let id = url_escape_segment(string(0)?);
                self.post(&match method { "clearPlan" => format!("/sessions/{id}:clear-plan"), "initSession" => format!("/sessions/{id}:init"), _ => format!("/sessions/{id}/export-md") }, json!({}))
            }
            "getEngineLocale" => Ok(self.get("/locale")?.get("locale").cloned().unwrap_or(Value::Null)),
            "setEngineLocale" => Ok(self.post("/locale", json!({ "locale": string(0)? }))?.get("locale").cloned().unwrap_or(Value::Null)),
            "getSessionGoalQueue" | "appendSessionGoalQueueItem" | "updateSessionGoalQueueItem" | "removeSessionGoalQueueItem" | "moveSessionGoalQueueItem" | "restoreSessionGoalQueueItem" => {
                let mut path = format!("/sessions/{}/goal-queue", url_escape_segment(string(0)?));
                let data = match method {
                    "getSessionGoalQueue" => self.get(&path)?,
                    "appendSessionGoalQueueItem" => {
                        let mut body = json!({ "objective": string(1)? });
                        if let Some(criterion) = args.get(2).filter(|value| !value.is_null()) { body["completion_criterion"] = criterion.clone(); }
                        self.post(&path, body)?
                    }
                    "restoreSessionGoalQueueItem" => self.post(&format!("{path}:restore"), mapped_fields(&arg(1), &[("id", "id"), ("objective", "objective"),
                        ("completionCriterion", "completion_criterion"), ("createdAt", "created_at"), ("updatedAt", "updated_at")]))?,
                    _ => {
                        path.push_str(&format!("/{}", url_escape_segment(string(1)?)));
                        match method {
                            "updateSessionGoalQueueItem" => {
                                let mut body = json!({ "objective": string(2)? });
                                if let Some(criterion) = args.get(3).filter(|value| !value.is_null()) { body["completion_criterion"] = criterion.clone(); }
                                self.request("PATCH", &path, Some(body), 40)?
                            }
                            "moveSessionGoalQueueItem" => self.post(&format!("{path}:move"), json!({ "direction": string(2)? }))?,
                            _ => self.request("DELETE", &path, None, 40)?,
                        }
                    }
                };
                Ok(crate::packages::app_core::src::api::daemon::mappers::to_app_upcoming_goals_value(&data))
            }
            "optimizePrompt" | "optimizeGoal" => {
                let input = arg(1);
                let mut body = mapped_fields(&input, &[("text", "text"), ("recentTurns", "recent_turns"), ("timeoutMs", "timeout_ms"), ("thinking", "thinking"),
                    ("objective", "objective"), ("completionCriterion", "completion_criterion")]);
                if method == "optimizeGoal" {
                    if let Some(answers) = input.get("answers").and_then(Value::as_array) { body["answers"] = Value::Array(answers.iter().map(|answer| mapped_fields(answer, &[("questionId", "question_id"), ("answers", "answers")])).collect()); }
                }
                let data = self.request("POST", &format!("/sessions/{}:{}", url_escape_segment(string(0)?), if method == "optimizeGoal" { "optimize-goal" } else { "optimize" }), Some(body),
                    optimize_prompt_timeout_secs(input.get("timeoutMs").and_then(Value::as_u64)))?;
                if method == "optimizePrompt" { return Ok(data); }
                Ok(match parse_goal_optimize_response(&data) {
                    GoalOptimizeResult::Questions(questions) => json!({ "kind": "questions", "questions": questions }),
                    GoalOptimizeResult::Result { objective, completion_criterion } => {
                        let mut result = json!({ "kind": "result", "objective": objective });
                        if let Some(criterion) = completion_criterion { result["completionCriterion"] = json!(criterion); }
                        result
                    }
                })
            }
            "editSessionGoal" => Ok(crate::packages::app_core::src::api::daemon::mappers::to_app_goal_value(&self.request("PATCH", &format!("/sessions/{}/goal", url_escape_segment(string(0)?)),
                Some(mapped_fields(&arg(1), &[("objective", "objective"), ("completionCriterion", "completion_criterion")])), 40)?)),
            "runShellCommand" => Ok(mapped_fields(&self.request("POST", &format!("/sessions/{}:shell", url_escape_segment(string(0)?)),
                Some(mapped_fields(&arg(1), &[("command", "command"), ("commandId", "command_id")])), 11 * 60)?,
                &[("stdout", "stdout"), ("stderr", "stderr"), ("is_error", "isError"), ("backgrounded", "backgrounded")])),
            "cancelShellCommand" => self.post(&format!("/sessions/{}:cancel-shell", url_escape_segment(string(0)?)), json!({ "command_id": string(1)? })),
            "listSessionOperations" => Ok(self.get(&app_query_path(&format!("/sessions/{}/operations", url_escape_segment(string(0)?)), &json!({ "limit": arg(1) }), &[("limit", "limit")]))?.get("operations").cloned().unwrap_or(json!([]))),
            "undoSessionOperation" | "redoSessionOperation" | "restoreSessionOperation" => {
                let action = match method { "undoSessionOperation" => "undo", "redoSessionOperation" => "redo", _ => "restore" };
                let body = if method == "restoreSessionOperation" { json!({ "target_id": string(1)? }) } else { json!({}) };
                Ok(self.post(&format!("/sessions/{}/operations:{action}", url_escape_segment(string(0)?)), body)?.get("operation").cloned().unwrap_or(Value::Null))
            }
            "listImportCandidates" => {
                let data = self.get("/sessions:import-candidates")?;
                let mut result = mapped_fields(&data, &[("already_imported", "alreadyImported"), ("missing_folder", "missingFolder")]);
                result["candidates"] = list(&data, "candidates", |candidate| mapped_fields(candidate, &[("session_id", "sessionId"), ("source", "source"),
                    ("source_id", "sourceId"), ("path", "path"), ("cwd", "cwd"), ("modified_at", "modifiedAt")]));
                Ok(result)
            }
            "importExternalSessions" => Ok(mapped_fields(&self.post("/sessions:import-external", mapped_fields(&arg(0), &[("sessionIds", "session_ids"), ("days", "days")]))?,
                &[("imported", "imported"), ("already_imported", "alreadyImported"), ("missing_folder", "missingFolder"), ("in_use", "inUse"), ("empty", "empty"), ("unsupported", "unsupported"), ("failed", "failed")])),
            "addWorkspaceDir" => Ok(mapped_fields(&self.post(&format!("/workspaces/{}/add-dir", url_escape_segment(string(0)?)), mapped_fields(&arg(1), &[("path", "path"), ("persist", "persist")]))?,
                &[("project_root", "projectRoot"), ("config_path", "configPath"), ("additional_dirs", "additionalDirs"), ("persisted", "persisted")])),
            "lookupWorktree" | "enclosingRepoRoot" => {
                let data = self.post("/worktrees:lookup", json!({ "path": string(0)? }))?;
                if method == "enclosingRepoRoot" { return Ok(data.get("enclosing_repo_root").cloned().unwrap_or(Value::Null)); }
                let Some(found) = data.get("worktree").filter(|found| !found.is_null()) else { return Ok(Value::Null); };
                let mut result = mapped_fields(found, &[("repo_root", "repoRoot"), ("branch", "branch"), ("session_count", "sessionCount")]);
                if let Some(workspace) = found.get("workspace") { result["workspace"] = to_app_workspace_value(workspace)?; }
                Ok(result)
            }
            "listCronTasks" => Ok(list(&self.get(&format!("/sessions/{}/cron", url_escape_segment(string(0)?)))?, "tasks", to_app_cron_task)),
            "createCronTask" => Ok(to_app_cron_task(&self.post(&format!("/sessions/{}/cron", url_escape_segment(string(0)?)), mapped_fields(&arg(1), &[("cron", "cron"), ("prompt", "prompt"), ("recurring", "recurring")]))?)),
            "deleteCronTask" => self.request("DELETE", &format!("/sessions/{}/cron/{}", url_escape_segment(string(0)?), url_escape_segment(string(1)?)), None, 40),
            "getSuperAgentStatus" => self.get("/superagent/status"),
            "getSuperAgentHealth" => self.get("/superagent/health"),
            "listSuperAgentTickets" => Ok(self.get(&app_query_path("/superagent/tickets", &arg(0), &[("state", "state"), ("action", "action"), ("attentionOnly", "attention_only"), ("limit", "limit")]))?.get("tickets").cloned().unwrap_or(json!([]))),
            "getSuperAgentTicket" => Ok(self.get(&format!("/superagent/tickets/{}", url_escape_segment(string(0)?)))?.get("ticket").cloned().unwrap_or(Value::Null)),
            "runSuperAgentTicketAction" => self.post(&format!("/superagent/tickets/{}:{}", url_escape_segment(string(0)?), url_escape_segment(string(1)?)), args.get(2).filter(|value| !value.is_null()).cloned().unwrap_or(json!({}))),
            "listSuperAgentSpaces" => Ok(list(&self.get("/superagent/spaces")?, "spaces", to_app_super_agent_space_view)),
            "createSuperAgentSpace" | "updateSuperAgentSpace" => {
                let update = method == "updateSuperAgentSpace";
                let body = mapped_fields(&arg(usize::from(update)), &[("name", "name"), ("goal", "goal"), ("projects", "projects"), ("context", "context")]);
                let path = if update { format!("/superagent/spaces/{}", url_escape_segment(string(0)?)) } else { "/superagent/spaces".into() };
                Ok(to_app_super_agent_space(&self.request(if update { "PATCH" } else { "POST" }, &path, Some(body), 40)?["space"]))
            }
            "writeSuperAgentSpaceContext" => self.post(&format!("/superagent/spaces/{}/context", url_escape_segment(string(0)?)), mapped_fields(&arg(1), &[("context", "context"), ("revision", "revision")])),
            "getSuperAgentMode" => Ok(mapped_fields(&self.post(&format!("/sessions/{}:superagent-mode", url_escape_segment(string(0)?)), json!({}))?, &[("enabled", "enabled")])),
            "setSuperAgentMode" => self.post(&format!("/sessions/{}:superagent-mode", url_escape_segment(string(0)?)), json!({ "enabled": arg(1) })),
            "getSuperAgentPolicy" => Ok(self.get("/superagent/policy")?.get("policy").cloned().unwrap_or(Value::Null)),
            "updateSuperAgentPolicy" => Ok(self.request("PATCH", "/superagent/policy", Some(arg(0)), 40)?.get("policy").cloned().unwrap_or(Value::Null)),
            "resetSuperAgentPolicy" => Ok(self.post("/superagent/policy:reset", json!({}))?.get("policy").cloned().unwrap_or(Value::Null)),
            "listSuperAgentEvaluations" => Ok(self.get(&app_query_path("/superagent/evaluations", &arg(0), &[("decision", "decision"), ("limit", "limit")]))?.get("evaluations").cloned().unwrap_or(json!([]))),
            "pauseSuperAgent" => self.post("/superagent/pause", json!({})),
            "resumeSuperAgent" => self.post("/superagent/resume", json!({})),
            "listSuperAgentSources" => Ok(self.get("/superagent/sources")?.get("sources").cloned().unwrap_or(json!([]))),
            "pollSuperAgentSource" => self.post(&format!("/superagent/sources/{}:poll", url_escape_segment(string(0)?)), json!({})),
            _ => Err(format!("unknown daemon API method: {method}")),
        }
    }
}

impl crate::packages::app_client::src::client::deps::KimiWebApi for DaemonKimiWebApi {
    fn call(&self, method: &str, params: &Value) -> Result<Value, String> {
        DaemonKimiWebApi::call(self, method, params)
    }

    fn download_file(&self, session_id: &str, path: &str, options: crate::packages::app_core::src::api::daemon::http::HttpBinaryOptions) -> Result<crate::packages::app_core::src::api::daemon::http::HttpBinaryResponse, String> {
        self.cancellation.check()?;
        let path = get_file_download_path(session_id, path, true);
        let path = match self.host_id.as_deref() {
            Some(host) => format!("/api/v1/hosts/{}/proxy{path}", url_escape_segment(host)),
            None => path,
        };
        self.http.request_binary(&path, options, &self.cancellation)
    }

    fn download_host_file(&self, path: &str, options: crate::packages::app_core::src::api::daemon::http::HttpBinaryOptions) -> Result<crate::packages::app_core::src::api::daemon::http::HttpBinaryResponse, String> {
        self.cancellation.check()?;
        let path = append_query(self.path("/fs:content"), &[("path", path.to_string())]);
        self.http.request_binary(&path, options, &self.cancellation)
    }

    fn upload_file(&self, bytes: &[u8], name: &str, mime: &str) -> Result<Value, String> {
        self.cancellation.check()?;
        if bytes.len() as u64 > MAX_UPLOAD_BYTES {
            return Err(format!("api code 41302: FileTooLargeError: upload exceeds limit {MAX_UPLOAD_BYTES}"));
        }
        if name.is_empty() || mime.is_empty() || name.contains(['\r', '\n']) || mime.contains(['\r', '\n']) {
            return Err("uploadFile requires a valid name and MIME type".into());
        }
        let response = self.http.request_multipart(&self.path("/files"), "file", name, mime, bytes)?;
        self.cancellation.check()?;
        let id = response.get("id").and_then(Value::as_str).filter(|id| !id.is_empty()).ok_or("uploadFile: response is missing id")?;
        Ok(json!({ "id": id, "name": response.get("name").and_then(Value::as_str).unwrap_or(name),
            "mediaType": response.get("media_type").and_then(Value::as_str).filter(|mime| !mime.is_empty()).unwrap_or(mime),
            "size": response.get("size").and_then(Value::as_u64).unwrap_or(bytes.len() as u64) }))
    }
}

impl crate::packages::app_client::src::client::deps::HostRoutingControls for DaemonKimiWebApi {
    fn device_api(&self, host_id: Option<&str>) -> Option<Arc<dyn crate::packages::app_client::src::client::deps::KimiWebApi>> {
        match host_id {
            Some(host) if self.http.host_router.hostStatus(host).as_deref() != Some("ready") => None,
            Some(host) => Some(Arc::new(self.for_host(host))),
            None => Some(Arc::new(self.clone())),
        }
    }
}

pub fn to_wire_config_patch(input: &Value) -> Value {
    const KEYS: &[(&str, &str)] = &[("providers", "providers"), ("defaultProvider", "default_provider"),
        ("defaultModel", "default_model"), ("secondaryModel", "secondary_model"), ("tools", "tools"),
        ("models", "models"), ("thinking", "thinking"), ("planMode", "plan_mode"), ("yolo", "yolo"),
        ("defaultPermissionMode", "default_permission_mode"), ("defaultPlanMode", "default_plan_mode"),
        ("autoSessionTitle", "auto_session_title"), ("permission", "permission"), ("hooks", "hooks"),
        ("services", "services"), ("mergeAllAvailableSkills", "merge_all_available_skills"),
        ("extraSkillDirs", "extra_skill_dirs"), ("loopControl", "loop_control"), ("background", "background"),
        ("experimental", "experimental"), ("promptOptimizer", "prompt_optimizer"), ("advisor", "advisor"),
        ("edge", "edge"), ("draftReview", "draft_review"), ("completionGuard", "completion_guard"),
        ("autoReview", "auto_review"), ("github", "github"), ("telemetry", "telemetry"),
        ("disableFeedbackSurvey", "disable_feedback_survey"), ("updateChannel", "update_channel"),
        ("warnings", "warnings"), ("raw", "raw")];
    let mut result = mapped_fields(input, KEYS);
    for (source, target, fields) in [
        ("promptOptimizer", "prompt_optimizer", &[("timeoutMs", "timeout_ms"), ("effort", "effort")][..]),
        ("advisor", "advisor", &[("enabled", "enabled"), ("model", "model"), ("effort", "effort"), ("timeoutMs", "timeout_ms")][..]),
        ("edge", "edge", &[("enabled", "enabled"), ("mode", "mode"), ("quant", "quant"), ("idleUnloadMs", "idle_unload_ms"),
            ("guardMode", "guard_mode"), ("factCardDistill", "fact_card_distill"), ("interferenceThreshold", "interference_threshold"),
            ("guardian", "guardian"), ("goalJudge", "goal_judge"), ("visionDigest", "vision_digest"), ("toolSelect", "tool_select"),
            ("knowledgeLearner", "knowledge_learner"), ("contextProjector", "context_projector"), ("localRefiner", "local_refiner")][..]),
        ("draftReview", "draft_review", &[("timeoutMs", "timeout_ms")][..]),
        ("completionGuard", "completion_guard", &[("enabled", "enabled"), ("mode", "mode"), ("activationTier", "activation_tier"),
            ("maxStopsWithoutProgress", "max_stops_without_progress"), ("maxAttemptsPerItem", "max_attempts_per_item"),
            ("stripPrematureText", "strip_premature_text"), ("proactiveCheckpoints", "proactive_checkpoints"),
            ("proactiveEditThreshold", "proactive_edit_threshold"), ("proactiveLineThreshold", "proactive_line_threshold"),
            ("detectBlindWrite", "detect_blind_write"), ("repeatActionThreshold", "repeat_action_threshold"),
            ("rehydrateAfterCompaction", "rehydrate_after_compaction"), ("injectHostVerifyResult", "inject_host_verify_result"),
            ("refinerEnabled", "refiner_enabled"), ("refinerModel", "refiner_model"), ("auditLog", "audit_log"),
            ("stateFile", "state_file"), ("checks", "checks"), ("providers", "providers")][..]),
    ] {
        if let Some(value) = input.get(source).filter(|value| value.is_object()) {
            result[target] = mapped_fields(value, fields);
        }
    }
    result
}

#[cfg(test)]
mod unified_api_tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::time::{Duration, Instant};

    fn client(listener: &TcpListener) -> DaemonKimiWebApi {
        DaemonKimiWebApi::new(Http { addr: listener.local_addr().unwrap().to_string(),
            token: Arc::new(std::sync::Mutex::new("test-token".into())), token_from_file: false,
            host_router: Default::default(), session_hosts: Default::default(), ws_hosts: Default::default() })
    }

    fn server(response: Value) -> (DaemonKimiWebApi, std::thread::JoinHandle<(String, Value)>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let api = client(&listener);
        let handle = std::thread::spawn(move || {
            let start = Instant::now();
            let (mut stream, _) = loop {
                match listener.accept() {
                    Ok(peer) => break peer,
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        assert!(start.elapsed() < Duration::from_secs(5), "API request did not connect");
                        std::thread::sleep(Duration::from_millis(1));
                    }
                    Err(error) => panic!("accept: {error}"),
                }
            };
            stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut first = String::new();
            reader.read_line(&mut first).unwrap();
            let mut length = 0;
            loop {
                let mut line = String::new();
                assert!(reader.read_line(&mut line).unwrap() > 0);
                if line == "\r\n" { break; }
                if let Some((name, value)) = line.split_once(':') {
                    if name.eq_ignore_ascii_case("content-length") { length = value.trim().parse::<usize>().unwrap(); }
                }
            }
            let mut body = vec![0; length];
            reader.read_exact(&mut body).unwrap();
            let body = if body.is_empty() { Value::Null } else { serde_json::from_slice(&body).unwrap() };
            let bytes = json!({ "code": 0, "msg": "ok", "data": response }).to_string();
            let headers = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", bytes.len());
            stream.write_all(headers.as_bytes()).unwrap();
            stream.write_all(bytes.as_bytes()).unwrap();
            (first.trim().to_string(), body)
        });
        (api, handle)
    }

    #[core::prelude::v1::test]
    fn routes_directory_reads_through_host_and_maps_nested_file_entries() {
        let (api, request) = server(json!({ "items": [{ "path": "src", "name": "src", "kind": "directory", "is_directory": true }],
            "children_by_path": { "src": [{ "path": "src/a.rs", "name": "a.rs", "language_id": "rust", "is_binary": false }] }, "truncated": false }));
        let result = api.for_host("remote").call("listDirectory", &json!(["s1", { "path": "src", "includeGitStatus": true, "allowExternalSymlinks": false }])).unwrap();
        assert_eq!(result["items"][0]["isDirectory"], json!(true));
        assert_eq!(result["childrenByPath"]["src"][0]["languageId"], json!("rust"));
        let (line, body) = request.join().unwrap();
        assert_eq!(line, "POST /api/v1/hosts/remote/proxy/api/v1/sessions/s1/fs:list HTTP/1.1");
        assert_eq!(body, json!({ "path": "src", "include_git_status": true, "allow_external_symlinks": false }));
    }

    #[core::prelude::v1::test]
    fn maps_plugin_marketplace_locales_and_preserves_optional_fields() {
        let (api, request) = server(json!({ "entries": [{ "id": "plugin", "displayName": "Plugin", "source": "source", "locale": {
            "default_locale": "en", "zh": { "display_name": "示例", "short_description": "简介" }
        } }] }));
        let result = api.call("listPluginMarketplace", &json!(["official"])).unwrap();
        assert_eq!(result[0]["locale"]["defaultLocale"], json!("en"));
        assert_eq!(result[0]["locale"]["zh"], json!({ "displayName": "示例", "shortDescription": "简介" }));
        assert!(result[0].get("distribution").is_none());
        assert!(request.join().unwrap().0.starts_with("GET /api/v1/plugins/marketplace?source=official "));
    }

    #[core::prelude::v1::test]
    fn disposal_rejects_primary_and_host_requests_before_connecting() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let api = client(&listener);
        let host = api.for_host("remote");
        api.dispose();
        assert_eq!(api.call("listPlugins", &json!([])), Err("daemon client disposed".into()));
        assert_eq!(host.call("getCapability", &json!(["native"])), Err("daemon client disposed".into()));
        assert!(matches!(listener.accept(), Err(error) if error.kind() == std::io::ErrorKind::WouldBlock));
    }

    #[core::prelude::v1::test]
    fn sends_skill_activation_with_wire_attachments_and_prompt_identity() {
        let (api, request) = server(json!({ "activated": true, "skill_name": "review" }));
        let result = api.call("activateSkill", &json!(["s1", "review", "src", [{ "type": "image", "source": { "kind": "sessionMedia", "fileId": "f1" } }],
            { "skillPath": "/skills/review", "promptId": "prompt1", "metadata": { "source": "composer" } }])).unwrap();
        assert_eq!(result, json!({ "activated": true, "skillName": "review" }));
        let (line, body) = request.join().unwrap();
        assert_eq!(line, "POST /api/v1/sessions/s1/skills/review:activate HTTP/1.1");
        assert_eq!(body["prompt_id"], json!("prompt1"));
        assert_eq!(body["path"], json!("/skills/review"));
        assert_eq!(body["attachments"][0]["source"], json!({ "kind": "session_media", "file_id": "f1" }));
    }
}
