//! Session REST calls (list/create/open/move/archive) against KAP.

fn fetch_sessions(http: &Http) -> Result<Vec<SessionRow>, String> {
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

fn send_sessions(http: &Http, tx: &Sender<BackendMsg>) {
    match fetch_sessions(http) {
        Ok(rows) => {
            let _ = tx.send(BackendMsg::Sessions(rows));
        }
        Err(e) => {
            let _ = tx.send(BackendMsg::Status(tr_fmt_named(initial_locale(), "会话列表加载失败: {e}", &[("e", (e).to_string())])));
        }
    }
}

fn normalize_root_key(path: &str) -> String {
    normalize_ws_key(path)
}

fn resolve_workspace_id(http: &Http, root: &str) -> Option<String> {
    let want = normalize_root_key(root);
    let data = http.request("GET", "/api/v1/workspaces", None).ok()?;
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
        if item.get("kind").and_then(Value::as_str) == Some("managed") {
            return Some(id.to_string());
        }
        if fallback.is_none() {
            fallback = Some(id.to_string());
        }
    }
    fallback
}

fn create_session(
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
    match resolve_workspace_id(http, &root) {
        Some(id) => {
            body["workspace_id"] = Value::String(id);
        }
        None => {
            body["workspace_root"] = Value::String(root);
        }
    }
    let data = http.request("POST", "/api/v1/sessions", Some(body))?;
    http.host_router.setSessionHost(
        data.get("id").and_then(Value::as_str).unwrap_or(""),
        data.get("host_id")
            .or_else(|| data.get("hostId"))
            .and_then(Value::as_str)
            .unwrap_or(""),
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
        http.host_router.setWorkspaceHost(
            width,
            data.get("host_id")
                .or_else(|| data.get("hostId"))
                .and_then(Value::as_str)
                .unwrap_or(""),
        );
    }
    data.get("id")
        .and_then(Value::as_str)
        .map(|s| s.to_string())
        .ok_or_else(|| "建会话失败: 响应无 id".to_string())
}

fn discovered_agent_ids(http: &Http, session_id: &str) -> Vec<String> {
    let mut ids: Vec<String> = vec!["main".to_string()];
    if let Ok(data) = http.request("GET", &format!("/api/v1/sessions/{session_id}"), None) {
        http.host_router.setSessionHost(
            session_id,
            data.get("host_id")
                .or_else(|| data.get("hostId"))
                .and_then(Value::as_str)
                .unwrap_or(""),
        );
        http.host_router.setSessionWorkspace(
            session_id,
            data.get("workspace_id")
                .or_else(|| data.get("workspaceId"))
                .and_then(Value::as_str)
                .unwrap_or(""),
        );
        for key in ["agents", "agent_ids"] {
            if let Some(arr) = data.get(key).and_then(Value::as_array) {
                for entry in arr {
                    let candidate = match entry {
                        Value::String(s) => Some(s.clone()),
                        other => other
                            .get("agent_id")
                            .or_else(|| other.get("id"))
                            .and_then(Value::as_str)
                            .map(|s| s.to_string()),
                    };
                    if let Some(id) = candidate {
                        if !id.is_empty() && !ids.contains(&id) {
                            ids.push(id);
                        }
                    }
                }
            }
        }
    }
    ids
}

