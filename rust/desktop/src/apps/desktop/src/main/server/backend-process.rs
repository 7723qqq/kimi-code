//! Backend command dispatcher: the UI backend thread that executes UiCmd
//! against the daemon API (ported from the retired main/api/backend.ts into
//! apps/desktop/src/main/server/backend-process.ts).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;
use crate::api::*;
use crate::prelude::*;
use crate::prelude::*;
use crate::prelude::*;
use crate::conversation;
use crate::formatTokens;
use crate::i18n;
use crate::promptId;
use crate::prelude::*;
use crate::prelude::*;
use crate::prelude::*;
use portable_pty::{native_pty_system, CommandBuilder, MasterPty, PtySize};

pub fn backend_thread(cmd_rx: Receiver<UiCmd>, tx: Sender<BackendMsg>) {
    start_update_checks(tx.clone());
    let (http, mut child) = match external_server_connect() {
        Some(Ok(http)) => (http, None),
        Some(Err(e)) => {
            let _ = tx.send(BackendMsg::Failed(e));
            return;
        }
        None => match spawn_backend() {
            Ok((http, spawned)) => {
                let session_http = http.clone();
                std::thread::spawn(move || continue_pending_sessions(session_http));
                (http, Some(spawned))
            }
            Err(e) => {
                let _ = tx.send(BackendMsg::Failed(e));
                return;
            }
        },
    };
    let _ = tx.send(BackendMsg::Ready(http.addr.clone()));
    send_sessions(&http, &tx);
    if let Ok(meta) = http.request("GET", "/api/v1/meta", None) {
        let apps: Vec<String> = meta
            .get("open_in_apps")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(|s| s.to_string())
                    .collect()
            })
            .unwrap_or_default();
        let _ = tx.send(BackendMsg::OpenApps(apps));
        let _ = tx.send(BackendMsg::MetaInfo(meta));
    }
    if let Ok(data) = http.request("GET", "/api/v1/models", None) {
        let models: Vec<ModelInfo> = data
            .get("items")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|m| {
                        let id = pick_str(m, &["model", "id", "name"]);
                        if id.is_empty() {
                            return None;
                        }
                        let label = pick_str(m, &["display_name", "name", "model", "id"]);
                        let efforts = m
                            .get("support_efforts")
                            .and_then(Value::as_array)
                            .map(|a| {
                                a.iter()
                                    .filter_map(|e| e.as_str().map(|s| s.to_string()))
                                    .collect::<Vec<_>>()
                            })
                            .unwrap_or_default();
                        let default_effort = m
                            .get("default_effort")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        Some(ModelInfo {
                            provider: pick_str(m, &["provider"]),
                            id,
                            label,
                            efforts,
                            default_effort,
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        let _ = tx.send(BackendMsg::Models(models));
    }
    let mut current: Option<String> = None;
    let ws_generation = Arc::new(AtomicU64::new(0));
    let mut side_generations: std::collections::HashMap<String, Arc<AtomicU64>> =
        std::collections::HashMap::new();
    let super_generation = Arc::new(AtomicU64::new(0));
    let mut task_watches: std::collections::HashMap<(String, String, String), Arc<AtomicBool>> =
        std::collections::HashMap::new();
    let mut last_refresh = std::time::Instant::now();
    loop {
        if last_refresh.elapsed() >= Duration::from_secs(15) {
            send_sessions(&http, &tx);
            last_refresh = std::time::Instant::now();
        }
        let cmd = match cmd_rx.recv_timeout(Duration::from_secs(1)) {
            Ok(cmd) => cmd,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                if let Some(child) = child.as_mut() {
                    let _ = http.request("POST", "/api/v1/shutdown", Some(json!({})));
                    let _ = child.kill();
                }
                break;
            }
        };
        match cmd {
            UiCmd::OpenSession(id) => {
                task_watches.retain(|(sid, _, _), flag| {
                    if sid == &id {
                        true
                    } else {
                        flag.store(true, Ordering::SeqCst);
                        false
                    }
                });
                let _ = tx.send(BackendMsg::Status(tr_fmt_named(initial_locale(), "已打开会话 {id}", &[("id", (id).to_string())])));
                match fetch_turns_page(&http, &id) {
                    Ok(page) => {
                        current = Some(id.clone());
                        let _ = tx.send(BackendMsg::ReconcilePage(page));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(e));
                    }
                }
                fetch_queued(&http, &id, &tx);
                let agent_ids = discovered_agent_ids(&http, &id);
                let _ = tx.send(BackendMsg::Agents(agent_ids.clone()));
                spawn_ws_for_agent(&http, &ws_generation, &id, agent_ids, false, &tx);
            }
            UiCmd::OpenAgentView(id, agent_id) => {
                match fetch_turns_page_for(&http, &id, &agent_id) {
                    Ok(page) => {
                        let _ = tx.send(BackendMsg::AgentPage(agent_id, page));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Status(tr_fmt_named(initial_locale(), "加载 agent 记录失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::NewSessionIn(root, swarm, tower, worktree_req) => {
                match create_session(&http, &root, swarm, worktree_req.as_ref()) {
                    Ok(id) => {
                        current = Some(id.clone());
                        if tower {
                            let _ = http.request(
                                "POST",
                                &format!("/api/v1/sessions/{id}/profile"),
                                Some(json!({ "agent_config": { "tower_mode": true } })),
                            );
                        }
                        spawn_ws_for(&http, &ws_generation, &id, &tx);
                        let _ = tx.send(BackendMsg::Created(id));
                        let _ = tx.send(BackendMsg::Turns(vec![]));
                        send_sessions(&http, &tx);
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "建会话失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::NewSession(swarm, tower, worktree_req) => {
                match create_session(&http, "", swarm, worktree_req.as_ref()) {
                    Ok(id) => {
                        current = Some(id.clone());
                        if tower {
                            let _ = http.request(
                                "POST",
                                &format!("/api/v1/sessions/{id}/profile"),
                                Some(json!({ "agent_config": { "tower_mode": true } })),
                            );
                        }
                        spawn_ws_for(&http, &ws_generation, &id, &tx);
                        let _ = tx.send(BackendMsg::Created(id));
                        let _ = tx.send(BackendMsg::Turns(vec![]));
                        send_sessions(&http, &tx);
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "建会话失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::FetchGitBranches(root) => {
                let value = match resolve_workspace_id(&http, &root) {
                    Some(id) => req_or_error(
                        &http,
                        "GET",
                        &format!(
                            "/api/v1/workspaces/{}/git/branches",
                            url_escape_segment(&id)
                        ),
                    ),
                    None => json!({ "error": "workspace not found" }),
                };
                let _ = tx.send(BackendMsg::GitBranches(root, value));
            }
            UiCmd::SessionWorktreeAction(id, segment, body) => {
                match http.request(
                    "POST",
                    &format!("/api/v1/sessions/{id}/worktree:{segment}"),
                    Some(body),
                ) {
                    Ok(_) => {
                        send_sessions(&http, &tx);
                        let _ = tx.send(BackendMsg::WorktreeActionDone);
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::WorktreeActionDone);
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "工作树操作失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::PluginUpdatesCheck => {
                let value = req_or_error(&http, "GET", "/api/v1/plugins/updates");
                let _ = tx.send(BackendMsg::PluginUpdates(value));
            }
            UiCmd::PluginInfoFetch(id) => {
                let value = req_or_error(
                    &http,
                    "GET",
                    &format!("/api/v1/plugins/{}", url_escape_segment(&id)),
                );
                let _ = tx.send(BackendMsg::PluginInfo(value));
            }
            UiCmd::PluginMarketFetch(source) => {
                let url = match &source {
                    Some(s) if !s.is_empty() => {
                        format!("/api/v1/plugins/marketplace?source={}", url_escape_segment(s))
                    }
                    _ => "/api/v1/plugins/marketplace".to_string(),
                };
                let value = req_or_error(&http, "GET", &url);
                let _ = tx.send(BackendMsg::PluginMarketplace(value));
            }
            UiCmd::WorktreeBatchRemove(paths, delete_branch) => {
                let total = paths.len();
                let mut failures: Vec<(String, String)> = Vec::new();
                for path in &paths {
                    let mut body = json!({ "path": path });
                    if delete_branch {
                        body["delete_branch"] = Value::Bool(true);
                    }
                    if total > 1 {
                        body["batch_count"] = json!(total);
                    }
                    if let Err(e) = http.request("POST", "/api/v1/worktrees:remove", Some(body)) {
                        failures.push((path.clone(), e));
                    }
                }
                let list = req_or_error(&http, "GET", "/api/v1/worktrees");
                let _ = tx.send(BackendMsg::WorktreeBatchResult(failures, list));
            }
            UiCmd::OpenBrowserUrl(url) => {
                let _ = tx.send(BackendMsg::OpenBrowserUrl(url));
            }
            UiCmd::PickFiles => {
                #[cfg(windows)]
                {
                    let pick_title = t(initial_locale(), "dialog.pickFiles.title").replace('\'', "''");
                    let script = format!("Add-Type -AssemblyName System.Windows.Forms\n$d = New-Object System.Windows.Forms.OpenFileDialog\n$d.Multiselect = $true\n$d.Title = '{pick_title}'\nif ($d.ShowDialog() -eq 'OK') {{ $d.FileNames | ForEach-Object {{ Write-Output $_ }} }}");
                    let mut cmd = Command::new("powershell");
                    cmd.args(["-NoProfile", "-STA", "-Command", &script]);
                    #[cfg(windows)]
                    {
                        use std::os::windows::process::CommandExt;
                        cmd.creation_flags(0x0800_0000);
                    }
                    match cmd.output() {
                        Ok(out) => {
                            let text = String::from_utf8_lossy(&out.stdout);
                            let paths: Vec<String> = text
                                .lines()
                                .map(|l| l.trim().to_string())
                                .filter(|l| !l.is_empty())
                                .collect();
                            if !paths.is_empty() {
                                let _ = tx.send(BackendMsg::FilesPickedCount(paths.len()));
                                for path in paths {
                                    if std::path::Path::new(&path).is_dir() {
                                        let _ = tx.send(BackendMsg::FolderDropped(path));
                                    } else {
                                        match upload_file(&http, &path) {
                                            Ok(file) => {
                                                let _ = tx.send(BackendMsg::Uploaded(file));
                                            }
                                            Err(e) => {
                                                let _ = tx.send(BackendMsg::UploadFailed(e));
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        Err(e) => {
                            let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "打开文件选择器失败: {e}", &[("e", (e).to_string())])));
                        }
                    }
                }
                #[cfg(not(windows))]
                {
                    let _ = tx.send(BackendMsg::Status(tr_text(initial_locale(), "文件选择器仅支持 Windows")));
                }
            }
            UiCmd::FetchUserInfo => {
                let (info, revoked, status, error_code) =
                    match http.request_detailed_retry("GET", "/api/v1/oauth/userinfo", None) {
                        Ok(data) => {
                            let code = data
                                .get("errorCode")
                                .or_else(|| data.get("error_code"))
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string();
                            let revoked = managed_ws_is_revoked(&code)
                                || data
                                    .get("message")
                                    .and_then(Value::as_str)
                                    .unwrap_or("")
                                    .contains("REASON_BUSINESS_MEMBER");
                            let status = data.get("status").and_then(Value::as_i64);
                            let info = if data.get("kind").and_then(Value::as_str)
                                == Some("error")
                            {
                                None
                            } else {
                                Some(data)
                            };
                            (info, revoked, status, code)
                        }
                        Err((code, msg, _details)) => {
                            let revoked = managed_ws_is_revoked(&msg)
                                || msg.contains("REASON_BUSINESS_MEMBER_REMOVED")
                                || msg.contains("REASON_BUSINESS_MEMBER_DISABLED");
                            let status = if code > 0 && code < 600 {
                                Some(code)
                            } else {
                                None
                            };
                            (None, revoked, status, String::new())
                        }
                    };
                let _ = tx.send(BackendMsg::UserInfoReady(
                    info,
                    revoked,
                    status,
                    error_code,
                ));
            }
            UiCmd::FetchManagedWorkspaces => {
                let (rows, error, revoked) =
                    match http.request_detailed_retry("GET", "/api/v1/oauth/workspaces", None) {
                        Ok(data) => {
                            let code = data
                                .get("error_code")
                                .or_else(|| data.get("errorCode"))
                                .and_then(Value::as_str)
                                .unwrap_or("");
                            let revoked = managed_ws_is_revoked(code);
                            let (rows, error) = parse_managed_workspaces(&data);
                            (rows, error, revoked)
                        }
                        Err((_code, msg, _details)) => {
                            let revoked = managed_ws_is_revoked(&msg)
                                || msg.contains("REASON_BUSINESS_MEMBER");
                            (Vec::new(), Some(msg), revoked)
                        }
                    };
                let _ = tx.send(BackendMsg::ManagedWorkspacesReady(rows, error, revoked));
            }
            UiCmd::SwitchManagedWorkspace(target) => {
                let switching_key = managed_ws_target_key(&target);
                let body = json!({ "target": target });
                match http.request_detailed_retry(
                    "POST",
                    "/api/v1/oauth/workspaces/switch",
                    Some(body),
                ) {
                    Ok(data) => {
                        if data.get("kind").and_then(Value::as_str) == Some("error") {
                            let code = data
                                .get("error_code")
                                .or_else(|| data.get("errorCode"))
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string();
                            let msg = data
                                .get("message")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string();
                            let st = data.get("status").and_then(Value::as_i64);
                            let _ = tx.send(BackendMsg::ManagedWorkspaceSwitchFailed(
                                Some(code),
                                Some(msg),
                                st,
                            ));
                        } else {
                            let warning = data
                                .get("warning")
                                .and_then(Value::as_str)
                                .map(|s| s.to_string());
                            let echoed = data
                                .get("target")
                                .cloned()
                                .unwrap_or_else(|| json!({ "kind": "personal" }));
                            let _ = tx.send(BackendMsg::ManagedWorkspaceSwitched(
                                switching_key,
                                warning,
                                echoed,
                            ));
                            send_sessions(&http, &tx);
                        }
                    }
                    Err((code, msg, _details)) => {
                        let st = if code > 0 && code < 600 { Some(code) } else { None };
                        let _ = tx.send(BackendMsg::ManagedWorkspaceSwitchFailed(
                            None,
                            Some(msg),
                            st,
                        ));
                    }
                }
            }
            UiCmd::GoalControl(id, action, objective) => {
                let mut agent_config = json!({ "goal_control": action });
                if let Some(obj) = objective {
                    agent_config["goal_objective"] = Value::String(obj);
                }
                match http.request(
                    "POST",
                    &format!("/api/v1/sessions/{id}/profile"),
                    Some(json!({ "agent_config": agent_config })),
                ) {
                    Ok(_) => {
                        let _ = tx.send(BackendMsg::Status("已更新目标".into()));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(e));
                    }
                }
            }
            UiCmd::PluginMcpToggle(id, server_name, enabled) => {
                let verb = if enabled { "enable" } else { "disable" };
                match http.request(
                    "POST",
                    &format!(
                        "/api/v1/plugins/{}/mcp-servers/{}:{verb}",
                        url_escape_segment(&id),
                        url_escape_segment(&server_name)
                    ),
                    Some(json!({})),
                ) {
                    Ok(_) => {
                        let info = req_or_error(
                            &http,
                            "GET",
                            &format!("/api/v1/plugins/{}", url_escape_segment(&id)),
                        );
                        let _ = tx.send(BackendMsg::PluginInfo(info));
                        let _ = tx.send(BackendMsg::Status("已更新插件 MCP 服务器状态".into()));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::PluginInfo(json!({ "error": e })));
                    }
                }
            }
            UiCmd::ClientConfigFetch(name) => {
                let config = match http.request(
                    "GET",
                    &format!("/api/v1/client-configs/{}", url_escape_segment(&name)),
                    None,
                ) {
                    Ok(data) => data.get("config").cloned().unwrap_or(Value::Null),
                    Err(_) => Value::Null,
                };
                let _ = tx.send(BackendMsg::ClientConfig(name, config));
            }
            UiCmd::UiPrefRefresh {
                legacy,
                imported,
                client_id,
            } => {
                let outcome = ui_pref_fetch_snapshot(&http, &legacy, imported, &client_id);
                let _ = tx.send(BackendMsg::UiPrefLoaded(outcome));
            }
            UiCmd::UiPrefFlush { ops, client_id } => {
                let result = http.request_detailed(
                    "PATCH",
                    "/api/v1/ui-preferences",
                    Some(json!({ "ops": ops, "client_id": client_id })),
                );
                let _ = tx.send(BackendMsg::UiPrefPatchDone(ops, result));
            }
            UiCmd::ConfigModelsFetch => {
                let value = req_or_error(&http, "GET", "/api/v1/config");
                let _ = tx.send(BackendMsg::ConfigModels(value));
            }
            UiCmd::WorktreeLookup(path) => {
                let value = match http.request(
                    "POST",
                    "/api/v1/worktrees:lookup",
                    Some(json!({ "path": path })),
                ) {
                    Ok(data) => data,
                    Err(e) => json!({ "error": e }),
                };
                let _ = tx.send(BackendMsg::WorktreeLookup(path, value));
            }
            UiCmd::NewSessionWithText(text, attachments, skills, swarm, tower, worktree_req) => match create_session(&http, "", swarm, worktree_req.as_ref()) {
                Ok(id) => {
                    current = Some(id.clone());
                    if tower {
                        let _ = http.request(
                            "POST",
                            &format!("/api/v1/sessions/{id}/profile"),
                            Some(json!({ "agent_config": { "tower_mode": true } })),
                        );
                    }
                    spawn_ws_for(&http, &ws_generation, &id, &tx);
                    let _ = tx.send(BackendMsg::Created(id.clone()));
                    send_sessions(&http, &tx);
                    submit_prompt(&http, &id, &text, &attachments, &skills, swarm, tower, &tx, 1, None);
                    let _ = http.request(
                        "POST",
                        &format!("/api/v1/sessions/{id}/title/generate"),
                        Some(json!({})),
                    );
                    send_sessions(&http, &tx);
                }
                Err(e) => {
                    let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "建会话失败: {e}", &[("e", (e).to_string())])));
                }
            },
            UiCmd::NewSessionWithSkill(name, path, args, swarm, tower, worktree_req) => match create_session(&http, "", swarm, worktree_req.as_ref()) {
                Ok(id) => {
                    current = Some(id.clone());
                    if tower {
                        let _ = http.request(
                            "POST",
                            &format!("/api/v1/sessions/{id}/profile"),
                            Some(json!({ "agent_config": { "tower_mode": true } })),
                        );
                    }
                    spawn_ws_for(&http, &ws_generation, &id, &tx);
                    let _ = tx.send(BackendMsg::Created(id.clone()));
                    send_sessions(&http, &tx);
                    let mut body = json!({ "prompt_id": promptId::newPromptId() });
                    if !path.is_empty() {
                        body["path"] = Value::String(path);
                    }
                    if let Some(a) = args {
                        let a = resolve_session_references_http(&http, &a);
                        if !a.is_empty() {
                            body["args"] = Value::String(a);
                        }
                    }
                    match http.request(
                        "POST",
                        &format!("/api/v1/sessions/{id}/skills/{}:activate", url_escape_segment(&name)),
                        Some(body),
                    ) {
                        Ok(_) => {
                            let _ = tx.send(BackendMsg::Status("技能已激活".into()));
                            if let Ok(page) = fetch_turns_page(&http, &id) {
                                let _ = tx.send(BackendMsg::ReconcilePage(page));
                            }
                        }
                        Err(e) => {
                            let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "技能激活失败: {e}", &[("e", (e).to_string())])));
                        }
                    }
                    send_sessions(&http, &tx);
                }
                Err(e) => {
                    let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "建会话失败: {e}", &[("e", (e).to_string())])));
                }
            },
            UiCmd::SendPrompt(id, text, attachments, skills, swarm, tower) => {
                submit_prompt(&http, &id, &text, &attachments, &skills, swarm, tower, &tx, 1, None);
            }
            UiCmd::FlushLocalQueued(entry_id, id, text, attachments, skills, swarm, tower) => {
                submit_prompt_for_queue_flush(
                    &http, &id, &text, &attachments, &skills, swarm, tower, &tx, &entry_id,
                );
            }
            UiCmd::SteerQueued(id, prompt_ids) => {
                match http.request(
                    "POST",
                    &format!("/api/v1/sessions/{id}/prompts:steer"),
                    Some(json!({ "prompt_ids": prompt_ids.clone() })),
                ) {
                    Ok(data) => {
                        let listed = data
                            .get("prompt_ids")
                            .and_then(Value::as_array)
                            .map(|ids| {
                                prompt_ids.iter().all(|pid| {
                                    ids.iter().any(|v| v.as_str() == Some(pid.as_str()))
                                })
                            })
                            .unwrap_or(true);
                        let steered = data.get("steered").and_then(Value::as_bool).unwrap_or(false)
                            && listed;
                        let _ = tx.send(BackendMsg::Status(
                            if steered { "已转向当前回合" } else { "转向被拒绝" }.into(),
                        ));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Status(tr_fmt_named(initial_locale(), "转向失败: {e}", &[("e", (e).to_string())])));
                    }
                }
                fetch_queued(&http, &id, &tx);
            }
            UiCmd::AbortQueued(id, prompt_id) => {
                match http.request_allow(
                    "POST",
                    &format!("/api/v1/sessions/{id}/prompts/{prompt_id}:abort"),
                    None,
                    40903,
                ) {
                    Ok(data) => {
                        let aborted = data.get("aborted").and_then(Value::as_bool).unwrap_or(false);
                        let _ = tx.send(BackendMsg::Status(
                            if aborted {
                                "已取消排队任务".into()
                            } else {
                                "取消失败：任务可能已开始执行".into()
                            },
                        ));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Status(tr_fmt_named(initial_locale(), "取消失败: {e}", &[("e", (e).to_string())])));
                    }
                }
                fetch_queued(&http, &id, &tx);
            }
            UiCmd::SteerNow(id, text, attachments, skills, swarm, tower) => {
                let prompt_id = promptId::newPromptId();
                let resolved_text = resolve_session_references_http(&http, &text);
                let mut body = json!({
                    "prompt_id": prompt_id.clone(),
                    "content": prompt_content_parts(&resolved_text, &attachments),
                });
                if !skills.is_empty() {
                    body["skills"] = skills_json(&skills);
                }
                if swarm {
                    body["swarm_mode"] = Value::Bool(true);
                }
                if tower {
                    body["tower_mode"] = Value::Bool(true);
                }
                let path = format!("/api/v1/sessions/{id}/steer");
                match crate::packages::app_client::src::client::submit_retry::submit_with_network_retry(|| http.request("POST", &path, Some(body.clone())).map_err(|message| crate::packages::app_client::src::client::submit_retry::SubmitError { is_network: true, message }), |_| {}) {
                    Ok(data) => {
                        if prompt_submit_failed(&data) {
                            let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "发送失败: prompt {pid} failed before its turn started", &[("pid", prompt_id.clone())])));
                        } else if data.get("status").and_then(Value::as_str) == Some("queued") {
                            match http.request(
                                "POST",
                                &format!("/api/v1/sessions/{id}/prompts:steer"),
                                Some(json!({ "prompt_ids": [prompt_id.clone()] })),
                            ) {
                                Ok(steer) => {
                                    let listed = steer
                                        .get("prompt_ids")
                                        .and_then(Value::as_array)
                                        .map(|ids| {
                                            ids.iter()
                                                .any(|v| v.as_str() == Some(prompt_id.as_str()))
                                        })
                                        .unwrap_or(true);
                                    let steered = steer
                                        .get("steered")
                                        .and_then(Value::as_bool)
                                        .unwrap_or(false)
                                        && listed;
                                    let _ = tx.send(BackendMsg::Status(
                                        if steered {
                                            "已转向当前回合".into()
                                        } else {
                                            "已排队".into()
                                        },
                                    ));
                                }
                                Err(e) => {
                                    if e.contains("api code 40402") {
                                        let _ = tx.send(BackendMsg::Status("已排队".into()));
                                    } else {
                                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "转向失败: {e}", &[("e", e.clone())])));
                                    }
                                }
                            }
                            fetch_queued(&http, &id, &tx);
                        } else {
                            let _ = tx.send(BackendMsg::Status("已转向当前回合".into()));
                            fetch_queued(&http, &id, &tx);
                        }
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "转向失败: {e}", &[("e", e.message)])));
                    }
                }
            }
            UiCmd::AbortPrompt(id, prompt_id) => {
                if prompt_id.is_empty() {
                    match http.request(
                        "POST",
                        &format!("/api/v1/sessions/{id}:cancel"),
                        Some(json!({})),
                    ) {
                        Ok(data) => {
                            if data.get("cancelled").and_then(Value::as_bool).unwrap_or(false) {
                                let _ = tx.send(BackendMsg::Status("正在停止…".into()));
                            }
                        }
                        Err(e) => {
                            let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "停止失败: {e}", &[("e", (e).to_string())])));
                        }
                    }
                } else {
                    match http.request_allow(
                        "POST",
                        &format!("/api/v1/sessions/{id}/prompts/{prompt_id}:abort"),
                        None,
                        40903,
                    ) {
                        Ok(data) => {
                            if data.get("aborted").and_then(Value::as_bool).unwrap_or(false) {
                                let _ = tx.send(BackendMsg::Status("已中止当前提示词".into()));
                            }
                            fetch_queued(&http, &id, &tx);
                        }
                        Err(e) => {
                            if !e.contains("api code 40402") {
                                let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "停止失败: {e}", &[("e", (e).to_string())])));
                            }
                            fetch_queued(&http, &id, &tx);
                        }
                    }
                }
            }
            UiCmd::UndoTurn(id, turn_id, opener_text, attachments) => {
                let retry_turn_id = turn_id.clone();
                let retry_opener = opener_text.clone();
                let retry_attachments = attachments.clone();
                match http.request_detailed_retry(
                    "POST",
                    &format!("/api/v1/sessions/{id}:undo"),
                    Some(json!({ "turn_id": turn_id, "agent_id": "main" })),
                ) {
                    Ok(_) => {
                        let _ = tx.send(BackendMsg::Undone(opener_text, attachments));
                        if let Ok(page) = fetch_turns_page(&http, &id) {
                            let _ = tx.send(BackendMsg::ReconcilePage(page));
                        }
                    }
                    Err((code, msg, details)) => {
                        if code == SESSION_OCCUPIED_CODE {
                            let _ = tx.send(BackendMsg::OccupiedBlocked(OccupiedPending {
                                session_id: id.clone(),
                                holder_display: occupied_holder_display(&details),
                                stage: 1,
                                retry: OccupiedRetry::Undo {
                                    id,
                                    turn_id: retry_turn_id,
                                    opener_text: retry_opener,
                                    attachments: retry_attachments,
                                },
                            }));
                        } else {
                            let e = detailed_error_string(code, &msg);
                            let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "撤销失败: {e}", &[("e", (e).to_string())])));
                        }
                    }
                }
            }
            UiCmd::UploadFile(path) => {
                if std::path::Path::new(&path).is_dir() {
                    let _ = tx.send(BackendMsg::FolderDropped(path));
                } else {
                    match upload_file(&http, &path) {
                        Ok(file) => {
                            let _ = tx.send(BackendMsg::Uploaded(file));
                        }
                        Err(e) => {
                            let _ = tx.send(BackendMsg::UploadFailed(e));
                        }
                    }
                }
            }
            UiCmd::SideChatOpen(id) => {
                match http.request(
                    "POST",
                    &format!("/api/v1/sessions/{id}:btw"),
                    Some(json!({})),
                ) {
                    Ok(data) => {
                        let agent_id = data
                            .get("agent_id")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        if agent_id.is_empty() {
                            let _ = tx.send(BackendMsg::SideFailed(
                                "打开侧边聊天失败: 未返回 agent_id".into(),
                            ));
                        } else {
                            let agent_gen = side_generations
                                .entry(agent_id.clone())
                                .or_insert_with(|| Arc::new(AtomicU64::new(0)))
                                .clone();
                            spawn_ws_for_agent(
                                &http,
                                &agent_gen,
                                &id,
                                vec![agent_id.clone()],
                                true,
                                &tx,
                            );
                            let _ = tx.send(BackendMsg::SideOpened(agent_id.clone()));
                            if let Ok(page) = fetch_turns_page_for(&http, &id, &agent_id) {
                                let _ = tx.send(BackendMsg::SidePage(page));
                            }
                        }
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::SideFailed(format!(
                            "打开侧边聊天失败: {e}"
                        )));
                    }
                }
            }
            UiCmd::SideChatSend(id, agent_id, text, attachments, skills, model, thinking, perm, plan, swarm) => {
                submit_side_prompt(
                    &http, &id, &agent_id, &text, &attachments, &skills, &model, &thinking, &perm,
                    plan, swarm, &tx,
                );
            }
            UiCmd::SideChatCancel(id, agent_id) => {
                match http.request(
                    "POST",
                    &format!("/api/v1/sessions/{id}:cancel"),
                    Some(json!({ "agent_id": agent_id })),
                ) {
                    Ok(_) => {
                        let _ = tx.send(BackendMsg::Status("已中断侧边生成".into()));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "中断失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::SideChatRefresh(id, agent_id) => {
                if let Ok(page) = fetch_turns_page_for(&http, &id, &agent_id) {
                    let _ = tx.send(BackendMsg::SidePage(page));
                }
            }
            UiCmd::MentionSuggest(root, query, gen) => {
                let results = match http.request(
                    "POST",
                    "/api/v1/fs:suggest",
                    Some(json!({ "roots": [root.clone()], "query": query, "limit": 20 })),
                ) {
                    Ok(data) => data
                        .get("items")
                        .and_then(Value::as_array)
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|h| h.get("path").and_then(Value::as_str).map(|s| s.to_string()))
                                .collect()
                        })
                        .unwrap_or_default(),
                    Err(_) => local_file_suggest(&root, &query),
                };
                let _ = tx.send(BackendMsg::MentionResults(gen, results));
            }
            UiCmd::SideChatClose(id, agent_id) => {
                match http.request_allow(
                    "POST",
                    &format!("/api/v1/sessions/{id}/agents/{agent_id}:close"),
                    Some(json!({})),
                    40401,
                ) {
                    Ok(_) => {
                        if let Some(gen) = side_generations.get(&agent_id) {
                            gen.fetch_add(1, Ordering::SeqCst);
                        }
                        let _ = tx.send(BackendMsg::SideClosed(agent_id.clone()));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "关闭侧边 agent 失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::FetchWarnings(id) => {
                match http.request("GET", &format!("/api/v1/sessions/{id}/warnings"), None) {
                    Ok(data) => {
                        let warnings = data
                            .get("warnings")
                            .and_then(Value::as_array)
                            .map(|arr| {
                                arr.iter()
                                    .map(|w| match w {
                                        Value::String(s) => s.clone(),
                                        other => {
                                            let msg = other
                                                .get("message")
                                                .or_else(|| other.get("title"))
                                                .or_else(|| other.get("kind"))
                                                .and_then(Value::as_str)
                                                .unwrap_or("");
                                            msg.to_string()
                                        }
                                    })
                                    .filter(|s| !s.is_empty())
                                    .collect()
                            })
                            .unwrap_or_default();
                        let _ = tx.send(BackendMsg::Warnings(warnings));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Status(tr_fmt_named(initial_locale(), "警告加载失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::RefreshOperations(id) => {
                match fetch_operation_rows(&http, &id) {
                    Ok(rows) => {
                        let _ = tx.send(BackendMsg::Operations(rows));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Status(tr_fmt_named(initial_locale(), "操作记录加载失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::OperationUndo(id) => {
                match http.request(
                    "POST",
                    &format!("/api/v1/sessions/{id}/operations:undo"),
                    Some(json!({})),
                ) {
                    Ok(data) => {
                        if let Some(op) = data.get("operation") {
                            let description = op.get("description").and_then(Value::as_str).unwrap_or("");
                            let op_id = op.get("id").and_then(Value::as_str).unwrap_or("");
                            if !op_id.is_empty() {
                                let _ = tx.send(BackendMsg::Status(t(initial_locale(), "commands.operation.done").replace("{description}", description).replace("{id}", op_id)));
                            }
                        }
                        if let Ok(rows) = fetch_operation_rows(&http, &id) {
                            let _ = tx.send(BackendMsg::Operations(rows));
                        }
                        if let Ok(page) = fetch_turns_page(&http, &id) {
                            let _ = tx.send(BackendMsg::ReconcilePage(page));
                        }
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Status(t(initial_locale(), "commands.operation.failed").replace("{message}", &e)));
                    }
                }
            }
            UiCmd::OperationRedo(id) => {
                match http.request(
                    "POST",
                    &format!("/api/v1/sessions/{id}/operations:redo"),
                    Some(json!({})),
                ) {
                    Ok(data) => {
                        if let Some(op) = data.get("operation") {
                            let description = op.get("description").and_then(Value::as_str).unwrap_or("");
                            let op_id = op.get("id").and_then(Value::as_str).unwrap_or("");
                            if !op_id.is_empty() {
                                let _ = tx.send(BackendMsg::Status(t(initial_locale(), "commands.operation.done").replace("{description}", description).replace("{id}", op_id)));
                            }
                        }
                        if let Ok(rows) = fetch_operation_rows(&http, &id) {
                            let _ = tx.send(BackendMsg::Operations(rows));
                        }
                        if let Ok(page) = fetch_turns_page(&http, &id) {
                            let _ = tx.send(BackendMsg::ReconcilePage(page));
                        }
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Status(t(initial_locale(), "commands.operation.failed").replace("{message}", &e)));
                    }
                }
            }
            UiCmd::PredictNext(id, expected_turn_id) => {
                let prediction_id = promptId::newPromptId();
                let prediction = match http.request(
                    "POST",
                    &format!("/api/v1/sessions/{id}:predict-prompt"),
                    Some(json!({
                        "prediction_id": prediction_id,
                        "expected_turn_id": expected_turn_id,
                    })),
                ) {
                    Ok(data) => data
                        .get("prediction")
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                        .map(|s| s.to_string()),
                    Err(_) => None,
                };
                let _ = tx.send(BackendMsg::PredictionReady(
                    prediction,
                    prediction_id,
                    id.clone(),
                ));
            }
            UiCmd::TakeoverSession(id) => {
                match http.request(
                    "POST",
                    &format!("/api/v1/sessions/{id}:takeover"),
                    Some(json!({})),
                ) {
                    Ok(_) => {
                        let _ = tx.send(BackendMsg::Status("已接管会话锁".into()));
                        if let Ok(page) = fetch_turns_page(&http, &id) {
                            let _ = tx.send(BackendMsg::ReconcilePage(page));
                        }
                        fetch_queued(&http, &id, &tx);
                        spawn_ws_for(&http, &ws_generation, &id, &tx);
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "接管失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::OccupiedConfirm(retry, takeover) => {
                let session_id = match &retry {
                    OccupiedRetry::Prompt { id, .. } => id.clone(),
                    OccupiedRetry::Compact { id, .. } => id.clone(),
                    OccupiedRetry::Undo { id, .. } => id.clone(),
                    OccupiedRetry::ActivateSkill { id, .. } => id.clone(),
                };
                let mut takeover_failed = false;
                if takeover {
                    match http.request(
                        "POST",
                        &format!("/api/v1/sessions/{session_id}:takeover"),
                        Some(json!({})),
                    ) {
                        Ok(_) => {
                            let _ = tx.send(BackendMsg::Status("已接管会话锁".into()));
                        }
                        Err(e) => {
                            takeover_failed = true;
                            let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "接管失败: {e}", &[("e", (e).to_string())])));
                        }
                    }
                }
                if !takeover_failed {
                    match retry {
                        OccupiedRetry::Prompt {
                            id,
                            prompt_id,
                            text,
                            attachments,
                            skills,
                            swarm,
                            tower,
                        } => {
                            submit_prompt(
                                &http,
                                &id,
                                &text,
                                &attachments,
                                &skills,
                                swarm,
                                tower,
                                &tx,
                                2,
                                Some(prompt_id),
                            );
                        }
                        OccupiedRetry::Compact { id, instruction } => {
                            let retry_instruction = instruction.clone();
                            let body = if instruction.trim().is_empty() {
                                json!({})
                            } else {
                                json!({ "instruction": instruction })
                            };
                            let path = format!("/api/v1/sessions/{id}:compact");
                            match http.request_detailed_retry("POST", &path, Some(body)) {
                                Ok(_) => {
                                    let _ = tx.send(BackendMsg::Status("压缩已提交…".into()));
                                    if let Ok(page) = fetch_turns_page(&http, &id) {
                                        let _ = tx.send(BackendMsg::ReconcilePage(page));
                                    }
                                }
                                Err((code, msg, details)) => {
                                    if code == SESSION_OCCUPIED_CODE {
                                        let _ = tx.send(BackendMsg::OccupiedBlocked(OccupiedPending {
                                            session_id: id.clone(),
                                            holder_display: occupied_holder_display(&details),
                                            stage: 2,
                                            retry: OccupiedRetry::Compact {
                                                id,
                                                instruction: retry_instruction,
                                            },
                                        }));
                                    } else {
                                        let e = detailed_error_string(code, &msg);
                                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "压缩失败: {e}", &[("e", (e).to_string())])));
                                    }
                                }
                            }
                        }
                        OccupiedRetry::Undo {
                            id,
                            turn_id,
                            opener_text,
                            attachments,
                        } => {
                            let retry_turn_id = turn_id.clone();
                            let retry_opener = opener_text.clone();
                            let retry_attachments = attachments.clone();
                            match http.request_detailed_retry(
                                "POST",
                                &format!("/api/v1/sessions/{id}:undo"),
                                Some(json!({ "turn_id": turn_id, "agent_id": "main" })),
                            ) {
                                Ok(_) => {
                                    let _ = tx.send(BackendMsg::Undone(opener_text, attachments));
                                    if let Ok(page) = fetch_turns_page(&http, &id) {
                                        let _ = tx.send(BackendMsg::ReconcilePage(page));
                                    }
                                }
                                Err((code, msg, details)) => {
                                    if code == SESSION_OCCUPIED_CODE {
                                        let _ = tx.send(BackendMsg::OccupiedBlocked(OccupiedPending {
                                            session_id: id.clone(),
                                            holder_display: occupied_holder_display(&details),
                                            stage: 2,
                                            retry: OccupiedRetry::Undo {
                                                id,
                                                turn_id: retry_turn_id,
                                                opener_text: retry_opener,
                                                attachments: retry_attachments,
                                            },
                                        }));
                                    } else {
                                        let e = detailed_error_string(code, &msg);
                                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "撤销失败: {e}", &[("e", (e).to_string())])));
                                    }
                                }
                            }
                        }
                        OccupiedRetry::ActivateSkill {
                            id,
                            name,
                            path,
                            args,
                        } => {
                            let retry_path = path.clone();
                            let retry_args = args.clone();
                            let mut body = json!({ "prompt_id": promptId::newPromptId() });
                            if !path.is_empty() {
                                body["path"] = Value::String(path);
                            }
                            if let Some(args) = args {
                                let args = resolve_session_references_http(&http, &args);
                                if !args.is_empty() {
                                    body["args"] = Value::String(args);
                                }
                            }
                            match http.request_detailed_retry(
                                "POST",
                                &format!("/api/v1/sessions/{id}/skills/{}:activate", url_escape_segment(&name)),
                                Some(body),
                            ) {
                                Ok(_) => {
                                    let _ = tx.send(BackendMsg::Status("技能已激活".into()));
                                    if let Ok(page) = fetch_turns_page(&http, &id) {
                                        let _ = tx.send(BackendMsg::ReconcilePage(page));
                                    }
                                }
                                Err((code, msg, details)) => {
                                    if code == SESSION_OCCUPIED_CODE {
                                        let _ = tx.send(BackendMsg::OccupiedBlocked(OccupiedPending {
                                            session_id: id.clone(),
                                            holder_display: occupied_holder_display(&details),
                                            stage: 2,
                                            retry: OccupiedRetry::ActivateSkill {
                                                id,
                                                name,
                                                path: retry_path,
                                                args: retry_args,
                                            },
                                        }));
                                    } else {
                                        let e = detailed_error_string(code, &msg);
                                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "技能激活失败: {e}", &[("e", (e).to_string())])));
                                    }
                                }
                            }
                        }
                    }
                }
            }
            UiCmd::SetGoal(id, objective) => {
                match http.request(
                    "PATCH",
                    &format!("/api/v1/sessions/{id}/goal"),
                    Some(json!({ "objective": objective })),
                ) {
                    Ok(_) => {
                        let _ = tx.send(BackendMsg::Status("目标已设定".into()));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(format!("设定目标失败: {e}")));
                    }
                }
            }
            UiCmd::SetPlanMode(id, enabled) => {
                match http.request(
                    "POST",
                    &format!("/api/v1/sessions/{id}/profile"),
                    Some(json!({ "agent_config": { "plan_mode": enabled } })),
                ) {
                    Ok(_) => {
                        let _ = tx.send(BackendMsg::Status(
                            if enabled { "已进入计划模式" } else { "已退出计划模式" }.into(),
                        ));
                        send_sessions(&http, &tx);
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "计划模式切换失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::ExportZip(id) => {
                let body = json!({ "web_log": "", "web_log_bytes": 0, "web_log_entries": 0, "desktop": true });
                let export_result = http.request_bytes_post_timeout(&format!("/api/v1/sessions/{id}/export"), Some(&body), 300);
                let export_result = match export_result {
                    Err(e) if e.contains("api code 40001") => http.request_bytes_post_timeout(
                        &format!("/api/v1/sessions/{id}/export"),
                        Some(&json!({ "web_log": "" })),
                        300,
                    ),
                    other => other,
                };
                match export_result {
                    Ok(bytes) => {
                        let dir = Path::new(&workspace_root()).join("exports");
                        let dest = dir.join(format!("kimi-session-{id}.zip"));
                        match std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(&dest, &bytes)) {
                            Ok(_) => {
                                let _ = tx.send(BackendMsg::Status(t(initial_locale(), "commands.export.done").to_string()));
                            }
                            Err(e) => {
                                let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "导出写入失败: {e}", &[("e", (e).to_string())])));
                            }
                        }
                    }
                    Err(e) => {
                        if e.contains("41301") {
                            let _ = tx.send(BackendMsg::Status(t(initial_locale(), "commands.export.tooLarge").replace("{sessionId}", &id)));
                        } else {
                            let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "导出失败: {e}", &[("e", (e).to_string())])));
                        }
                    }
                }
            }
            UiCmd::ExportSession(id) => {
                match http.request(
                    "POST",
                    &format!("/api/v1/sessions/{id}/export-md"),
                    Some(json!({})),
                ) {
                    Ok(data) => {
                        let markdown = data
                            .get("markdown")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        let filename = data
                            .get("filename")
                            .and_then(Value::as_str)
                            .unwrap_or("session.md")
                            .to_string();
                        let safe_name: String = filename
                            .chars()
                            .map(|c| if c == '/' || c == '\\' { '_' } else { c })
                            .collect();
                        let dir = Path::new(&workspace_root()).join("exports");
                        match std::fs::create_dir_all(&dir)
                            .and_then(|_| std::fs::write(dir.join(&safe_name), markdown))
                        {
                            Ok(_) => {
                                let _ = tx.send(BackendMsg::Status(t(initial_locale(), "commands.exportMd.done").replace("{filename}", &filename)));
                            }
                            Err(e) => {
                                let _ = tx.send(BackendMsg::Status(t(initial_locale(), "commands.exportMd.failed").replace("{message}", &e.to_string())));
                            }
                        }
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Status(t(initial_locale(), "commands.exportMd.failed").replace("{message}", &e)));
                    }
                }
            }
            UiCmd::CronRefresh(id) => {
                match fetch_cron_rows(&http, &id) {
                    Ok(rows) => {
                        let _ = tx.send(BackendMsg::CronTasks(rows));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Status(tr_fmt_named(initial_locale(), "定时任务加载失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::CronAdd(id, cron, prompt) => {
                match http.request(
                    "POST",
                    &format!("/api/v1/sessions/{id}/cron"),
                    Some(json!({ "cron": cron, "prompt": prompt, "recurring": true })),
                ) {
                    Ok(_) => {
                        let _ = tx.send(BackendMsg::Status("定时任务已添加".into()));
                        if let Ok(rows) = fetch_cron_rows(&http, &id) {
                            let _ = tx.send(BackendMsg::CronTasks(rows));
                        }
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "添加定时任务失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::CronRemove(id, task_id) => {
                match http.request(
                    "DELETE",
                    &format!("/api/v1/sessions/{id}/cron/{task_id}"),
                    None,
                ) {
                    Ok(_) => {
                        if let Ok(rows) = fetch_cron_rows(&http, &id) {
                            let _ = tx.send(BackendMsg::CronTasks(rows));
                        }
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "删除定时任务失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::SetThinking(id, level) => {
                let thinking = Value::String(level);
                match http.request(
                    "POST",
                    &format!("/api/v1/sessions/{id}/profile"),
                    Some(json!({ "agent_config": { "thinking": thinking } })),
                ) {
                    Ok(_) => {
                        send_sessions(&http, &tx);
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "思考等级切换失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::FetchSpec(id) => {
                match http.request("GET", &format!("/api/v1/sessions/{id}/spec"), None) {
                    Ok(data) => {
                        let _ = tx.send(BackendMsg::SpecData(data));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Status(tr_fmt_named(initial_locale(), "spec 加载失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::SpecResume(id) => {
                match http.request("POST", &format!("/api/v1/sessions/{id}/spec::resume"), Some(json!({}))) {
                    Ok(_) => {
                        let _ = tx.send(BackendMsg::Status("Spec 运行已恢复".into()));
                        if let Ok(data) = http.request("GET", &format!("/api/v1/sessions/{id}/spec"), None) {
                            let _ = tx.send(BackendMsg::SpecData(data));
                        }
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "恢复 Spec 失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::FetchEnvironment(id) => {
                let current = req_or_error(&http, "GET", &format!("/api/v1/sessions/{id}/runtime"));
                let _ = tx.send(BackendMsg::EnvData(current));
            }
            UiCmd::FetchChildren(id) => {
                match http.request("GET", &format!("/api/v1/sessions/{id}/children"), None) {
                    Ok(data) => {
                        let rows = data
                            .get("items")
                            .and_then(Value::as_array)
                            .map(|arr| {
                                arr.iter()
                                    .map(|c| ChildRow {
                                        id: c.get("id").and_then(Value::as_str).unwrap_or("").to_string(),
                                        title: c
                                            .get("title")
                                            .and_then(Value::as_str)
                                            .unwrap_or("")
                                            .to_string(),
                                    })
                                    .filter(|c| !c.id.is_empty())
                                    .collect()
                            })
                            .unwrap_or_default();
                        let _ = tx.send(BackendMsg::Children(rows));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Status(tr_fmt_named(initial_locale(), "子会话加载失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::ImportCandidatesFetch => {
                match http.request("GET", "/api/v1/sessions:import-candidates", None) {
                    Ok(data) => {
                        let rows = data
                            .get("candidates")
                            .and_then(Value::as_array)
                            .map(|arr| {
                                arr.iter()
                                    .map(|c| ImportCand {
                                        session_id: c
                                            .get("session_id")
                                            .and_then(Value::as_str)
                                            .unwrap_or("")
                                            .to_string(),
                                        source: c
                                            .get("source")
                                            .and_then(Value::as_str)
                                            .unwrap_or("")
                                            .to_string(),
                                        path: c.get("path").and_then(Value::as_str).unwrap_or("").to_string(),
                                        cwd: c.get("cwd").and_then(Value::as_str).unwrap_or("").to_string(),
                                    })
                                    .filter(|c| !c.session_id.is_empty())
                                    .collect()
                            })
                            .unwrap_or_default();
                        let _ = tx.send(BackendMsg::ImportCandidates(rows));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Status(tr_fmt_named(initial_locale(), "导入候选加载失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::ImportSessions(ids) => {
                match http.request(
                    "POST",
                    "/api/v1/sessions:import",
                    Some(json!({ "session_ids": ids })),
                ) {
                    Ok(data) => {
                        let imported = data
                            .get("imported")
                            .and_then(Value::as_array)
                            .map(|a| a.len())
                            .unwrap_or(0);
                        let _ = tx.send(BackendMsg::Status(tr_fmt_named(initial_locale(), "已导入 {imported} 个会话", &[("imported", (imported).to_string())])));
                        send_sessions(&http, &tx);
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "导入失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::WorktreesFetch(workspace_id) => {
                match http.request(
                    "GET",
                    &format!("/api/v1/workspaces/{workspace_id}/worktrees"),
                    None,
                ) {
                    Ok(data) => {
                        let (rows, meta) = Desktop::parse_worktree_listing(&data);
                        let _ = tx.send(BackendMsg::Worktrees(workspace_id, rows, meta));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Status(tr_fmt_named(initial_locale(), "工作树加载失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::WorktreeCreate(workspace_id, name, base, branch) => {
                let mut body = json!({});
                if !name.trim().is_empty() {
                    body["name"] = Value::String(name.trim().to_string());
                }
                if !base.trim().is_empty() {
                    body["base"] = Value::String(base.trim().to_string());
                }
                if !branch.trim().is_empty() {
                    body["branch"] = Value::String(branch.trim().to_string());
                }
                match http.request(
                    "POST",
                    &format!("/api/v1/workspaces/{workspace_id}/worktrees"),
                    Some(body),
                ) {
                    Ok(_) => {
                        let _ = tx.send(BackendMsg::Status("工作树已创建".into()));
                        if let Ok(data) = http.request(
                            "GET",
                            &format!("/api/v1/workspaces/{workspace_id}/worktrees"),
                            None,
                        ) {
                            let (rows, meta) = Desktop::parse_worktree_listing(&data);
                            let _ = tx.send(BackendMsg::Worktrees(workspace_id, rows, meta));
                        }
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "创建工作树失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::WorktreeInspectRemoval(workspace_id, path) => {
                match http.request(
                    "POST",
                    &format!("/api/v1/workspaces/{workspace_id}/worktrees:inspect-removal"),
                    Some(json!({ "path": path })),
                ) {
                    Ok(check) => {
                        let _ = tx.send(BackendMsg::WorktreeRemovalCheck(check));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "工作树检查失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::WorktreeOpenSession(path) => {
                match http.request(
                    "POST",
                    "/api/v1/sessions",
                    Some(json!({ "metadata": { "cwd": path } })),
                ) {
                    Ok(data) => match data.get("id").and_then(Value::as_str) {
                        Some(id) => {
                            let id = id.to_string();
                            current = Some(id.clone());
                            spawn_ws_for(&http, &ws_generation, &id, &tx);
                            let _ = tx.send(BackendMsg::Created(id));
                            let _ = tx.send(BackendMsg::Turns(vec![]));
                            send_sessions(&http, &tx);
                        }
                        None => {
                            let _ = tx.send(BackendMsg::Failed("建会话失败: 响应无 id".into()));
                        }
                    },
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "建会话失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::WorktreeMoveSession(session_id, path) => {
                match http.request(
                    "POST",
                    &format!("/api/v1/sessions/{session_id}:move"),
                    Some(json!({ "work_dir": path })),
                ) {
                    Ok(_) => {
                        let _ = tx.send(BackendMsg::WorktreeMoved(session_id));
                        send_sessions(&http, &tx);
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "移动会话失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::WorktreeRemove(workspace_id, path, discard_all, force) => {
                let discard = if discard_all {
                    Value::String("all".to_string())
                } else {
                    let inspected = http.request(
                        "POST",
                        &format!("/api/v1/workspaces/{workspace_id}/worktrees:inspect-removal"),
                        Some(json!({ "path": path })),
                    );
                    match &inspected {
                        Ok(check) => match (
                            check.get("uncommitted_files").and_then(Value::as_i64),
                            check.get("unique_commits").and_then(Value::as_i64),
                        ) {
                            (Some(uncommitted), Some(unique)) => json!({
                                "uncommitted_files": uncommitted,
                                "unique_commits": unique,
                            }),
                            _ => {
                                let _ = tx.send(BackendMsg::Failed(
                                    "工作树检查响应缺少计数，已中止移除（未删除任何内容）".into(),
                                ));
                                Value::Null
                            }
                        },
                        Err(e) => {
                            let _ = tx.send(BackendMsg::Failed(format!(
                                "工作树检查失败，已中止移除（未删除任何内容）: {e}"
                            )));
                            Value::Null
                        }
                    }
                };
                let mut remove_body = json!({ "path": path, "discard": discard.clone() });
                if force {
                    remove_body["force"] = Value::Bool(true);
                }
                if !discard.is_null() { match http.request(
                    "POST",
                    &format!("/api/v1/workspaces/{workspace_id}/worktrees:remove"),
                    Some(remove_body),
                ) {
                    Ok(_) => {
                        let _ = tx.send(BackendMsg::Status("工作树已移除".into()));
                        if let Ok(data) = http.request(
                            "GET",
                            &format!("/api/v1/workspaces/{workspace_id}/worktrees"),
                            None,
                        ) {
                            let (rows, meta) = Desktop::parse_worktree_listing(&data);
                            let _ = tx.send(BackendMsg::Worktrees(workspace_id, rows, meta));
                        }
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "移除工作树失败: {e}", &[("e", (e).to_string())])));
                    }
                } }
            }
            UiCmd::TurnFileChanges(id, turn_number) => {
                match http.request(
                    "GET",
                    &format!("/api/v1/sessions/{id}/file-history/changes?turn_number={turn_number}"),
                    None,
                ) {
                    Ok(data) => {
                        let recorded = data.get("recorded").and_then(Value::as_bool).unwrap_or(true);
                        let rows = if recorded {
                            data.get("changes")
                                .and_then(Value::as_array)
                                .map(|arr| {
                                    arr.iter()
                                        .map(|c| TurnChangeRow {
                                            path: c.get("path").and_then(Value::as_str).unwrap_or("").to_string(),
                                            status: c
                                                .get("status")
                                                .and_then(Value::as_str)
                                                .unwrap_or("")
                                                .to_string(),
                                            additions: c.get("additions").and_then(Value::as_i64).unwrap_or(0),
                                            deletions: c.get("deletions").and_then(Value::as_i64).unwrap_or(0),
                                            binary: c.get("binary").and_then(Value::as_bool).unwrap_or(false),
                                            oversize: c.get("oversize").and_then(Value::as_bool).unwrap_or(false),
                                        })
                                        .collect()
                                })
                                .unwrap_or_default()
                        } else {
                            Vec::new()
                        };
                        let _ = tx.send(BackendMsg::TurnFiles(turn_number, rows.clone()));
                        let _ = tx.send(BackendMsg::TurnChanges(rows, !recorded));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Status(tr_fmt_named(initial_locale(), "回合文件变更加载失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::TurnFileContent(id, turn_number, path) => {
                match http.request(
                    "GET",
                    &format!("/api/v1/sessions/{id}/file-history/content?turn_number={turn_number}&path={}",
                        url_escape_segment(&path)),
                    None,
                ) {
                    Ok(data) => {
                        let content = data
                            .get("content")
                            .and_then(|c| c.get("content"))
                            .and_then(Value::as_str)
                            .unwrap_or("[该回合无结束版本内容]")
                            .to_string();
                        let _ = tx.send(BackendMsg::ChangeDiff(path, content));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::ChangeDiff(path, tr_fmt_named(initial_locale(), "读取失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::SubmitFeedback(content, include_session, category) => {
                let mut body = json!({
                    "kind": "global",
                    "source": "user_menu",
                    "category": category,
                    "content": content,
                    "client": "desktop",
                });
                if include_session {
                    if let Some(sid) = &current {
                        body["session_id"] = Value::String(sid.clone());
                    }
                }
                match http.request("POST", "/api/v1/feedback", Some(body)) {
                    Ok(data) => {
                        if let Some(fid) = data.get("feedback_id").and_then(Value::as_i64) {
                            let _ = tx.send(BackendMsg::FeedbackCreated(fid));
                        }
                        let _ = tx.send(BackendMsg::Status("反馈已提交".into()));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "提交反馈失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::FetchComposerSkills(id) => {
                match http.request("GET", &format!("/api/v1/sessions/{id}/skills"), None) {
                    Ok(data) => {
                        let rows = data
                            .get("skills")
                            .and_then(Value::as_array)
                            .map(|arr| {
                                arr.iter()
                                    .filter(|sk| {
                                        sk.get("scopes").and_then(Value::as_array).is_none_or(|scopes| {
                                            scopes.iter().any(|s| s.as_str() == Some("desktop"))
                                        })
                                    })
                                    .filter_map(|sk| {
                                        let name = sk.get("name")?.as_str()?.to_string();
                                        let path = sk
                                            .get("path")
                                            .and_then(Value::as_str)
                                            .unwrap_or("")
                                            .to_string();
                                        Some((name, path))
                                    })
                                    .collect()
                            })
                            .unwrap_or_default();
                        let _ = tx.send(BackendMsg::ComposerSkills(rows));
                    }
                    Err(_) => {}
                }
            }
            UiCmd::FetchMedia(encoded_id) => {
                let path = match encoded_id.strip_prefix("s:") {
                    Some(fid) => match &current {
                        Some(sid) => format!("/api/v1/sessions/{sid}/media/{fid}"),
                        None => format!("/api/v1/files/{encoded_id}"),
                    },
                    None => format!("/api/v1/files/{encoded_id}"),
                };
                match http.request_bytes(&path) {
                    Ok(bytes) => {
                        let safe: String = encoded_id
                            .chars()
                            .map(|c| {
                                if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.' {
                                    c
                                } else {
                                    '_'
                                }
                            })
                            .collect();
                        let dir = kimi_home().join("media-cache");
                        let dest = dir.join(safe);
                        match std::fs::create_dir_all(&dir)
                            .and_then(|_| std::fs::write(&dest, &bytes))
                        {
                            Ok(_) => {
                                let _ = tx.send(BackendMsg::MediaReady(
                                    encoded_id,
                                    dest.to_string_lossy().to_string(),
                                ));
                            }
                            Err(e) => {
                                let _ = tx.send(BackendMsg::MediaFailed(format!(
                                    "{encoded_id}:{e}"
                                )));
                            }
                        }
                    }
                    Err(_) => {
                        let _ = tx.send(BackendMsg::MediaFailed(encoded_id));
                    }
                }
            }
            UiCmd::RateEvaluate(id, turn_id) => {
                let http_eval = http.clone();
                let tx_eval = tx.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(2000));
                    let started = std::time::Instant::now();
                    let offer = match http_eval.request(
                        "POST",
                        &format!("/api/v1/sessions/{id}/rating"),
                        Some(json!({ "op": "evaluate", "turn_id": turn_id })),
                    ) {
                        Ok(data) if started.elapsed() <= Duration::from_millis(10_000) => data
                            .get("appearance")
                            .cloned()
                            .filter(|a| !a.is_null()),
                        _ => None,
                    };
                    let _ = tx_eval.send(BackendMsg::RatingOffer(id, offer));
                });
            }
            UiCmd::RateReport(id, body) => {
                let _ = http.request("POST", &format!("/api/v1/sessions/{id}/rating"), Some(body));
            }
            UiCmd::RateDelayRespond(_id, _appearance_id, _response, gen) => {
                let tx_resp = tx.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(3000));
                    let _ = tx_resp.send(BackendMsg::RatingRespondDue(gen));
                });
            }
            UiCmd::RateDelayClose(gen) => {
                let tx_close = tx.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(1600));
                    let _ = tx_close.send(BackendMsg::RatingClosed(gen));
                });
            }
            UiCmd::FetchHelloWorld(id) => {
                match http.request("GET", &format!("/api/v1/sessions/{id}/hello-world"), None) {
                    Ok(data) => {
                        let _ = tx.send(BackendMsg::HelloWorldData(data));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Status(tr_fmt_named(initial_locale(), "Hello World 状态加载失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::HelloWorldStage(id, stage) => {
                match http.request(
                    "POST",
                    &format!("/api/v1/sessions/{id}/hello-world:stage"),
                    Some(json!({ "stage": stage })),
                ) {
                    Ok(data) => {
                        let _ = tx.send(BackendMsg::HelloWorldData(data));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "推进 Hello World 失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::HelloWorldWaive(id, item) => {
                match http.request(
                    "POST",
                    &format!("/api/v1/sessions/{id}/hello-world:waive"),
                    Some(json!({ "item": item })),
                ) {
                    Ok(data) => {
                        let _ = tx.send(BackendMsg::HelloWorldData(data));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "跳过项失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::FetchTower(id) => {
                match http.request("GET", &format!("/api/v1/sessions/{id}/tower"), None) {
                    Ok(data) => {
                        let _ = tx.send(BackendMsg::TowerData(data));
                    }
                    Err(_) => {}
                }
            }
            UiCmd::ClearPlan(id) => {
                match http.request("POST", &format!("/api/v1/sessions/{id}:clear-plan"), Some(json!({}))) {
                    Ok(_) => {
                        let _ = tx.send(BackendMsg::Status(t(initial_locale(), "commands.plan.cleared").to_string()));
                        send_sessions(&http, &tx);
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "清除计划失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::InitSession(id) => {
                match http.request("POST", &format!("/api/v1/sessions/{id}:init"), Some(json!({}))) {
                    Ok(_) => {
                        let _ = tx.send(BackendMsg::Status(t(initial_locale(), "commands.init.done").to_string()));
                        if let Ok(page) = fetch_turns_page(&http, &id) {
                            let _ = tx.send(BackendMsg::ReconcilePage(page));
                        }
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Status(t(initial_locale(), "commands.init.failed").replace("{message}", &e)));
                    }
                }
            }
            UiCmd::OptimizePrompt(id, text, recent_turns) => {
                let mut body = json!({ "text": text });
                if !recent_turns.is_empty() {
                    body["recent_turns"] = Value::Array(
                        recent_turns.into_iter().map(Value::String).collect(),
                    );
                }
                match http.request("POST", &format!("/api/v1/sessions/{id}:optimize"), Some(body)) {
                    Ok(data) => {
                        let prompt = data
                            .get("prompt")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        if !prompt.is_empty() {
                            let _ = tx.send(BackendMsg::OptimizedPrompt(prompt));
                        }
                    }
                    Err(e) => {
                        let msg = t(initial_locale(), "commands.optimize.failed").replace("{message}", &e);
                        let _ = tx.send(BackendMsg::OptimizeFailed(msg));
                    }
                }
            }
            UiCmd::ScreenshotAttach => {
                match capture_screenshot_full()
                    .and_then(|path| upload_file(&http, &path.to_string_lossy()))
                {
                    Ok(file) => {
                        let _ = tx.send(BackendMsg::Uploaded(file));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::UploadFailed(e));
                    }
                }
            }
            UiCmd::SuperEventsStart => {
                spawn_super_events(&http, &super_generation, &tx);
            }
            UiCmd::SetModes(id, swarm, tower) => {
                let mut agent_config = json!({});
                if let Some(swarm) = swarm {
                    agent_config["swarm_mode"] = Value::Bool(swarm);
                }
                if let Some(tower) = tower {
                    agent_config["tower_mode"] = Value::Bool(tower);
                }
                match http.request(
                    "POST",
                    &format!("/api/v1/sessions/{id}/profile"),
                    Some(json!({ "agent_config": agent_config })),
                ) {
                    Ok(_) => {
                        send_sessions(&http, &tx);
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "模式切换失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::ScreenshotAttachRegion(x, y, w, h) => {
                match capture_screenshot_region(x, y, w, h)
                    .and_then(|path| upload_file(&http, &path.to_string_lossy()))
                {
                    Ok(file) => {
                        let _ = tx.send(BackendMsg::Uploaded(file));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::UploadFailed(e));
                    }
                }
            }
            UiCmd::ScreenshotCaptureFrame(x, y, w, h) => {
                match capture_screenshot_raw_region(x, y, w, h) {
                    Ok((fw, fh, rgba)) => {
                        let _ = tx.send(BackendMsg::ShotFrameCaptured(rgba, fw, fh));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::ShotFrameFailed(e));
                    }
                }
            }
            UiCmd::OpenInApp(id, app_id, path) => {
                if http.host_router.localSessionBlocked(&id) {
                    let _ =
                        tx.send(BackendMsg::Status(tr_fmt_named(initial_locale(), "该操作不适用于远程主机上的项目（{host}）", &[("host", http.host_router.ownerOf(&id).unwrap_or_default())])));
                } else if app_id.is_empty()
                    || path.trim().is_empty()
                    || path
                        .chars()
                        .any(|c| c == '"' || (c as u32) < 0x20 || (c as u32) == 0x7f)
                {
                    let _ = tx.send(BackendMsg::Status("打开方式参数无效".into()));
                } else {
                    match http.request(
                        "POST",
                        &format!("/api/v1/sessions/{id}/fs:open-in"),
                        Some(json!({ "app_id": app_id, "path": path })),
                    ) {
                        Ok(_) => {
                            let _ = tx.send(BackendMsg::Status("已在应用中打开".into()));
                        }
                        Err(e) => {
                            let _ = tx.send(BackendMsg::Status(tr_fmt_named(initial_locale(), "打开失败: {e}", &[("e", (e).to_string())])));
                        }
                    }
                }
            }
            UiCmd::DeleteSession(id, remove_worktree, delete_branch) => {
                let mut body = json!({});
                if remove_worktree {
                    body["remove_worktree"] = Value::Bool(true);
                    body["delete_branch"] = Value::Bool(delete_branch);
                }
                match http.request(
                    "POST",
                    &format!("/api/v1/sessions/{id}:delete"),
                    Some(body),
                ) {
                    Ok(data) => {
                        if current.as_deref() == Some(id.as_str()) {
                            current = None;
                            ws_generation.fetch_add(1, Ordering::SeqCst);
                        }
                        let outcome = data
                            .get("worktree")
                            .and_then(|w| w.get("outcome"))
                            .and_then(Value::as_str)
                            .unwrap_or("");
                        if outcome == "failed" {
                            let _ = tx.send(BackendMsg::Status(
                                "会话已删除，但工作树目录保留（删除失败）".into(),
                            ));
                        } else {
                            let _ = tx.send(BackendMsg::Status("会话已删除".into()));
                        }
                        send_sessions(&http, &tx);
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "删除会话失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::InspectWorktrees(paths) => {
                let value = match http.request(
                    "POST",
                    "/api/v1/worktrees:inspect",
                    Some(json!({ "paths": paths })),
                ) {
                    Ok(data) => data,
                    Err(e) => json!({ "error": e }),
                };
                let _ = tx.send(BackendMsg::WorktreeInspect(value));
            }
            UiCmd::MoveSession(id, work_dir) => {
                match http.request(
                    "POST",
                    &format!("/api/v1/sessions/{id}:move"),
                    Some(json!({ "work_dir": work_dir })),
                ) {
                    Ok(_) => {
                        let _ = tx.send(BackendMsg::Status("会话已移动".into()));
                        send_sessions(&http, &tx);
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "移动会话失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::ArchiveSessions(ids) => {
                if ids.is_empty() {
                    let _ = tx.send(BackendMsg::Status(batch_result_status(&json!({}), "归档")));
                    continue;
                }
                let router = http.host_router.clone();
                let http_batch = http.clone();
                for chunk in ids.chunks(5000) {
                    match router.batchByHost(chunk, |_, group| {
                        http_batch.request(
                            "POST",
                            "/api/v1/sessions:archive",
                            Some(json!({ "ids": group })),
                        )
                    }) {
                        Ok(data) => {
                            let _ = tx.send(BackendMsg::Status(batch_result_status(&data, "归档")));
                        }
                        Err(e) => {
                            let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "批量归档失败: {e}", &[("e", (e).to_string())])));
                        }
                    }
                }
                send_sessions(&http, &tx);
                {
                    let http_fetch = http.clone();
                    let current_fetch = current.clone();
                    let tx_fetch = tx.clone();
                    std::thread::spawn(move || {
                        if let Ok(data) =
                            fetch_settings_section(&http_fetch, "sessionAdmin", &current_fetch)
                        {
                            let _ = tx_fetch
                                .send(BackendMsg::SettingsData("sessionAdmin".to_string(), data));
                        }
                    });
                }
            }
            UiCmd::RestoreSessions(ids) => {
                if ids.is_empty() {
                    let _ = tx.send(BackendMsg::Status(batch_result_status(&json!({}), "恢复")));
                    continue;
                }
                let router = http.host_router.clone();
                let http_batch = http.clone();
                for chunk in ids.chunks(5000) {
                    match router.batchByHost(chunk, |_, group| {
                        http_batch.request(
                            "POST",
                            "/api/v1/sessions:restore",
                            Some(json!({ "ids": group })),
                        )
                    }) {
                        Ok(data) => {
                            let _ = tx.send(BackendMsg::Status(batch_result_status(&data, "恢复")));
                        }
                        Err(e) => {
                            let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "批量恢复失败: {e}", &[("e", (e).to_string())])));
                        }
                    }
                }
                send_sessions(&http, &tx);
                {
                    let http_fetch = http.clone();
                    let current_fetch = current.clone();
                    let tx_fetch = tx.clone();
                    std::thread::spawn(move || {
                        if let Ok(data) =
                            fetch_settings_section(&http_fetch, "sessionAdmin", &current_fetch)
                        {
                            let _ = tx_fetch
                                .send(BackendMsg::SettingsData("sessionAdmin".to_string(), data));
                        }
                    });
                }
            }
            UiCmd::ReloadSession(id) => {
                match http.request("POST", &format!("/api/v1/sessions/{id}:reload"), Some(json!({}))) {
                    Ok(_) => {
                        if let Ok(page) = fetch_turns_page(&http, &id) {
                            let _ = tx.send(BackendMsg::ReconcilePage(page));
                        }
                        fetch_queued(&http, &id, &tx);
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "重新加载失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::CancelPrediction(id, prediction_id, reason) => {
                let http_cancel = http.clone();
                std::thread::spawn(move || {
                    let _ = http_cancel.request(
                        "POST",
                        &format!("/api/v1/sessions/{id}:cancel-prompt-prediction"),
                        Some(json!({ "prediction_id": prediction_id, "reason": reason })),
                    );
                });
            }
            UiCmd::FetchContextItem(id, agent_id, item_id) => {
                match http.request(
                    "GET",
                    &format!(
                        "/api/v1/sessions/{id}/context/items/{}?agent_id={agent_id}",
                        url_escape_segment(&item_id)
                    ),
                    None,
                ) {
                    Ok(data) => {
                        let _ = tx.send(BackendMsg::ContextItemDetail(data));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Status(tr_fmt_named(initial_locale(), "上下文条目加载失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::SessionMcpRefresh(id) => {
                match http.request("GET", &format!("/api/v1/sessions/{id}/mcp/servers"), None) {
                    Ok(data) => {
                        let rows = data
                            .get("servers")
                            .and_then(Value::as_array)
                            .map(|arr| {
                                arr.iter()
                                    .map(|sr| SessionMcpRow {
                                        name: sr.get("name").and_then(Value::as_str).unwrap_or("").to_string(),
                                        transport: sr
                                            .get("transport")
                                            .and_then(Value::as_str)
                                            .unwrap_or("")
                                            .to_string(),
                                        status: sr.get("status").and_then(Value::as_str).unwrap_or("").to_string(),
                                        tool_count: sr.get("tool_count").and_then(Value::as_i64).unwrap_or(0),
                                        error: sr.get("error").and_then(Value::as_str).unwrap_or("").to_string(),
                                    })
                                    .collect()
                            })
                            .unwrap_or_default();
                        let _ = tx.send(BackendMsg::SessionMcpList(rows));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Status(tr_fmt_named(initial_locale(), "会话 MCP 加载失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::SessionMcpDetail(id, name) => {
                match http.request(
                    "GET",
                    &format!("/api/v1/sessions/{id}/mcp/servers/{}", url_escape_segment(&name)),
                    None,
                ) {
                    Ok(data) => {
                        let _ = tx.send(BackendMsg::SessionMcpDetail(data));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Status(tr_fmt_named(initial_locale(), "会话 MCP 详情失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::SessionMcpReconnect(id, name) => {
                match http.request(
                    "POST",
                    &format!("/api/v1/sessions/{id}/mcp/servers/{}:reconnect", url_escape_segment(&name)),
                    Some(json!({})),
                ) {
                    Ok(_) => {
                        let _ = tx.send(BackendMsg::Status("MCP 已重连".into()));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "MCP 重连失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::FeedbackUpdate(feedback_id, body) => {
                match http.request("PATCH", &format!("/api/v1/feedback/{feedback_id}"), Some(body)) {
                    Ok(_) => {
                        let _ = tx.send(BackendMsg::Status("反馈已更新".into()));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "更新反馈失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::FeedbackUploadSession(feedback_id, session_id) => {
                match http.request(
                    "POST",
                    &format!("/api/v1/feedback/{feedback_id}/attachments/session"),
                    Some(json!({ "session_id": session_id })),
                ) {
                    Ok(_) => {
                        let _ = tx.send(BackendMsg::Status("会话附件已上传".into()));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "上传会话附件失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::FeedbackUploadFile(feedback_id, kind, path) => {
                let result = std::fs::read(&path)
                    .map_err(|e| tr_fmt_named(initial_locale(), "读取附件失败: {e}", &[("e", (e).to_string())]))
                    .map(|bytes| (bytes.len(), bytes))
                    .and_then(|(_len, bytes)| {
                        let filename = Path::new(&path)
                            .file_name()
                            .map(|n| n.to_string_lossy().to_string())
                            .unwrap_or_else(|| "upload".to_string());
                        http.request_multipart(
                            &format!("/api/v1/feedback/{feedback_id}/attachments?kind={kind}"),
                            "file",
                            &filename,
                            guess_media_type(&path),
                            &bytes,
                        )
                    });
                match result {
                    Ok(_) => {
                        let _ = tx.send(BackendMsg::Status("反馈附件已上传".into()));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "上传反馈附件失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::TurnFeedback(session_id, turn_id, reply_id, rating) => {
                match http.request(
                    "POST",
                    "/api/v1/feedback",
                    Some(json!({
                        "kind": "turn",
                        "session_id": session_id,
                        "turn_id": turn_id,
                        "reply_id": reply_id,
                        "rating": rating,
                        "client": "desktop",
                    })),
                ) {
                    Ok(data) => {
                        if let Some(fid) = data.get("feedback_id").and_then(Value::as_i64) {
                            let _ = tx.send(BackendMsg::FeedbackCreated(fid));
                        }
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "回合反馈失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::SetAgentConfig(id, agent_config) => {
                match http.request(
                    "POST",
                    &format!("/api/v1/sessions/{id}/profile"),
                    Some(json!({ "agent_config": agent_config })),
                ) {
                    Ok(_) => {
                        send_sessions(&http, &tx);
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "配置更新失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::GoalAndPrompt(id, objective, attachments, skills, swarm, tower, criterion) => {
                let mut agent_config = json!({ "goal_objective": objective.clone(), "plan_mode": false });
                if let Some(crit) = criterion {
                    agent_config["goal_completion_criterion"] = Value::String(crit);
                }
                match http.request(
                    "POST",
                    &format!("/api/v1/sessions/{id}/profile"),
                    Some(json!({ "agent_config": agent_config })),
                ) {
                    Ok(_) => {
                        submit_prompt(&http, &id, &objective, &attachments, &skills, swarm, tower, &tx, 1, None);
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "目标设定失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::FetchMeta => {
                match http.request("GET", "/api/v1/meta", None) {
                    Ok(data) => {
                        let _ = tx.send(BackendMsg::MetaInfo(data));
                    }
                    Err(_) => {}
                }
            }
            UiCmd::FetchPluginCommands => {
                match http.request("GET", "/api/v1/plugins/commands", None) {
                    Ok(data) => {
                        let rows = data
                            .get("commands")
                            .and_then(Value::as_array)
                            .map(|arr| {
                                arr.iter()
                                    .map(|c| {
                                        (
                                            c.get("pluginId").or_else(|| c.get("plugin_id")).and_then(Value::as_str).unwrap_or("").to_string(),
                                            c.get("name").and_then(Value::as_str).unwrap_or("").to_string(),
                                            c.get("description").and_then(Value::as_str).unwrap_or("").to_string(),
                                        )
                                    })
                                    .filter(|(pid, name, _)| !pid.is_empty() && !name.is_empty())
                                    .collect()
                            })
                            .unwrap_or_default();
                        let _ = tx.send(BackendMsg::PluginCommands(rows));
                    }
                    Err(_) => {}
                }
            }
            UiCmd::ActivatePluginCommand(id, plugin_id, command_name, args) => {
                let mut body = json!({ "plugin_id": plugin_id, "command_name": command_name });
                if let Some(args) = args {
                    if !args.is_empty() {
                        body["args"] = Value::String(args);
                    }
                }
                match http.request(
                    "POST",
                    &format!("/api/v1/sessions/{id}/plugin-commands:activate"),
                    Some(body),
                ) {
                    Ok(_) => {
                        if let Ok(page) = fetch_turns_page(&http, &id) {
                            let _ = tx.send(BackendMsg::ReconcilePage(page));
                        }
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Status(t(initial_locale(), "commands.pluginCommand.failed").replace("{message}", &e)));
                    }
                }
            }
            UiCmd::ActivateSkill(id, name, path, args) => {
                let retry_path = path.clone();
                let retry_args = args.clone();
                let mut body = json!({ "prompt_id": promptId::newPromptId() });
                if !path.is_empty() {
                    body["path"] = Value::String(path);
                }
                if let Some(args) = args {
                    let args = resolve_session_references_http(&http, &args);
                    if !args.is_empty() {
                        body["args"] = Value::String(args);
                    }
                }
                match http.request_detailed_retry(
                    "POST",
                    &format!("/api/v1/sessions/{id}/skills/{}:activate", url_escape_segment(&name)),
                    Some(body),
                ) {
                    Ok(_) => {
                        let _ = tx.send(BackendMsg::Status("技能已激活".into()));
                        if let Ok(page) = fetch_turns_page(&http, &id) {
                            let _ = tx.send(BackendMsg::ReconcilePage(page));
                        }
                    }
                    Err((code, msg, details)) => {
                        if code == SESSION_OCCUPIED_CODE {
                            let _ = tx.send(BackendMsg::OccupiedBlocked(OccupiedPending {
                                session_id: id.clone(),
                                holder_display: occupied_holder_display(&details),
                                stage: 1,
                                retry: OccupiedRetry::ActivateSkill {
                                    id,
                                    name,
                                    path: retry_path,
                                    args: retry_args,
                                },
                            }));
                        } else {
                            let e = detailed_error_string(code, &msg);
                            let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "技能激活失败: {e}", &[("e", (e).to_string())])));
                        }
                    }
                }
            }
            UiCmd::OperationRestore(id, target_id) => {
                match http.request(
                    "POST",
                    &format!("/api/v1/sessions/{id}/operations:restore"),
                    Some(json!({ "target_id": target_id })),
                ) {
                    Ok(data) => {
                        if let Some(op) = data.get("operation") {
                            let description = op.get("description").and_then(Value::as_str).unwrap_or("");
                            let op_id = op.get("id").and_then(Value::as_str).unwrap_or("");
                            if !op_id.is_empty() {
                                let _ = tx.send(BackendMsg::Status(t(initial_locale(), "commands.operation.done").replace("{description}", description).replace("{id}", op_id)));
                            }
                        }
                        if let Ok(rows) = fetch_operation_rows(&http, &id) {
                            let _ = tx.send(BackendMsg::Operations(rows));
                        }
                        if let Ok(page) = fetch_turns_page(&http, &id) {
                            let _ = tx.send(BackendMsg::ReconcilePage(page));
                        }
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Status(t(initial_locale(), "commands.operation.failed").replace("{message}", &e)));
                    }
                }
            }
            UiCmd::AddWorkspaceDir(workspace_id, path) => {
                match http.request(
                    "POST",
                    &format!("/api/v1/workspaces/{workspace_id}/add-dir"),
                    Some(json!({ "path": path, "persist": true })),
                ) {
                    Ok(_) => {
                        let _ = tx.send(BackendMsg::Status("目录已添加".into()));
                        if let Ok(data) = fetch_settings_section(&http, "workspaces", &current) {
                            let _ = tx.send(BackendMsg::SettingsData("workspaces".to_string(), data));
                        }
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "添加目录失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::LocalPrefsSet(section, file, value) => {
                let safe_file = Path::new(&file)
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| "desktop-prefs.json".to_string());
                const ALLOWED_PREF_FILES: [&str; 3] = [
                    "desktop-prefs.json",
                    "browser-prefs.json",
                    "shortcut-overrides.json",
                ];
                if !ALLOWED_PREF_FILES.contains(&safe_file.as_str()) {
                    let _ = tx.send(BackendMsg::SettingsFailed(
                        section,
                        tr_fmt_named(initial_locale(), "偏好文件名不在允许列表内: {safe_file}", &[("safe_file", (safe_file).to_string())]),
                    ));
                    continue;
                }
                let dest = kimi_home().join(&safe_file);
                let write_result = write_json_atomic(&dest, &value);
                match write_result {
                    Ok(_) => {
                        let http_fetch = http.clone();
                        let current_fetch = current.clone();
                        let tx_fetch = tx.clone();
                        std::thread::spawn(move || {
                            match fetch_settings_section(&http_fetch, &section, &current_fetch) {
                                Ok(data) => {
                                    let _ = tx_fetch.send(BackendMsg::SettingsData(section, data));
                                }
                                Err(e) => {
                                    let _ = tx_fetch.send(BackendMsg::SettingsFailed(section, e));
                                }
                            }
                        });
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::SettingsFailed(section, e));
                    }
                }
            }
            UiCmd::FsList(id, path) => {
                match http.request(
                    "POST",
                    &format!("/api/v1/sessions/{id}/fs:list"),
                    Some(json!({
                        "path": path,
                        "depth": 1,
                        "limit": 500,
                        "show_hidden": true,
                        "follow_gitignore": true,
                        "allow_external_symlinks": true,
                        "include_git_status": true,
                    })),
                ) {
                    Ok(data) => {
                        let rows = data
                            .get("items")
                            .and_then(Value::as_array)
                            .map(|arr| {
                                arr.iter()
                                    .map(|e| FileEntry {
                                        name: e.get("name").and_then(Value::as_str).unwrap_or("").to_string(),
                                        path: PathBuf::from(
                                            e.get("path").and_then(Value::as_str).unwrap_or(""),
                                        ),
                                        is_dir: e.get("kind").and_then(Value::as_str) == Some("directory"),
                                        size: e.get("size").and_then(Value::as_u64),
                                        git_status: e
                                            .get("git_status")
                                            .and_then(Value::as_str)
                                            .map(|s| s.to_string()),
                                        child_count: e.get("child_count").and_then(Value::as_u64),
                                    })
                                    .collect()
                            })
                            .unwrap_or_default();
                        let truncated = data.get("truncated").and_then(Value::as_bool).unwrap_or(false);
                        let _ = tx.send(BackendMsg::FsListData(path, rows, truncated));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::FsFailed(tr_fmt_named(initial_locale(), "fs:list 失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::FsRead(id, path) => {
                match http.request(
                    "POST",
                    &format!("/api/v1/sessions/{id}/fs:read"),
                    Some(json!({ "path": path, "offset": 0, "length": 1048576, "encoding": "auto" })),
                ) {
                    Ok(data) => {
                        let content = data.get("content").and_then(Value::as_str).unwrap_or("").to_string();
                        let encoding = data.get("encoding").and_then(Value::as_str).unwrap_or("utf-8").to_string();
                        let mime = data.get("mime").and_then(Value::as_str).unwrap_or("").to_string();
                        let is_binary = data.get("is_binary").and_then(Value::as_bool).unwrap_or(false);
                        let size = data.get("size").and_then(Value::as_u64).unwrap_or(0);
                        let truncated = data.get("truncated").and_then(Value::as_bool).unwrap_or(false);
                        let _ = tx.send(BackendMsg::FsPreviewData(path, content, encoding, mime, is_binary, size, truncated));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::FsFailed(tr_fmt_named(initial_locale(), "读取文件失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::FsSearch(root, query) => {
                match http.request(
                    "POST",
                    "/api/v1/workspace/fs:search",
                    Some(json!({ "workspace": root, "query": query, "limit": 50 })),
                ) {
                    Ok(data) => {
                        let hits = data
                            .get("items")
                            .and_then(Value::as_array)
                            .map(|arr| {
                                arr.iter()
                                    .map(|h| (
                                        h.get("path").and_then(Value::as_str).unwrap_or("").to_string(),
                                        h.get("name").and_then(Value::as_str).unwrap_or("").to_string(),
                                        h.get("kind").and_then(Value::as_str).unwrap_or("").to_string(),
                                    ))
                                    .collect()
                            })
                            .unwrap_or_default();
                        let _ = tx.send(BackendMsg::FsSearchHits(hits));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::FsFailed(tr_fmt_named(initial_locale(), "文件搜索失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::FsGrep(id, pattern) => {
                match http.request(
                    "POST",
                    &format!("/api/v1/sessions/{id}/fs:grep"),
                    Some(json!({ "pattern": pattern })),
                ) {
                    Ok(data) => {
                        let mut rows: Vec<(String, i64, String)> = Vec::new();
                        if let Some(files) = data.get("files").and_then(Value::as_array) {
                            for f in files {
                                let path = f.get("path").and_then(Value::as_str).unwrap_or("").to_string();
                                if let Some(matches) = f.get("matches").and_then(Value::as_array) {
                                    for m in matches {
                                        rows.push((
                                            path.clone(),
                                            m.get("line").and_then(Value::as_i64).unwrap_or(0),
                                            m.get("text").and_then(Value::as_str).unwrap_or("").to_string(),
                                        ));
                                    }
                                }
                            }
                        }
                        let _ = tx.send(BackendMsg::FsGrepHits(rows));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::FsFailed(tr_fmt_named(initial_locale(), "grep 失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::RefreshGitStatus(id, root) => {
                match http.request(
                    "POST",
                    &format!("/api/v1/sessions/{id}/fs:git_status"),
                    Some(json!({})),
                ) {
                    Ok(data) => {
                        let branch = data.get("branch").and_then(Value::as_str).unwrap_or("").to_string();
                        let ahead = data.get("ahead").and_then(Value::as_i64).unwrap_or(0);
                        let behind = data.get("behind").and_then(Value::as_i64).unwrap_or(0);
                        let additions = data.get("additions").and_then(Value::as_i64).unwrap_or(0);
                        let deletions = data.get("deletions").and_then(Value::as_i64).unwrap_or(0);
                        let mut rows: Vec<ChangeRow> = data
                            .get("entries")
                            .and_then(Value::as_object)
                            .map(|obj| {
                                obj.iter()
                                    .map(|(path, status)| ChangeRow {
                                        status: git_status_code(status.as_str().unwrap_or("")),
                                        path: path.clone(),
                                    })
                                    .collect()
                            })
                            .unwrap_or_default();
                        rows.sort_by(|a, b| a.path.cmp(&b.path));
                        let _ = tx.send(BackendMsg::GitStatusData(
                            branch, ahead, behind, additions, deletions, rows,
                        ));
                        if let Ok(pr_data) = http.request(
                            "POST",
                            &format!("/api/v1/sessions/{id}/fs:pull_request:batch"),
                            Some(json!({ "roots": [root.clone()] })),
                        ) {
                            if let Some(results) =
                                pr_data.get("results").and_then(Value::as_object)
                            {
                                if let Some(pr) = results.get(&root) {
                                    if pr.is_null() {
                                        let _ = tx.send(BackendMsg::PullRequestData(
                                            String::new(),
                                            String::new(),
                                        ));
                                    } else if let Some(pr_obj) = pr.as_object() {
                                        let number =
                                            pr_obj.get("number").and_then(Value::as_i64).unwrap_or(0);
                                        let state = pr_obj
                                            .get("state")
                                            .and_then(Value::as_str)
                                            .unwrap_or("");
                                        let url = pr_obj
                                            .get("url")
                                            .and_then(Value::as_str)
                                            .unwrap_or("")
                                            .to_string();
                                        let _ = tx.send(BackendMsg::PullRequestData(
                                            format!("PR #{number} · {state}"),
                                            url,
                                        ));
                                    }
                                }
                            }
                        }
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::FsFailed(tr_fmt_named(initial_locale(), "git 状态失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::FsDiff(id, path) => {
                match http.request(
                    "POST",
                    &format!("/api/v1/sessions/{id}/fs:diff"),
                    Some(json!({ "path": path })),
                ) {
                    Ok(data) => {
                        let text = data.get("diff").and_then(Value::as_str).unwrap_or("").to_string();
                        let _ = tx.send(BackendMsg::ChangeDiff(path, text));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::FsFailed(tr_fmt_named(initial_locale(), "diff 失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::FsOpen(id, path) => {
                if http.host_router.localSessionBlocked(&id) {
                    let _ =
                        tx.send(BackendMsg::Status(tr_fmt_named(initial_locale(), "该操作不适用于远程主机上的项目（{host}）", &[("host", http.host_router.ownerOf(&id).unwrap_or_default())])));
                } else {
                    match http.request(
                        "POST",
                        &format!("/api/v1/sessions/{id}/fs:open"),
                        Some(json!({ "path": path })),
                    ) {
                        Ok(_) => {
                            let _ = tx.send(BackendMsg::Status("已打开文件".into()));
                        }
                        Err(e) => {
                            let _ = tx.send(BackendMsg::Status(tr_fmt_named(initial_locale(), "打开文件失败: {e}", &[("e", (e).to_string())])));
                        }
                    }
                }
            }
            UiCmd::FsReveal(id, path) => {
                if http.host_router.localSessionBlocked(&id) {
                    let _ =
                        tx.send(BackendMsg::Status(tr_fmt_named(initial_locale(), "该操作不适用于远程主机上的项目（{host}）", &[("host", http.host_router.ownerOf(&id).unwrap_or_default())])));
                } else {
                    match http.request(
                        "POST",
                        &format!("/api/v1/sessions/{id}/fs:reveal"),
                        Some(json!({ "path": path })),
                    ) {
                        Ok(_) => {
                            let _ = tx.send(BackendMsg::Status("已在资源管理器中显示".into()));
                        }
                        Err(e) => {
                            let _ = tx.send(BackendMsg::Status(tr_fmt_named(initial_locale(), "定位失败: {e}", &[("e", (e).to_string())])));
                        }
                    }
                }
            }
            UiCmd::FsMkdir(id, path) => {
                match http.request(
                    "POST",
                    &format!("/api/v1/sessions/{id}/fs:mkdir"),
                    Some(json!({ "path": path })),
                ) {
                    Ok(_) => {
                        let _ = tx.send(BackendMsg::Status("目录已创建".into()));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "创建目录失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::TurnDiffFetch(id, turn_number, path) => {
                let fetch_phase = |phase: &str| -> Result<String, String> {
                    match http.request(
                        "GET",
                        &format!(
                            "/api/v1/sessions/{}/file-history/content?turn_number={}&phase={}&path={}",
                            url_escape_segment(&id),
                            turn_number,
                            phase,
                            url_escape_segment(&path)
                        ),
                        None,
                    ) {
                        Ok(data) => Ok(data
                            .get("content")
                            .and_then(|c| c.get("content"))
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string()),
                        Err(e) => Err(e),
                    }
                };
                match (fetch_phase("start"), fetch_phase("end")) {
                    (Ok(start), Ok(end)) => {
                        let _ = tx.send(BackendMsg::TurnDiffData(path, start, end));
                    }
                    (Err(e), _) | (_, Err(e)) => {
                        let _ = tx.send(BackendMsg::Failed(format!(
                            "回合文件内容加载失败: {e}"
                        )));
                    }
                }
            }
            UiCmd::FsBrowse(path) => {
                let url = match &path {
                    Some(p) if !p.is_empty() => {
                        format!("/api/v1/fs:browse?path={}", url_escape_segment(p))
                    }
                    _ => "/api/v1/fs:browse".to_string(),
                };
                match http.request("GET", &url, None) {
                    Ok(data) => {
                        let _ = tx.send(BackendMsg::FsBrowseData(data));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Status(tr_fmt_named(initial_locale(), "浏览目录失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::FsHome => {
                match http.request("GET", "/api/v1/fs:home", None) {
                    Ok(data) => {
                        let _ = tx.send(BackendMsg::FsHomeData(data));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Status(tr_fmt_named(initial_locale(), "主目录加载失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::FsReadHost(path) => {
                match http.request_raw(
                    "GET",
                    &format!("/api/v1/fs:content?path={}", url_escape_segment(&path)),
                    &[],
                    &[],
                ) {
                    Ok((200, _headers, bytes)) => {
                        let text = String::from_utf8_lossy(&bytes).to_string();
                        let revision = {
                            use sha2::Digest as _;
                            let digest = sha2::Sha256::digest(&bytes);
                            digest.iter().map(|b| format!("{b:02x}")).collect::<String>()
                        };
                        let _ = tx.send(BackendMsg::HostFileContent(path, text, revision));
                    }
                    Ok((404, _headers, _bytes)) => {
                        let _ = tx.send(BackendMsg::HostFileContent(path, String::new(), String::new()));
                    }
                    Ok((status, _headers, _bytes)) => {
                        let _ = tx.send(BackendMsg::Status(tr_fmt_named(initial_locale(), "读取主机文件失败: HTTP {status}", &[("status", (status).to_string())])));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Status(tr_fmt_named(initial_locale(), "读取主机文件失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::FsWriteHost(path, text, revision) => {
                let url = format!(
                    "/api/v1/fs:content?path={}&revision={}",
                    url_escape_segment(&path),
                    url_escape_segment(if revision.is_empty() { "missing" } else { &revision })
                );
                match http.request_raw("PUT", &url, &[("Content-Type".to_string(), "text/plain; charset=utf-8".to_string())], text.as_bytes()) {
                    Ok((status, headers, bytes)) if status == 200 => {
                        fn find_revision(v: &Value) -> Option<String> {
                            match v {
                                Value::Object(obj) => {
                                    if let Some(r) = obj.get("revision").and_then(Value::as_str) {
                                        return Some(r.to_string());
                                    }
                                    obj.values().find_map(find_revision)
                                }
                                Value::Array(arr) => arr.iter().find_map(find_revision),
                                _ => None,
                            }
                        }
                        let _ = headers;
                        let revision = serde_json::from_slice::<Value>(&bytes)
                            .ok()
                            .and_then(|v| find_revision(&v))
                            .filter(|r| !r.is_empty() && r != "missing")
                            .unwrap_or_default();
                        let saved_text = text.replace("\r\n", "\n").replace('\r', "\n");
                        let _ = tx.send(BackendMsg::HostFileSaved(revision, saved_text));
                        let _ = tx.send(BackendMsg::Status("文件已保存".into()));
                    }
                    Ok((status, _, _)) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "保存失败: HTTP {status}（内容可能已变更，请重新打开）", &[("status", (status).to_string())])));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "保存失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::CopyProviders(id) => {
                let http_copy = http.clone();
                let tx_copy = tx.clone();
                std::thread::spawn(move || {
                    match http_copy.request_timeout(
                        "POST",
                        "/api/v1/hosts:copy-providers",
                        Some(json!({ "id": id })),
                        190,
                    ) {
                        Ok(data) => {
                            let n = data
                                .get("providers")
                                .and_then(Value::as_array)
                                .map(|a| a.len())
                                .unwrap_or(0);
                            let _ = tx_copy.send(BackendMsg::Status(format!(
                                "已复制 {n} 个提供商到主机"
                            )));
                            if let Ok(fetched) = fetch_settings_section(&http_copy, "hosts", &None) {
                                let _ = tx_copy.send(BackendMsg::SettingsData("hosts".to_string(), fetched));
                            }
                        }
                        Err(e) => {
                            let _ = tx_copy.send(BackendMsg::Failed(format!("复制提供商失败: {e}")));
                        }
                    }
                });
            }
            UiCmd::SuperEvalsFetch(decision) => {
                let http_ev = http.clone();
                let tx_ev = tx.clone();
                std::thread::spawn(move || {
                    let path = if decision == "all" || decision.is_empty() {
                        "/api/v1/superagent/evaluations?limit=20".to_string()
                    } else {
                        format!("/api/v1/superagent/evaluations?decision={decision}&limit=20")
                    };
                    match http_ev.request("GET", &path, None) {
                        Ok(data) => {
                            let _ = tx_ev.send(BackendMsg::SuperEvals(data));
                        }
                        Err(e) => {
                            let _ = tx_ev.send(BackendMsg::Status(tr_fmt_named(initial_locale(), "评估加载失败: {e}", &[("e", (e).to_string())])));
                        }
                    }
                });
            }
            UiCmd::WorkspaceSkillsFetch(workspace_id) => {
                match http.request(
                    "GET",
                    &format!("/api/v1/workspaces/{workspace_id}/skills"),
                    None,
                ) {
                    Ok(data) => {
                        let rows = data
                            .get("skills")
                            .and_then(Value::as_array)
                            .map(|arr| {
                                arr.iter()
                                    .map(|sk| WsSkillRow {
                                        name: sk.get("name").and_then(Value::as_str).unwrap_or("").to_string(),
                                        description: sk
                                            .get("description")
                                            .and_then(Value::as_str)
                                            .unwrap_or("")
                                            .to_string(),
                                        source: sk.get("source").and_then(Value::as_str).unwrap_or("").to_string(),
                                        workspace_dir: sk
                                            .get("workspace_dir")
                                            .and_then(Value::as_str)
                                            .unwrap_or("")
                                            .to_string(),
                                    })
                                    .collect()
                            })
                            .unwrap_or_default();
                        let _ = tx.send(BackendMsg::WorkspaceSkills(workspace_id, rows));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Status(tr_fmt_named(initial_locale(), "工作区技能加载失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::FetchWorkspaceTrust(root) => {
                let http_t = http.clone();
                let tx_t = tx.clone();
                std::thread::spawn(move || {
                    let result = (|| -> Result<bool, String> {
                        let id = resolve_workspace_id(&http_t, &root)
                            .ok_or_else(|| "找不到对应的工作区".to_string())?;
                        let data = http_t.request(
                            "GET",
                            &format!(
                                "/api/v1/workspaces/{}/trust",
                                url_escape_segment(&id)
                            ),
                            None,
                        )?;
                        data.get("trusted")
                            .and_then(Value::as_bool)
                            .ok_or_else(|| "信任状态响应缺少 trusted 字段".to_string())
                    })();
                    match result {
                        Ok(trusted) => {
                            let _ =
                                tx_t.send(BackendMsg::WorkspaceTrust(root, Some(trusted), None));
                        }
                        Err(e) => {
                            let _ = tx_t.send(BackendMsg::WorkspaceTrust(root, None, Some(e)));
                        }
                    }
                });
            }
            UiCmd::SetWorkspaceTrust(root, workspace_id, trusted) => {
                let http_t = http.clone();
                let tx_t = tx.clone();
                std::thread::spawn(move || {
                    let result = (|| -> Result<bool, String> {
                        let id = workspace_id
                            .filter(|s| !s.is_empty())
                            .or_else(|| resolve_workspace_id(&http_t, &root))
                            .ok_or_else(|| "找不到对应的工作区".to_string())?;
                        let path = if trusted {
                            format!(
                                "/api/v1/workspaces/{}/trust",
                                url_escape_segment(&id)
                            )
                        } else {
                            format!(
                                "/api/v1/workspaces/{}/untrust",
                                url_escape_segment(&id)
                            )
                        };
                        let data = http_t.request("POST", &path, Some(json!({})))?;
                        Ok(data
                            .get("trusted")
                            .and_then(Value::as_bool)
                            .unwrap_or(trusted))
                    })();
                    match result {
                        Ok(value) => {
                            let _ =
                                tx_t.send(BackendMsg::WorkspaceTrust(root, Some(value), None));
                        }
                        Err(e) => {
                            let _ = tx_t.send(BackendMsg::WorkspaceTrust(root, None, Some(e)));
                        }
                    }
                });
            }
            UiCmd::RemoteSetEnabled(enabled) => {
                match http.request_detailed(
                    "POST",
                    "/api/v1/remote-control",
                    Some(json!({ "enabled": enabled })),
                ) {
                    Ok(_) => {
                        let _ = tx.send(BackendMsg::Status(if enabled {
                            "远程控制已启用".into()
                        } else {
                            "远程控制已禁用".into()
                        }));
                        if let Ok(data) = fetch_settings_section(&http, "remote", &current) {
                            let _ = tx.send(BackendMsg::SettingsData("remote".to_string(), data));
                        }
                    }
                    Err((code, msg, details)) => {
                        if enabled
                            && code == 40928
                            && details.get("device_id").and_then(Value::as_str).is_some()
                        {
                            let _ = tx.send(BackendMsg::RemoteConflict(details));
                        } else {
                            let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "远程控制切换失败: {msg}", &[("msg", (msg).to_string())])));
                        }
                    }
                }
            }
            UiCmd::RemoteTakeover(device_id) => {
                if let Err(e) = http.request(
                    "POST",
                    &format!(
                        "/api/v1/remote-control/devices/{}/deactivate",
                        url_escape_segment(&device_id)
                    ),
                    Some(json!({})),
                ) {
                    let _ = tx.send(BackendMsg::Failed(format!(
                        "接管失败：旧设备解绑未成功，未启用远程控制: {e}"
                    )));
                    continue;
                }
                match http.request(
                    "POST",
                    "/api/v1/remote-control",
                    Some(json!({ "enabled": true })),
                ) {
                    Ok(_) => {
                        let _ = tx.send(BackendMsg::Status("已接管远程控制".into()));
                        if let Ok(data) = fetch_settings_section(&http, "remote", &current) {
                            let _ = tx.send(BackendMsg::SettingsData("remote".to_string(), data));
                        }
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "接管失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::BrowserClearRecords(kind) => {
                let key = if kind == "history" {
                    "browserHistory"
                } else {
                    "browserDownloads"
                };
                let result = (|| -> Result<(), String> {
                    let path = electron_ui_state_path().ok_or("找不到 Electron userData 路径")?;
                    let text = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
                    let mut v: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
                    if let Some(obj) = v.as_object_mut() {
                        obj.insert(key.to_string(), json!([]));
                    }
                    write_json_atomic(&path, &v)
                })();
                match result {
                    Ok(_) => {
                        let _ = tx.send(BackendMsg::Status("浏览器记录已清除".into()));
                        if let Ok(data) = fetch_settings_section(&http, "browser", &current) {
                            let _ = tx.send(BackendMsg::SettingsData("browser".to_string(), data));
                        }
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "清除浏览器记录失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::BrowserRemoveDownload(download_id) => {
                let result = (|| -> Result<(), String> {
                    let path = electron_ui_state_path().ok_or("找不到 Electron userData 路径")?;
                    let text = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
                    let mut v: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
                    if let Some(arr) = v
                        .get_mut("browserDownloads")
                        .and_then(Value::as_array_mut)
                    {
                        arr.retain(|d| d.get("id").and_then(Value::as_str) != Some(download_id.as_str()));
                    }
                    write_json_atomic(&path, &v)
                })();
                match result {
                    Ok(_) => {
                        if let Ok(data) = fetch_settings_section(&http, "browser", &current) {
                            let _ = tx.send(BackendMsg::SettingsData("browser".to_string(), data));
                        }
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "移除下载记录失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::FetchProviderModels(prov_type, base_url, api_key, fetch_gen) => {
                let tx_fm = tx.clone();
                std::thread::spawn(move || {
                    let build_candidates = |base: &str, ty: &str| -> Vec<String> {
                        let trimmed = base.trim().trim_end_matches('/');
                        if trimmed.is_empty() || ty == "vertexai" {
                            return Vec::new();
                        }
                        if ty == "google-genai" {
                            return vec![format!("{trimmed}/v1beta/models")];
                        }
                        let last = trimmed.rsplit('/').next().unwrap_or("");
                        let has_version = last.len() >= 2
                            && last.starts_with('v')
                            && last[1..].chars().all(|c| c.is_ascii_digit());
                        if has_version {
                            let mut v = vec![format!("{trimmed}/models")];
                            if !trimmed.ends_with("/v1") {
                                v.push(format!("{trimmed}/v1/models"));
                            }
                            v
                        } else {
                            vec![format!("{trimmed}/v1/models")]
                        }
                    };
                    let candidates = build_candidates(&base_url, &prov_type);
                    let mut fetched: Vec<String> = Vec::new();
                    let mut last_err = String::new();
                    let url_allowed = |url: &str| -> bool {
                        if let Some(rest) = url.strip_prefix("https://") {
                            !rest.is_empty()
                        } else if let Some(rest) = url.strip_prefix("http://") {
                            let host = rest.split('/').next().unwrap_or("");
                            host == "localhost" || host.starts_with("127.0.0.1") || host == "[::1]"
                        } else {
                            false
                        }
                    };
                    match reqwest::blocking::Client::builder()
                        .timeout(std::time::Duration::from_secs(15))
                        .redirect(reqwest::redirect::Policy::none())
                        .build()
                    {
                        Ok(client) => {
                            for url in &candidates {
                                if !url_allowed(url) {
                                    last_err = format!(
                                        "拒绝非 https 模型地址（http 仅限本机）: {url}"
                                    );
                                    continue;
                                }
                                let mut req = client.get(url);
                                if prov_type == "anthropic" {
                                    if !api_key.is_empty() {
                                        req = req.header("x-api-key", &api_key);
                                    }
                                    req = req.header("anthropic-version", "2023-06-01");
                                } else if prov_type == "google-genai" {
                                    if !api_key.is_empty() {
                                        req = req.header("x-goog-api-key", &api_key);
                                    }
                                } else if !api_key.is_empty() {
                                    req = req.bearer_auth(&api_key);
                                }
                                match req.send() {
                                    Ok(resp) => {
                                        let status = resp.status().as_u16();
                                        if status == 200 {
                                            if let Ok(v) = resp.json::<Value>() {
                                                if let Some(arr) = v
                                                    .get("data")
                                                    .or_else(|| v.get("models"))
                                                    .and_then(Value::as_array)
                                                {
                                                    for m in arr {
                                                        if let Some(id) = m
                                                            .get("id")
                                                            .and_then(Value::as_str)
                                                            .or_else(|| m.get("name").and_then(Value::as_str))
                                                        {
                                                            let clean =
                                                                id.strip_prefix("models/")
                                                                    .unwrap_or(id)
                                                                    .to_string();
                                                            if !clean.is_empty()
                                                                && !fetched.contains(&clean)
                                                            {
                                                                fetched.push(clean);
                                                            }
                                                        }
                                                    }
                                                }
                                                break;
                                            }
                                        } else {
                                            last_err = format!("HTTP {status}");
                                        }
                                    }
                                    Err(e) => {
                                        last_err = format!("{e}");
                                    }
                                }
                            }
                        }
                        Err(e) => {
                            last_err = format!("{e}");
                        }
                    }
                    if fetched.is_empty() {
                        let _ = tx_fm.send(BackendMsg::Status(if last_err.is_empty() {
                            "拉取模型列表失败: 无可用地址".into()
                        } else {
                            tr_fmt_named(initial_locale(), "拉取模型列表失败: {last_err}", &[("last_err", (last_err).to_string())])
                        }));
                    } else {
                        let _ = tx_fm.send(BackendMsg::FetchedProviderModels(fetched, fetch_gen));
                    }
                });
            }
            UiCmd::SettingsFetch(section) => {
                // Fetch on a side thread: some upstream-backed sections
                // (oauth userinfo/usage) can take tens of seconds and must
                // not block the backend command loop.
                let http_fetch = http.clone();
                let current_fetch = current.clone();
                let tx_fetch = tx.clone();
                std::thread::spawn(move || {
                    match fetch_settings_section(&http_fetch, &section, &current_fetch) {
                        Ok(data) => {
                            let _ = tx_fetch.send(BackendMsg::SettingsData(section, data));
                        }
                        Err(e) => {
                            let _ = tx_fetch.send(BackendMsg::SettingsFailed(section, e));
                        }
                    }
                });
            }
            UiCmd::SettingsAction(section, method, path, body) => {
                let method_ok = matches!(method.as_str(), "GET" | "POST" | "PUT" | "PATCH" | "DELETE");
                let path_ok = path.starts_with("/api/v1/")
                    && !path.contains(['\r', '\n', ' ']);
                if !method_ok || !path_ok {
                    let _ = tx.send(BackendMsg::SettingsFailed(
                        section,
                        tr_fmt_named(initial_locale(), "设置请求被拒绝（method/path 不在允许范围）: {method} {path}", &[("method", (method).to_string()), ("path", (path).to_string())]),
                    ));
                    continue;
                }
                match if path == "/api/v1/oauth/region" {
                    http.request_timeout(&method, &path, body, 5)
                } else {
                    http.request(&method, &path, body)
                } {
                    Ok(result) => {
                        let _ = tx.send(BackendMsg::Status("设置已更新".into()));
                        let _ = tx.send(BackendMsg::SettingsActionResult(section.clone(), result));
                        let http_fetch = http.clone();
                        let current_fetch = current.clone();
                        let tx_fetch = tx.clone();
                        std::thread::spawn(move || {
                            match fetch_settings_section(&http_fetch, &section, &current_fetch) {
                                Ok(data) => {
                                    let _ = tx_fetch.send(BackendMsg::SettingsData(section, data));
                                }
                                Err(e) => {
                                    let _ = tx_fetch.send(BackendMsg::SettingsFailed(section, e));
                                }
                            }
                        });
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::SettingsFailed(
                            section,
                            tr_fmt_named(initial_locale(), "{method} {path} 失败: {e}", &[("method", (method).to_string()), ("path", (path).to_string()), ("e", (e).to_string())]),
                        ));
                    }
                }
            }
            UiCmd::RefreshContext(id, agent_id, roles, offset, count, append) => {
                match fetch_context_data(&http, &id, &agent_id, &roles, offset, count) {
                    Ok((summary, tools, rows, total, has_more)) => {
                        let _ = tx.send(BackendMsg::ContextData(summary, tools, rows, total, has_more, append));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::ContextFailed(tr_fmt_named(initial_locale(), "上下文加载失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::CompactSession(id, instruction) => {
                let retry_instruction = instruction.clone();
                let body = if instruction.trim().is_empty() {
                    json!({})
                } else {
                    json!({ "instruction": instruction })
                };
                let path = format!("/api/v1/sessions/{id}:compact");
                match http.request_detailed_retry("POST", &path, Some(body)) {
                    Ok(_) => {
                        let _ = tx.send(BackendMsg::Status("压缩已提交…".into()));
                        if let Ok(page) = fetch_turns_page(&http, &id) {
                            let _ = tx.send(BackendMsg::ReconcilePage(page));
                        }
                    }
                    Err((code, msg, details)) => {
                        if code == SESSION_OCCUPIED_CODE {
                            let _ = tx.send(BackendMsg::OccupiedBlocked(OccupiedPending {
                                session_id: id.clone(),
                                holder_display: occupied_holder_display(&details),
                                stage: 1,
                                retry: OccupiedRetry::Compact {
                                    id,
                                    instruction: retry_instruction,
                                },
                            }));
                        } else {
                            let e = detailed_error_string(code, &msg);
                            let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "压缩失败: {e}", &[("e", (e).to_string())])));
                        }
                    }
                }
            }
            UiCmd::CompactQueued(id, instruction, retries, enqueued_at) => {
                let retry_instruction = instruction.clone();
                let body = if instruction.trim().is_empty() {
                    json!({})
                } else {
                    json!({ "instruction": instruction })
                };
                let path = format!("/api/v1/sessions/{id}:compact");
                match http.request_detailed_retry("POST", &path, Some(body)) {
                    Ok(_) => {
                        let _ = tx.send(BackendMsg::Status("压缩已提交…".into()));
                        if let Ok(page) = fetch_turns_page(&http, &id) {
                            let _ = tx.send(BackendMsg::ReconcilePage(page));
                        }
                    }
                    Err((code, msg, details)) => {
                        if code == SESSION_OCCUPIED_CODE {
                            let _ = tx.send(BackendMsg::OccupiedBlocked(OccupiedPending {
                                session_id: id.clone(),
                                holder_display: occupied_holder_display(&details),
                                stage: 1,
                                retry: OccupiedRetry::Compact {
                                    id,
                                    instruction: retry_instruction,
                                },
                            }));
                        } else {
                            let e = detailed_error_string(code, &msg);
                            let _ = tx.send(BackendMsg::CompactQueuedFailed(id, retry_instruction, retries, enqueued_at, e));
                        }
                    }
                }
            }
            UiCmd::GoalQueueRefresh(id) => {
                match http.request("GET", &format!("/api/v1/sessions/{id}/goal-queue"), None) {
                    Ok(data) => {
                        let _ = tx.send(BackendMsg::GoalQueue(parse_goal_rows(&data)));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Status(tr_fmt_named(initial_locale(), "目标队列加载失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::GoalQueueAdd(id, objective, criterion) => {
                let mut queue_body = json!({ "objective": objective });
                if let Some(crit) = criterion {
                    queue_body["completion_criterion"] = Value::String(crit);
                }
                match http.request(
                    "POST",
                    &format!("/api/v1/sessions/{id}/goal-queue"),
                    Some(queue_body),
                ) {
                    Ok(data) => {
                        let _ = tx.send(BackendMsg::GoalQueue(parse_goal_rows(&data)));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "添加目标失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::GoalQueueRemove(id, goal_id) => {
                match http.request(
                    "DELETE",
                    &format!("/api/v1/sessions/{id}/goal-queue/{goal_id}"),
                    None,
                ) {
                    Ok(data) => {
                        let _ = tx.send(BackendMsg::GoalQueue(parse_goal_rows(&data)));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(format!("删除目标失败: {e}")));
                    }
                }
            }
            UiCmd::GoalQueueMove(id, goal_id, direction) => {
                match http.request(
                    "POST",
                    &format!("/api/v1/sessions/{id}/goal-queue/{goal_id}:move"),
                    Some(json!({ "direction": direction })),
                ) {
                    Ok(data) => {
                        let _ = tx.send(BackendMsg::GoalQueue(parse_goal_rows(&data)));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "移动目标失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::GoalQueueEdit(id, goal_id, objective, criterion) => {
                match http.request(
                    "PATCH",
                    &format!("/api/v1/sessions/{id}/goal-queue/{goal_id}"),
                    Some(json!({ "objective": objective, "completion_criterion": criterion })),
                ) {
                    Ok(data) => {
                        let _ = tx.send(BackendMsg::GoalQueue(parse_goal_rows(&data)));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "编辑目标失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::GoalQueuePromoteSet(id, next) => {
                let mut agent_config = json!({ "goal_objective": next.objective.clone(), "plan_mode": false });
                if !next.completion_criterion.is_empty() {
                    agent_config["goal_completion_criterion"] = Value::String(next.completion_criterion.clone());
                }
                match http.request(
                    "POST",
                    &format!("/api/v1/sessions/{id}/profile"),
                    Some(json!({ "agent_config": agent_config })),
                ) {
                    Ok(_) => {
                        let _ = tx.send(BackendMsg::GoalPromoteSetOk(next));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::GoalPromoteDone);
                        let _ = tx.send(BackendMsg::Failed(t(initial_locale(), "goalQueue.promoteFailed").replace("{e}", &e)));
                    }
                }
            }
            UiCmd::GoalQueuePromoteRemove(id, next) => {
                match http.request(
                    "DELETE",
                    &format!("/api/v1/sessions/{id}/goal-queue/{}", next.id),
                    None,
                ) {
                    Ok(data) => {
                        let _ = tx.send(BackendMsg::GoalPromoteRemoved(next, parse_goal_rows(&data)));
                    }
                    Err(e) => {
                        let _ = http.request(
                            "POST",
                            &format!("/api/v1/sessions/{id}/profile"),
                            Some(json!({ "agent_config": { "goal_control": "cancel" } })),
                        );
                        let _ = tx.send(BackendMsg::GoalPromoteDone);
                        let _ = tx.send(BackendMsg::Failed(t(initial_locale(), "goalQueue.promoteFailed").replace("{e}", &e)));
                    }
                }
            }
            UiCmd::GoalQueuePromoteRollback(id, next) => {
                let mut restore_body = json!({
                    "id": next.id,
                    "objective": next.objective,
                    "created_at": next.created_at,
                    "updated_at": next.updated_at,
                });
                if !next.completion_criterion.is_empty() {
                    restore_body["completion_criterion"] = Value::String(next.completion_criterion.clone());
                }
                match http.request(
                    "POST",
                    &format!("/api/v1/sessions/{id}/goal-queue::restore"),
                    Some(restore_body),
                ) {
                    Ok(data) => {
                        let _ = tx.send(BackendMsg::GoalQueue(parse_goal_rows(&data)));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(t(initial_locale(), "goalQueue.restoreFailed").replace("{e}", &e)));
                    }
                }
                let _ = http.request(
                    "POST",
                    &format!("/api/v1/sessions/{id}/profile"),
                    Some(json!({ "agent_config": { "goal_control": "cancel" } })),
                );
                let _ = tx.send(BackendMsg::GoalPromoteDone);
            }
            UiCmd::GoalQueuePromotePrompt(id, objective) => {
                submit_prompt(&http, &id, &objective, &[], &[], false, false, &tx, 1, None);
            }
            UiCmd::LoadOlder(id, before_ordinal) => {
                match fetch_older_page(&http, &id, before_ordinal) {
                    Ok(page) => {
                        let _ = tx.send(BackendMsg::OlderPage(page, id));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::OlderFailed(tr_fmt_named(initial_locale(), "加载更早记录失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::RefreshChanges(root) => {
                match git_status_rows(&root) {
                    Ok(rows) => {
                        let _ = tx.send(BackendMsg::Changes(rows, root, None));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Changes(Vec::new(), root, Some(e)));
                    }
                }
            }
            UiCmd::ChangeDiff(root, path) => {
                match git_file_diff(&root, &path) {
                    Ok(text) => {
                        let _ = tx.send(BackendMsg::ChangeDiff(path, text));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::ChangeDiff(path, tr_fmt_named(initial_locale(), "diff 失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::ArchiveSession(id) => {
                match http.request(
                    "POST",
                    "/api/v1/sessions/:archive",
                    Some(json!({ "ids": [id] })),
                ) {
                    Ok(data) => {
                        let _ = tx.send(BackendMsg::Status(batch_result_status(&data, "归档")));
                        send_sessions(&http, &tx);
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "归档失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::RestoreSession(id) => {
                match http.request(
                    "POST",
                    "/api/v1/sessions/:restore",
                    Some(json!({ "ids": [id] })),
                ) {
                    Ok(data) => {
                        let _ = tx.send(BackendMsg::Status(batch_result_status(&data, "恢复")));
                        send_sessions(&http, &tx);
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "恢复失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::ForkSession(id) => {
                match http.request_timeout("POST", &format!("/api/v1/sessions/{id}:fork"), Some(json!({})), 300) {
                    Ok(data) => {
                        if let Some(new_id) =
                            data.get("id").and_then(Value::as_str).filter(|s| !s.is_empty()).map(|s| s.to_string())
                        {
                            current = Some(new_id.clone());
                            spawn_ws_for(&http, &ws_generation, &new_id, &tx);
                            let _ = tx.send(BackendMsg::Created(new_id));
                            let _ = tx.send(BackendMsg::Status("已分叉".into()));
                        } else {
                            let _ = tx.send(BackendMsg::Failed(
                                "分叉响应缺少新会话 id，未切换当前会话".into(),
                            ));
                        }
                        send_sessions(&http, &tx);
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "分叉失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::ForkSessionFrom(id, turn_index) => {
                match http.request_timeout(
                    "POST",
                    &format!("/api/v1/sessions/{id}:fork"),
                    Some(json!({ "turn_index": turn_index })),
                    300,
                ) {
                    Ok(data) => {
                        if let Some(new_id) =
                            data.get("id").and_then(Value::as_str).filter(|s| !s.is_empty()).map(|x| x.to_string())
                        {
                            current = Some(new_id.clone());
                            spawn_ws_for(&http, &ws_generation, &new_id, &tx);
                            let _ = tx.send(BackendMsg::Created(new_id));
                            let _ = tx.send(BackendMsg::Status("已分叉".into()));
                        } else {
                            let _ = tx.send(BackendMsg::Failed(
                                "分叉响应缺少新会话 id，未切换当前会话".into(),
                            ));
                        }
                        send_sessions(&http, &tx);
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "分叉失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::ProfileTitle(id, title, slash_receipt) => {
                match http.request(
                    "POST",
                    &format!("/api/v1/sessions/{id}/profile"),
                    Some(json!({ "title": title.clone() })),
                ) {
                    Ok(_) => {
                        if slash_receipt {
                            let _ = tx.send(BackendMsg::Status(t(initial_locale(), "commands.title.updated").replace("{title}", &title)));
                        }
                        send_sessions(&http, &tx);
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "重命名失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::Approve(iid, approved) => {
                if let Some(id) = current.clone() {
                    let is_fixture = cfg!(debug_assertions) && iid.starts_with("fixture-");
                    let submitted = if is_fixture {
                        true
                    } else {
                        let body = json!({
                            "kind": "approval",
                            "decision": if approved { "approved" } else { "rejected" }
                        });
                        match http.request(
                            "POST",
                            &format!("/api/v1/sessions/{id}/interactions/{iid}"),
                            Some(body),
                        ) {
                            Ok(_) => true,
                            Err(e) => {
                                if is_already_resolved_error(&e) {
                                    true
                                } else {
                                    let _ = tx.send(BackendMsg::Failed(format!(
                                        "审批提交失败（服务端未收到裁决）: {e}"
                                    )));
                                    false
                                }
                            }
                        }
                    };
                    if submitted {
                        let _ = tx.send(BackendMsg::Approval(None));
                        if !is_fixture {
                            spawn_poll_until_settled(&http, &id, &tx);
                        }
                    }
                }
            }
            UiCmd::ApproveFeedback(iid, feedback) => {
                if let Some(id) = current.clone() {
                    let is_fixture = cfg!(debug_assertions) && iid.starts_with("fixture-");
                    let submitted = if is_fixture {
                        true
                    } else {
                        let mut body = json!({
                            "kind": "approval",
                            "decision": "rejected"
                        });
                        if !feedback.trim().is_empty() {
                            body["feedback"] = json!(feedback);
                        }
                        match http.request(
                            "POST",
                            &format!("/api/v1/sessions/{id}/interactions/{iid}"),
                            Some(body),
                        ) {
                            Ok(_) => true,
                            Err(e) => {
                                if is_already_resolved_error(&e) {
                                    true
                                } else {
                                    let _ = tx.send(BackendMsg::Failed(format!(
                                        "反馈提交失败（服务端未收到）: {e}"
                                    )));
                                    false
                                }
                            }
                        }
                    };
                    if submitted {
                        let _ = tx.send(BackendMsg::Approval(None));
                        if !is_fixture {
                            spawn_poll_until_settled(&http, &id, &tx);
                        }
                    }
                }
            }
            UiCmd::CancelSession(id) => {
                match http.request(
                    "POST",
                    &format!("/api/v1/sessions/{id}:cancel"),
                    Some(json!({ "include_background": false })),
                ) {
                    Ok(_) => {
                        let _ = tx.send(BackendMsg::Status("正在停止…".into()));
                        spawn_poll_until_settled(&http, &id, &tx);
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "停止失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::SetPermMode(id, mode) => {
                let settled_mode = mode.clone();
                let settled_id = id.clone();
                match http.request(
                    "POST",
                    &format!("/api/v1/sessions/{id}/profile"),
                    Some(json!({ "agent_config": { "permission_mode": mode } })),
                ) {
                    Ok(_) => {
                        let _ = tx.send(BackendMsg::PermModeSettled(settled_id, settled_mode, true));
                        let _ = tx.send(BackendMsg::Status("权限模式已更新".into()));
                        send_sessions(&http, &tx);
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::PermModeSettled(settled_id, settled_mode, false));
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "权限切换失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::SetModel(id, model) => {
                match http.request(
                    "POST",
                    &format!("/api/v1/sessions/{id}/profile"),
                    Some(json!({ "agent_config": { "model": model } })),
                ) {
                    Ok(_) => {
                        let _ = tx.send(BackendMsg::Status("模型已更新".into()));
                        send_sessions(&http, &tx);
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "模型切换失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::ApproveSession(iid) => {
                if let Some(id) = current.clone() {
                    // Display-only fixture approvals carry a "fixture-" id and
                    // must never reach the backend.
                    let is_fixture = cfg!(debug_assertions) && iid.starts_with("fixture-");
                    let submitted = if is_fixture {
                        true
                    } else {
                        let body = json!({
                            "kind": "approval",
                            "decision": "approved",
                            "scope": "session"
                        });
                        match http.request(
                            "POST",
                            &format!("/api/v1/sessions/{id}/interactions/{iid}"),
                            Some(body),
                        ) {
                            Ok(_) => true,
                            Err(e) => {
                                if is_already_resolved_error(&e) {
                                    true
                                } else {
                                    let _ = tx.send(BackendMsg::Failed(format!(
                                        "会话级审批提交失败（服务端未收到裁决）: {e}"
                                    )));
                                    false
                                }
                            }
                        }
                    };
                    if submitted {
                        let _ = tx.send(BackendMsg::Approval(None));
                        if !is_fixture {
                            spawn_poll_until_settled(&http, &id, &tx);
                        }
                    }
                }
            }
            UiCmd::ApproveExt(iid, approved, feedback, label) => {
                if let Some(id) = current.clone() {
                    let is_fixture = cfg!(debug_assertions) && iid.starts_with("fixture-");
                    let submitted = if is_fixture {
                        true
                    } else {
                        let mut body = json!({
                            "kind": "approval",
                            "decision": if approved { "approved" } else { "rejected" }
                        });
                        if let Some(fb) = feedback {
                            let fb = fb.trim().to_string();
                            if !fb.is_empty() {
                                body["feedback"] = json!(fb);
                            }
                        }
                        if let Some(selected) = label {
                            if !selected.is_empty() {
                                body["selected_label"] = json!(selected);
                            }
                        }
                        match http.request(
                            "POST",
                            &format!("/api/v1/sessions/{id}/interactions/{iid}"),
                            Some(body),
                        ) {
                            Ok(_) => true,
                            Err(e) => {
                                if is_already_resolved_error(&e) {
                                    true
                                } else {
                                    let _ = tx.send(BackendMsg::Failed(format!(
                                        "审批提交失败（服务端未收到裁决）: {e}"
                                    )));
                                    false
                                }
                            }
                        }
                    };
                    if submitted {
                        let _ = tx.send(BackendMsg::Approval(None));
                        if !is_fixture {
                            spawn_poll_until_settled(&http, &id, &tx);
                        }
                    }
                }
            }
            UiCmd::QuestionAnswer(iid, answers, method) => {
                if let Some(id) = current.clone() {
                    let is_fixture = cfg!(debug_assertions) && iid.starts_with("fixture-");
                    let submitted = if is_fixture {
                        true
                    } else {
                        let body = json!({
                            "kind": "question",
                            "answers": answers,
                            "method": method
                        });
                        match http.request(
                            "POST",
                            &format!("/api/v1/sessions/{id}/interactions/{iid}"),
                            Some(body),
                        ) {
                            Ok(_) => true,
                            Err(e) => {
                                if is_already_resolved_error(&e) {
                                    true
                                } else {
                                    let _ = tx.send(BackendMsg::Failed(format!(
                                        "问答提交失败（服务端未收到答案）: {e}"
                                    )));
                                    let _ = tx.send(BackendMsg::QuestionFailed);
                                    false
                                }
                            }
                        }
                    };
                    if submitted {
                        let _ = tx.send(BackendMsg::Approval(None));
                        if !is_fixture {
                            spawn_poll_until_settled(&http, &id, &tx);
                        }
                    }
                }
            }
            UiCmd::QuestionDismiss(iid) => {
                if let Some(id) = current.clone() {
                    let is_fixture = cfg!(debug_assertions) && iid.starts_with("fixture-");
                    let submitted = if is_fixture {
                        true
                    } else {
                        let body = json!({
                            "kind": "question",
                            "dismissed": true
                        });
                        match http.request(
                            "POST",
                            &format!("/api/v1/sessions/{id}/interactions/{iid}"),
                            Some(body),
                        ) {
                            Ok(_) => true,
                            Err(e) => {
                                if is_already_resolved_error(&e) {
                                    true
                                } else {
                                    let _ = tx.send(BackendMsg::Failed(format!(
                                        "问答放弃失败（服务端未收到）: {e}"
                                    )));
                                    let _ = tx.send(BackendMsg::QuestionFailed);
                                    false
                                }
                            }
                        }
                    };
                    if submitted {
                        let _ = tx.send(BackendMsg::Approval(None));
                        if !is_fixture {
                            spawn_poll_until_settled(&http, &id, &tx);
                        }
                    }
                }
            }
            UiCmd::TaskStop(session_id, agent_id, task_id) => {
                spawn_task_command(
                    http.clone(),
                    tx.clone(),
                    session_id,
                    agent_id,
                    task_id,
                    "task.stop",
                );
            }
            UiCmd::TaskBackground(session_id, agent_id, task_id) => {
                spawn_task_command(
                    http.clone(),
                    tx.clone(),
                    session_id,
                    agent_id,
                    task_id,
                    "task.background",
                );
            }
            UiCmd::TaskWatch(session_id, agent_id, task_id) => {
                let key = (session_id.clone(), agent_id.clone(), task_id.clone());
                if !task_watches.contains_key(&key) {
                    let flag = Arc::new(AtomicBool::new(false));
                    task_watches.insert(key, flag.clone());
                    spawn_task_watch(
                        http.clone(),
                        tx.clone(),
                        session_id,
                        agent_id,
                        task_id,
                        flag,
                    );
                }
            }
            UiCmd::TaskUnwatch(session_id, agent_id, task_id) => {
                let key = (session_id, agent_id, task_id);
                if let Some(flag) = task_watches.remove(&key) {
                    flag.store(true, Ordering::SeqCst);
                }
            }
            UiCmd::UpdateCheckManual => {
                let tx_check = tx.clone();
                std::thread::spawn(move || update_check_worker(tx_check, true));
            }
            UiCmd::UpdateDownload => {
                update_start_download(tx.clone());
            }
            UiCmd::UpdateSetAutoDownload(enabled) => {
                update_write_ui_state_key("updateAutoDownload", Value::Bool(enabled));
            }
        }
    }
    if let Some(child) = child.as_mut() {
        let _ = child.kill();
    }
}

pub fn spawn_backend() -> Result<(Http, Child), String> {
    let exe = backend_exe();
    if !exe.exists() {
        return Err(format!("backend exe not found: {}", exe.display()));
    }
    let token = desktop_server_secret();
    let mut cmd = Command::new(&exe);
    cmd.env("KIMI_DESKTOP_TOKEN", &token);
    cmd.env("KIMI_DESKTOP_VERSION", env!("CARGO_PKG_VERSION"));
    cmd.env(
        "KIMI_DESKTOP_DEBUG_ENDPOINTS",
        if cfg!(debug_assertions) { "1" } else { "0" },
    );
    if let Some(assets) = backend_web_assets_dir(&exe) {
        cmd.env("KIMI_DESKTOP_WEB_ASSETS", assets);
    }
    if let Some((bridge_url, bridge_token)) = BRIDGE_URL_TOKEN.get() {
        cmd.env("KIMI_DESKTOP_BROWSER_HOST_URL", bridge_url);
        cmd.env("KIMI_DESKTOP_BROWSER_HOST_TOKEN", bridge_token);
    }
    cmd.stdin(Stdio::null()).stdout(Stdio::piped());
    let log_path = kimi_home().join("desktop-backend-stderr.log");
    rotate_backend_stderr_log(&log_path);
    match std::fs::OpenOptions::new().create(true).append(true).open(&log_path) {
        Ok(f) => {
            cmd.stderr(f);
        }
        Err(_) => {
            cmd.stderr(Stdio::null());
        }
    }
#[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = cmd.spawn().map_err(|e| format!("spawn backend: {e}"))?;
    match spawn_backend_finish(&mut child, token) {
        Ok(http) => Ok((http, child)),
        Err(e) => {
            let _ = child.kill();
            let _ = child.wait();
            Err(e)
        }
    }
}

pub fn spawn_backend_finish(child: &mut Child, token: String) -> Result<Http, String> {
    let stdout = child.stdout.take().ok_or("backend stdout missing")?;
    let (line_tx, line_rx) = std::sync::mpsc::channel::<Result<String, String>>();
    std::thread::spawn(move || {
        let mut reader = BufReader::new(stdout);
        let mut line = String::new();
        loop {
            line.clear();
            match reader.read_line(&mut line) {
                Ok(0) => {
                    let _ = line_tx.send(Err("backend exited before ready".to_string()));
                    break;
                }
                Ok(_) => {
                    if line_tx.send(Ok(line.clone())).is_err() {
                        break;
                    }
                }
                Err(e) => {
                    let _ = line_tx.send(Err(format!("read ready line: {e}")));
                    break;
                }
            }
        }
    });
    let deadline = std::time::Instant::now() + Duration::from_secs(60);
    let origin = loop {
        let remaining = deadline.saturating_duration_since(std::time::Instant::now());
        if remaining.is_zero() {
            return Err("backend did not report ready within 60000ms".to_string());
        }
        let line = line_rx
            .recv_timeout(remaining)
            .map_err(|_| "backend did not report ready within 60000ms".to_string())??;
        if line.len() > 64 * 1024 {
            continue;
        }
        let Ok(ready) = serde_json::from_str::<Value>(line.trim()) else {
            continue;
        };
        if ready.get("type").and_then(Value::as_str) != Some("ready") {
            continue;
        }
        let port_ok = ready
            .get("port")
            .and_then(Value::as_i64)
            .map(|p| p > 0)
            .unwrap_or(false);
        if !port_ok {
            continue;
        }
        if let Some(origin) = ready.get("origin").and_then(Value::as_str) {
            break origin.to_string();
        }
    };
    let addr = origin
        .strip_prefix("http://")
        .ok_or("origin not http")?
        .to_string();
    Ok(Http {
        addr,
        token: Arc::new(std::sync::Mutex::new(token)),
        token_from_file: false,
        host_router: hostRouting::HostRouter::default(),
        session_hosts: Arc::new(std::sync::Mutex::new(std::collections::HashMap::new())),
        ws_hosts: Arc::new(std::sync::Mutex::new(std::collections::HashMap::new())),
    })
}

pub fn run_command_capped(
    mut cmd: Command,
    timeout: Duration,
    max_stdout: usize,
) -> Result<(bool, String, String), String> {
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| format!("spawn: {e}"))?;
    let mut stdout = child.stdout.take().ok_or("stdout missing")?;
    let mut stderr = child.stderr.take().ok_or("stderr missing")?;
    let err_handle = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let mut limited = stderr.by_ref().take(64 * 1024 + 1);
        let _ = limited.read_to_end(&mut buf);
        buf
    });
    let out_handle = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let mut limited = stdout.by_ref().take((max_stdout as u64).saturating_add(1));
        let _ = limited.read_to_end(&mut buf);
        buf
    });
    let deadline = std::time::Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {
                if std::time::Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    let _ = out_handle.join();
                    let _ = err_handle.join();
                    return Err(format!("command timed out after {}s", timeout.as_secs()));
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(e) => return Err(format!("wait: {e}")),
        }
    };
    let out = out_handle.join().unwrap_or_default();
    let err_out = err_handle.join().unwrap_or_default();
    if out.len() > max_stdout {
        return Err(format!("command output exceeds {max_stdout} bytes"));
    }
    Ok((
        status.success(),
        String::from_utf8_lossy(&out).into_owned(),
        String::from_utf8_lossy(&err_out).into_owned(),
    ))
}