fn fetch_queued(http: &Http, session_id: &str, tx: &Sender<BackendMsg>) {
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

fn fetch_turns_page(http: &Http, session_id: &str) -> Result<Value, String> {
    fetch_turns_page_for(http, session_id, "main")
}

fn fetch_turns_page_for(http: &Http, session_id: &str, agent_id: &str) -> Result<Value, String> {
    http.request_timeout(
        "GET",
        &format!("/api/v1/sessions/{session_id}/agents/{agent_id}/turns?page_size=10"),
        None,
        120,
    )
}

fn fetch_older_page(http: &Http, session_id: &str, before_ordinal: i64) -> Result<Value, String> {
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

fn external_server_connect() -> Option<Result<Http, String>> {
    let raw = std::env::var("KIMI_SERVER_URL").ok()?;
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    Some(external_server_connect_inner(trimmed))
}

fn external_server_connect_inner(value: &str) -> Result<Http, String> {
    let lower_prefix = value.get(..7).unwrap_or("");
    if lower_prefix.eq_ignore_ascii_case("https:/") {
        return Err(
            "external server https:// is unsupported by the native transport".to_string(),
        );
    }
    if !lower_prefix.eq_ignore_ascii_case("http://") {
        return Err(format!("invalid external server url: {value}"));
    }
    let rest = &value[7..];
    let auth_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..auth_end];
    let after = &rest[auth_end..];
    let raw_path = after.split(['?', '#']).next().unwrap_or("");
    let mut path = raw_path
        .strip_suffix("/v1/")
        .or_else(|| raw_path.strip_suffix("/v1"))
        .unwrap_or(raw_path);
    if let Some(stripped) = path.strip_suffix('/') {
        path = stripped;
    }
    if !path.is_empty() {
        return Err("external server path prefix is unsupported by the native transport".to_string());
    }
    let hostport = authority.rsplit('@').next().unwrap_or("");
    if hostport.is_empty() {
        return Err(format!("invalid external server url: {value}"));
    }
    let needs_port = if hostport.starts_with('[') {
        match hostport.find(']') {
            Some(end) => hostport[end + 1..].is_empty(),
            None => return Err(format!("invalid external server url: {value}")),
        }
    } else {
        !hostport.contains(':')
    };
    let addr = if needs_port {
        format!("{hostport}:80")
    } else {
        hostport.to_string()
    };
    let token = std::fs::read_to_string(kimi_home().join("server.token"))
        .map(|text| text.trim().to_string())
        .unwrap_or_default();
    Ok(Http {
        addr,
        token: Arc::new(std::sync::Mutex::new(token)),
        token_from_file: true,
        host_router: hostRouting::HostRouter::default(),
    })
}

fn continue_pending_sessions(http: Http) {
    let Some(path) = electron_ui_state_path() else {
        return;
    };
    let Ok(text) = std::fs::read_to_string(&path) else {
        return;
    };
    let Ok(mut state) = serde_json::from_str::<Value>(&text) else {
        return;
    };
    let Some(pending) = state.get("pendingSessionContinue").cloned() else {
        return;
    };
    if let Some(obj) = state.as_object_mut() {
        obj.remove("pendingSessionContinue");
    }
    let _ = write_json_atomic(&path, &state);
    let Some(obj) = pending.as_object() else {
        return;
    };
    let Some(ids) = obj.get("sessionIds").and_then(Value::as_array) else {
        return;
    };
    let Some(from_version) = obj.get("fromVersion").and_then(Value::as_str) else {
        return;
    };
    let Some(armed_at) = obj.get("armedAt").and_then(Value::as_f64) else {
        return;
    };
    if !armed_at.is_finite() || from_version == env!("CARGO_PKG_VERSION") {
        return;
    }
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as f64)
        .unwrap_or(0.0);
    let age = now_ms - armed_at;
    if !(0.0..=600_000.0).contains(&age) {
        return;
    }
    for id in ids
        .iter()
        .filter_map(Value::as_str)
        .filter(|s| !s.is_empty())
    {
        let _ = http.request_timeout(
            "POST",
            &format!("/api/v1/sessions/{}:continue", url_escape_segment(id)),
            Some(json!({})),
            15,
        );
    }
}
fn fetch_sessions(http: &Http) -> Result<Vec<SessionRow>, String> {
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

fn send_sessions(http: &Http, tx: &Sender<BackendMsg>) {
    match fetch_sessions(http) {
        Ok(rows) => {
            let _ = tx.send(BackendMsg::Sessions(rows));
        }
        Err(e) => {
            let _ = tx.send(BackendMsg::Status(tr_fmt_named(initial_locale(), "会话列表加载失败: {e}", &[("e", (e).to_string())])));
        }
    }
}

fn normalize_root_key(path: &str) -> String {
    normalize_ws_key(path)
}

fn resolve_workspace_id(http: &Http, root: &str) -> Option<String> {
    let want = normalize_root_key(root);
    let data = http.request("GET", "/api/v1/workspaces", None).ok()?;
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
        if item.get("kind").and_then(Value::as_str) == Some("managed") {
            return Some(id.to_string());
        }
        if fallback.is_none() {
            fallback = Some(id.to_string());
        }
    }
    fallback
}

fn create_session(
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
    match resolve_workspace_id(http, &root) {
        Some(id) => {
            body["workspace_id"] = Value::String(id);
        }
        None => {
            body["workspace_root"] = Value::String(root);
        }
    }
    let data = http.request("POST", "/api/v1/sessions", Some(body))?;
    http.host_router.setSessionHost(
        data.get("id").and_then(Value::as_str).unwrap_or(""),
        data.get("host_id")
            .or_else(|| data.get("hostId"))
            .and_then(Value::as_str)
            .unwrap_or(""),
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
        http.host_router.setWorkspaceHost(
            width,
            data.get("host_id")
                .or_else(|| data.get("hostId"))
                .and_then(Value::as_str)
                .unwrap_or(""),
        );
    }
    data.get("id")
        .and_then(Value::as_str)
        .map(|s| s.to_string())
        .ok_or_else(|| "建会话失败: 响应无 id".to_string())
}

fn discovered_agent_ids(http: &Http, session_id: &str) -> Vec<String> {
    let mut ids: Vec<String> = vec!["main".to_string()];
    if let Ok(data) = http.request("GET", &format!("/api/v1/sessions/{session_id}"), None) {
        http.host_router.setSessionHost(
            session_id,
            data.get("host_id")
                .or_else(|| data.get("hostId"))
                .and_then(Value::as_str)
                .unwrap_or(""),
        );
        http.host_router.setSessionWorkspace(
            session_id,
            data.get("workspace_id")
                .or_else(|| data.get("workspaceId"))
                .and_then(Value::as_str)
                .unwrap_or(""),
        );
        for key in ["agents", "agent_ids"] {
            if let Some(arr) = data.get(key).and_then(Value::as_array) {
                for entry in arr {
                    let candidate = match entry {
                        Value::String(s) => Some(s.clone()),
                        other => other
                            .get("agent_id")
                            .or_else(|| other.get("id"))
                            .and_then(Value::as_str)
                            .map(|s| s.to_string()),
                    };
                    if let Some(id) = candidate {
                        if !id.is_empty() && !ids.contains(&id) {
                            ids.push(id);
                        }
                    }
                }
            }
        }
    }
    ids
}

fn fetch_queued(http: &Http, session_id: &str, tx: &Sender<BackendMsg>) {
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

fn fetch_turns_page(http: &Http, session_id: &str) -> Result<Value, String> {
    fetch_turns_page_for(http, session_id, "main")
}

fn fetch_turns_page_for(http: &Http, session_id: &str, agent_id: &str) -> Result<Value, String> {
    http.request_timeout(
        "GET",
        &format!("/api/v1/sessions/{session_id}/agents/{agent_id}/turns?page_size=10"),
        None,
        120,
    )
}

fn fetch_older_page(http: &Http, session_id: &str, before_ordinal: i64) -> Result<Value, String> {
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

fn external_server_connect() -> Option<Result<Http, String>> {
    let raw = std::env::var("KIMI_SERVER_URL").ok()?;
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    Some(external_server_connect_inner(trimmed))
}

fn external_server_connect_inner(value: &str) -> Result<Http, String> {
    let lower_prefix = value.get(..7).unwrap_or("");
    if lower_prefix.eq_ignore_ascii_case("https:/") {
        return Err(
            "external server https:// is unsupported by the native transport".to_string(),
        );
    }
    if !lower_prefix.eq_ignore_ascii_case("http://") {
        return Err(format!("invalid external server url: {value}"));
    }
    let rest = &value[7..];
    let auth_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..auth_end];
    let after = &rest[auth_end..];
    let raw_path = after.split(['?', '#']).next().unwrap_or("");
    let mut path = raw_path
        .strip_suffix("/v1/")
        .or_else(|| raw_path.strip_suffix("/v1"))
        .unwrap_or(raw_path);
    if let Some(stripped) = path.strip_suffix('/') {
        path = stripped;
    }
    if !path.is_empty() {
        return Err("external server path prefix is unsupported by the native transport".to_string());
    }
    let hostport = authority.rsplit('@').next().unwrap_or("");
    if hostport.is_empty() {
        return Err(format!("invalid external server url: {value}"));
    }
    let needs_port = if hostport.starts_with('[') {
        match hostport.find(']') {
            Some(end) => hostport[end + 1..].is_empty(),
            None => return Err(format!("invalid external server url: {value}")),
        }
    } else {
        !hostport.contains(':')
    };
    let addr = if needs_port {
        format!("{hostport}:80")
    } else {
        hostport.to_string()
    };
    let token = std::fs::read_to_string(kimi_home().join("server.token"))
        .map(|text| text.trim().to_string())
        .unwrap_or_default();
    Ok(Http {
        addr,
        token: Arc::new(std::sync::Mutex::new(token)),
        token_from_file: true,
        host_router: hostRouting::HostRouter::default(),
    })
}

fn continue_pending_sessions(http: Http) {
    let Some(path) = electron_ui_state_path() else {
        return;
    };
    let Ok(text) = std::fs::read_to_string(&path) else {
        return;
    };
    let Ok(mut state) = serde_json::from_str::<Value>(&text) else {
        return;
    };
    let Some(pending) = state.get("pendingSessionContinue").cloned() else {
        return;
    };
    if let Some(obj) = state.as_object_mut() {
        obj.remove("pendingSessionContinue");
    }
    let _ = write_json_atomic(&path, &state);
    let Some(obj) = pending.as_object() else {
        return;
    };
    let Some(ids) = obj.get("sessionIds").and_then(Value::as_array) else {
        return;
    };
    let Some(from_version) = obj.get("fromVersion").and_then(Value::as_str) else {
        return;
    };
    let Some(armed_at) = obj.get("armedAt").and_then(Value::as_f64) else {
        return;
    };
    if !armed_at.is_finite() || from_version == env!("CARGO_PKG_VERSION") {
        return;
    }
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as f64)
        .unwrap_or(0.0);
    let age = now_ms - armed_at;
    if !(0.0..=600_000.0).contains(&age) {
        return;
    }
    for id in ids
        .iter()
        .filter_map(Value::as_str)
        .filter(|s| !s.is_empty())
    {
        let _ = http.request_timeout(
            "POST",
            &format!("/api/v1/sessions/{}:continue", url_escape_segment(id)),
            Some(json!({})),
            15,
        );
    }
}
