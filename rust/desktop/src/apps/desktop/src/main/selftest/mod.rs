//! Built-in REST/WS selftests and self-checks.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

#[path = "native-browser.rs"]
pub mod native_browser;

use crate::api::*;
use crate::conversation;
use crate::hostRouting;
use crate::prelude::*;
use crate::prelude::*;
use crate::prelude::*;
use crate::prelude::*;
use crate::prelude::*;
use crate::prelude::*;

pub fn selftest_ws_fail(log: &mut String, log_path: &str, msg: String) -> i32 {
    log.push_str(&format!("FAIL: {msg}\n"));
    let _ = std::fs::write(log_path, log);
    1
}


pub fn shot_self_checks() -> Result<(), String> {
    let rgba = vec![255u8, 0, 0, 255, 0, 255, 0, 255];
    let png = shot_png_encode(2, 1, &rgba);
    if &png[0..8] != &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a] {
        return Err("png signature".into());
    }
    if &png[12..16] != b"IHDR" {
        return Err("png ihdr".into());
    }
    let len = u32::from_be_bytes([png[33], png[34], png[35], png[36]]) as usize;
    let crc_read = u32::from_be_bytes([png[41 + len], png[42 + len], png[43 + len], png[44 + len]]);
    if crc_read != shot_crc32(&png[37..41 + len]) {
        return Err("png idat crc".into());
    }
    if shot_fit_pin_size(2000, 1000) != (720, 360) {
        return Err("fit_pin_size clamp".into());
    }
    if shot_fit_pin_size(100, 50) != (160, 80) || shot_fit_pin_size(400, 300) != (400, 300) {
        return Err("fit_pin_size upscale".into());
    }
    let (x, _y, w, _h) = shot_resize_pinned_bounds((100, 100, 200, 100), (0, 0, 1920, 1080), ShotPinEdge::Left, -50.0, 0.0);
    if x + w != 300 || w <= 200 {
        return Err("resize_pinned_bounds left".into());
    }
    if shot_source_pixel((10.0, 10.0), 100.0, 100.0, 200, 50) != (20, 5) {
        return Err("source_pixel".into());
    }
    if shot_loupe_position((100.0, 100.0), 800.0, 600.0) != (116.0, 116.0) {
        return Err("loupe_position".into());
    }
    if shot_rgb_hex(255, 59, 48) != "#FF3B30" || shot_rgba_color(0, 0, 0, 128) != "rgba(0,0,0,0.5)" {
        return Err("color text".into());
    }
    if !shot_color_valid("#FF3B30") || shot_color_valid("#ff3b30") || !shot_color_valid("rgba(1,2,3,0.25)") || shot_color_valid("rgba(256,2,3,1)") {
        return Err("color valid".into());
    }
    let frame = vec![10u8; 8 * 8 * 4];
    let mut ann = ShotAnnotation::base(1, ShotTool::Rect, &ShotStyle::default());
    ann.left = 2.0;
    ann.top = 2.0;
    ann.width = 4.0;
    ann.height = 4.0;
    ann.stroke_width = 1.0;
    let out = shot_composite_frame(&frame, 8, 8, &[ann]);
    let i = (2 * 8 + 2) * 4;
    if (out[i], out[i + 1], out[i + 2]) != (255, 59, 48) {
        return Err("composite rect pixel".into());
    }
    let (png2, ew, eh) = shot_export_png(&frame, 8, 8, (2.0, 2.0, 4.0, 4.0), &[]);
    if (ew, eh) != (4, 4) || &png2[0..4] != &[0x89, b'P', b'N', b'G'] {
        return Err("export dims".into());
    }
    let mut history: Vec<Vec<ShotAnnotation>> = vec![Vec::new()];
    let mut ix = 0usize;
    shot_history_commit(&mut history, &mut ix, Vec::new());
    if history.len() != 1 {
        return Err("history dedup".into());
    }
    for n in 0..150u64 {
        let mut a = ShotAnnotation::base(n + 1, ShotTool::Rect, &ShotStyle::default());
        a.left = n as f32;
        shot_history_commit(&mut history, &mut ix, vec![a]);
    }
    if history.len() != 100 || ix != 99 {
        return Err("history cap".into());
    }
    let (ww, _hh) = shot_pin_wheel_size(90.0, 70.0, 400, 300, 1920.0, 1080.0, -0.1);
    if ww < 80.0 {
        return Err("pin wheel minimum".into());
    }
    let wins: Vec<(usize, i32, i32, i32, i32)> =
        vec![(1, -50, -50, 200, 200), (2, 500, 500, 4, 4), (3, 100, 100, 100, 100)];
    let cands = shot_candidates_for_frame(&wins, (0, 0), 400, 300, 2.0);
    if cands.len() != 2
        || cands[0].id != "1"
        || (cands[0].x, cands[0].y, cands[0].width, cands[0].height) != (0.0, 0.0, 75.0, 75.0)
        || (cands[1].x, cands[1].y, cands[1].width, cands[1].height) != (50.0, 50.0, 50.0, 50.0)
    {
        return Err("window candidates frame".into());
    }
    if shot_candidate_at_point(&cands, (10.0, 10.0)).map(|c| c.id) != Some("1".to_string())
        || shot_candidate_at_point(&cands, (60.0, 60.0)).map(|c| c.id) != Some("1".to_string())
        || shot_candidate_at_point(&cands, (300.0, 300.0)).is_some()
    {
        return Err("window candidate point".into());
    }
    if shot_source_rect_pt((10.5, 10.0, 20.0, 20.0), 2.0) != (21.0, 20.0, 40.0, 40.0) {
        return Err("source rect pt".into());
    }
    if sheet_dismiss_threshold(0.0) != 80.0
        || sheet_dismiss_threshold(320.0) != 80.0
        || sheet_dismiss_threshold(480.0) != 120.0
        || sheet_dismiss_threshold(200.0) != 50.0
    {
        return Err("sheet threshold".into());
    }
    if sheet_release_velocity(1.0, 40.0) != 0.5
        || sheet_release_velocity(1.0, 80.0) != 0.0
        || sheet_release_velocity(0.4, 0.0) != 0.4
    {
        return Err("sheet release velocity".into());
    }
    if !sheet_should_close(81.0, 0.0, 0.0)
        || sheet_should_close(80.0, 0.0, 0.0)
        || !sheet_should_close(10.0, 0.6, 320.0)
        || sheet_should_close(10.0, 0.5, 320.0)
    {
        return Err("sheet should close".into());
    }
    if mobile_topbar_status(true, true, true, true, true) != "awaiting-approval"
        || mobile_topbar_status(false, true, true, true, true) != "awaiting-question"
        || mobile_topbar_status(false, false, true, true, true) != "running"
        || mobile_topbar_status(false, false, false, true, true) != "aborted"
        || mobile_topbar_status(false, false, false, false, true) != "unread"
        || mobile_topbar_status(false, false, false, false, false) != "idle"
    {
        return Err("mobile topbar status".into());
    }
    Ok(())
}

pub fn host_self_checks() -> Result<(), String> {
    let router = hostRouting::HostRouter::default();
    if router.routeCreateSessionPath(None) != "/api/v1/sessions" {
        return Err("create path local".into());
    }
    if router.routeCreateSessionPath(Some("ws-1")) != "/api/v1/sessions" {
        return Err("create path unknown workspace".into());
    }
    router.setWorkspaceHost("ws-1", "host-a");
    if router.workspaceHost("ws-1").as_deref() != Some("host-a") {
        return Err("workspace host set".into());
    }
    if router.routeCreateSessionPath(Some("ws-1")) != "/api/v1/hosts/host-a/proxy/api/v1/sessions" {
        return Err("create path remote".into());
    }
    if router.routePath("/api/v1/workspaces/ws-1/trust")
        != "/api/v1/hosts/host-a/proxy/api/v1/workspaces/ws-1/trust"
    {
        return Err("workspace mutation route".into());
    }
    // rewriteEvent (hostRouting.ts:442-468): a remote workspace event tags the
    // workspace with the host that carried it.
    let frame = serde_json::json!({
        "type": "event.workspace.created",
        "payload": { "workspace": { "id": "ws-2" } }
    });
    router.learnFrame(&frame, Some("host-b"), |_| String::new());
    if router.workspaceHost("ws-2").as_deref() != Some("host-b") {
        return Err("learn workspace host".into());
    }
    // ownerOf (hostRouting.ts:408-414) falls back to the workspace host when
    // the session carries no own tag.
    router.setSessionWorkspace("s-1", "ws-2");
    if router.ownerOf("s-1").as_deref() != Some("host-b") {
        return Err("ownerOf workspace fallback".into());
    }
    Ok(())
}

pub fn selftest_ws(log_path: &str) -> i32 {
    let mut log = String::new();
    let (http, mut child) = match spawn_backend() {
        Ok(pair) => pair,
        Err(e) => return selftest_ws_fail(&mut log, log_path, e),
    };
    log.push_str(&format!("backend: {}\n", http.addr));
    let body = json!({
        "workspace_root": workspace_root(),
        "agent_config": { "permission_mode": "manual" }
    });
    let created = match http.request("POST", "/api/v1/sessions", Some(body)) {
        Ok(d) => d,
        Err(e) => {
            let _ = child.kill();
            return selftest_ws_fail(&mut log, log_path, format!("create: {e}"));
        }
    };
    let Some(id) = created.get("id").and_then(Value::as_str).map(|s| s.to_string()) else {
        let _ = child.kill();
        return selftest_ws_fail(&mut log, log_path, "create: no id".into());
    };
    log.push_str(&format!("session created: {id}\n"));
    let (mut reader, mut writer) = match ws_connect(&http.addr, &http.token()) {
        Ok(pair) => pair,
        Err(e) => {
            let _ = child.kill();
            return selftest_ws_fail(&mut log, log_path, format!("ws connect: {e}"));
        }
    };
    let sub = json!({
        "type": "subscribe",
        "request_id": "gpui-ws-selftest",
        "session_id": id,
        "agent_ids": ["main"]
    })
    .to_string();
    if let Err(e) = ws_send_text(&mut writer, &sub) {
        let _ = child.kill();
        return selftest_ws_fail(&mut log, log_path, format!("subscribe send: {e}"));
    }
    log.push_str("subscribed\n");
    let prompt_text = std::env::var("KIMI_DESKTOP_SELFTEST_PROMPT")
        .unwrap_or_else(|_| "你好，请用一句话介绍你自己".into());
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let body = json!({
        "prompt_id": format!("gpui-ws-selftest-{millis}"),
        "content": [{ "type": "text", "text": prompt_text }]
    });
    if let Err(e) = http.request("POST", &format!("/api/v1/sessions/{id}/prompts"), Some(body)) {
        let _ = child.kill();
        return selftest_ws_fail(&mut log, log_path, format!("prompt: {e}"));
    }
    log.push_str("prompt submitted\n");
    let mut view = json!({ "turns": [], "hasMore": false });
    let mut loaded = false;
    let mut frames = 0u64;
    let mut settled = false;
    let mut reducer_failed = false;
    let deadline = std::time::Instant::now() + Duration::from_secs(150);
    while std::time::Instant::now() < deadline {
        match ws_read_message(&mut reader) {
            Ok((opcode, payload)) => {
                if opcode == 9 {
                    let _ = ws_write_frame(&mut writer, 0xA, &payload);
                    continue;
                }
                if opcode != 1 && opcode != 2 {
                    continue;
                }
                let text = match String::from_utf8(payload) {
                    Ok(t) => t,
                    Err(_) => continue,
                };
                let frame: Value = match serde_json::from_str(&text) {
                    Ok(v) => v,
                    Err(_) => continue,
                };
                frames += 1;
                let ty = frame.get("type").and_then(Value::as_str).unwrap_or("").to_string();
                match ty.as_str() {
                    "ping" => {
                        let _ = ws_send_text(&mut writer, "{\"type\":\"pong\"}");
                    }
                    "turns" => {
                        let page = json!({
                            "turns": frame.get("turns").cloned().unwrap_or_else(|| json!([])),
                            "has_more": frame.get("has_more").cloned().unwrap_or_else(|| json!(false))
                        });
                        match conversation::merge_latest_page(view.clone(), page) {
                            Ok(v) => {
                                view = v;
                                loaded = true;
                            }
                            Err(e) => { reducer_failed = true; log.push_str(&format!("merge error: {e}\n")); },
                        }
                    }
                    "turn.started" | "turn.ended" | "turn.updated" | "item.started"
                    | "item.ended" | "item.updated" | "item.delta" | "item.removed"
                    | "turns.removed" => {
                        if loaded {
                            match conversation::apply_conversation_frame(view.clone(), frame.clone()) {
                                Ok(out) => {
                                    if !conversation::is_undefined(&out) {
                                        view = out;
                                    }
                                }
                                Err(e) => { reducer_failed = true; log.push_str(&format!("reducer error: {e}\n")); },
                            }
                        }
                        if ty == "turn.ended" {
                            settled = true;
                            break;
                        }
                    }
                    _ => {}
                }
            }
            Err(e) => {
                if ws_is_timeout(&e) {
                    continue;
                }
                let _ = child.kill();
                return selftest_ws_fail(&mut log, log_path, format!("ws read: {e}"));
            }
        }
    }
    log.push_str(&format!("frames={frames} settled={settled} loaded={loaded}\n"));
    let turns = view.get("turns").and_then(Value::as_array).cloned().unwrap_or_default();
    let lines = format_turn_lines(&turns);
    log.push_str(&format!("turn lines: {}\n", lines.len()));
    for line in &lines {
        log.push_str(&format!("[{}] {}\n", line.kind, truncate(&line.text, 300)));
    }
    let has_assistant = lines.iter().any(|l| l.kind == 1 && !l.text.trim().is_empty());
    let _ = child.kill();
    if settled && has_assistant && !reducer_failed {
        log.push_str("SELFTEST WS PASS\n");
        let _ = std::fs::write(log_path, &log);
        0
    } else {
        selftest_ws_fail(&mut log, log_path, "no settled assistant reply via WS".into())
    }
}


pub fn selftest(log_path: &str) -> i32 {
    let log = std::cell::RefCell::new(String::new());
    let fail = |msg: String| -> i32 {
        log.borrow_mut().push_str(&format!("FAIL: {msg}\n"));
        let _ = std::fs::write(log_path, &*log.borrow());
        1
    };
    if let Err(e) = shot_self_checks() {
        return fail(format!("shot checks: {e}"));
    }
    log.borrow_mut().push_str("shot checks ok\n");
    let (http, mut child) = match spawn_backend() {
        Ok(pair) => pair,
        Err(e) => return fail(e),
    };
    log.borrow_mut().push_str(&format!("backend: {}\n", http.addr));
    let sessions = match fetch_sessions(&http) {
        Ok(rows) => rows,
        Err(e) => {
            let _ = child.kill();
            return fail(e);
        }
    };
    log.borrow_mut().push_str(&format!("sessions listed: {}\n", sessions.len()));
    let body = json!({
        "workspace_root": workspace_root(),
        "agent_config": { "permission_mode": "manual" }
    });
    let created = match http.request("POST", "/api/v1/sessions", Some(body)) {
        Ok(d) => d,
        Err(e) => {
            let _ = child.kill();
            return fail(format!("create session: {e}"));
        }
    };
    let Some(id) = created.get("id").and_then(Value::as_str).map(|s| s.to_string()) else {
        let _ = child.kill();
        return fail("create session: no id".into());
    };
    log.borrow_mut().push_str(&format!("session created: {id}\n"));
    let approval_mode =
        std::env::var("KIMI_DESKTOP_SELFTEST_APPROVAL").is_ok_and(|v| v == "1");
    if approval_mode {
        match http.request("GET", &format!("/api/v1/sessions/{id}"), None) {
            Ok(session) => {
                let pm = session
                    .get("agent_config")
                    .and_then(|c| c.get("permission_mode"))
                    .and_then(Value::as_str)
                    .unwrap_or("<missing>");
                log.borrow_mut().push_str(&format!(
                    "hypothesis(a) profile probe: agent_config.permission_mode={pm} (expected manual)\n"
                ));
            }
            Err(e) => {
                log.borrow_mut().push_str(&format!("hypothesis(a) profile probe failed: {e}\n"));
            }
        }
    }
    let prompt_text = if approval_mode {
        "请实际运行 bash 命令: rm -f /tmp/kimi-approval-probe.txt 并告诉我结果，必须实际执行命令，不要直接回答。".to_string()
    } else {
        std::env::var("KIMI_DESKTOP_SELFTEST_PROMPT")
            .unwrap_or_else(|_| "你好，请用一句话介绍你自己".into())
    };
    let mut created_probes: Vec<PathBuf> = Vec::new();
    if approval_mode {
        let mut candidates = vec![
            PathBuf::from("/tmp/kimi-approval-probe.txt"),
            std::env::temp_dir().join("kimi-approval-probe.txt"),
            kimi_home().join("kimi-approval-probe.txt"),
        ];
        candidates.dedup();
        for cand in candidates {
            if std::fs::write(&cand, "probe").is_ok() {
                created_probes.push(cand);
            }
        }
        log.borrow_mut().push_str(&format!("approval probes created: {}\n", created_probes.len()));
    }
    let max_attempts = if approval_mode { 2 } else { 1 };
    let mut scope_approved = false;
    let mut wait_pending_seen = false;
    let mut interactions_seen = false;
    let mut attempt = 0usize;
    loop {
        attempt += 1;
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let body = json!({
        "prompt_id": format!("gpui-selftest-{millis}-{attempt}"),
        "content": [{ "type": "text", "text": prompt_text.clone() }]
    });
    if let Err(e) = http.request("POST", &format!("/api/v1/sessions/{id}/prompts"), Some(body)) {
        let _ = child.kill();
        return fail(format!("submit prompt: {e}"));
    }
    log.borrow_mut().push_str(&format!("prompt submitted (attempt {attempt})\n"));
    let mut settled = false;
    let mut saw_turn_activity = false;
    for i in 0..40 {
        let data = match http.request(
            "POST",
            &format!("/api/v1/sessions/{id}:wait"),
            Some(json!({ "timeout_ms": 3000 })),
        ) {
            Ok(d) => d,
            Err(e) => {
                let _ = child.kill();
                return fail(format!("wait: {e}"));
            }
        };
        let mut pending = data
            .get("pending_interactions")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        if !pending.is_empty() {
            wait_pending_seen = true;
        }
        if approval_mode && pending.is_empty() {
            match http.request(
                "GET",
                &format!("/api/v1/sessions/{id}/interactions"),
                None,
            ) {
                Ok(list_data) => {
                    let list = list_data
                        .get("interactions")
                        .or_else(|| list_data.get("pending_interactions"))
                        .or_else(|| list_data.get("items"))
                        .and_then(Value::as_array)
                        .cloned()
                        .unwrap_or_else(|| {
                            list_data
                                .as_array()
                                .cloned()
                                .unwrap_or_default()
                        });
                    let kinds: Vec<String> = list
                        .iter()
                        .map(|it| {
                            it.get("kind")
                                .and_then(Value::as_str)
                                .unwrap_or("?")
                                .to_string()
                        })
                        .collect();
                    log.borrow_mut().push_str(&format!(
                        "iteration {i}: interactions poll n={} kinds=[{}]\n",
                        list.len(),
                        kinds.join(",")
                    ));
                    if !list.is_empty() {
                        interactions_seen = true;
                        pending = list
                            .iter()
                            .map(|it| {
                                let iid = it
                                    .get("interaction_id")
                                    .or_else(|| it.get("id"))
                                    .and_then(Value::as_str)
                                    .unwrap_or("")
                                    .to_string();
                                json!({
                                    "interaction_id": iid,
                                    "kind": it.get("kind").and_then(Value::as_str).unwrap_or("approval")
                                })
                            })
                            .collect();
                    }
                }
                Err(e) => {
                    log.borrow_mut().push_str(&format!(
                        "iteration {i}: interactions poll failed: {}\n",
                        truncate(&e, 160)
                    ));
                }
            }
        }
        if let Some(first) = pending.first() {
            let iid = first.get("interaction_id").and_then(Value::as_str).unwrap_or("").to_string();
            let kind = first.get("kind").and_then(Value::as_str).unwrap_or("approval").to_string();
            if approval_mode && kind == "approval" && !scope_approved {
                log.borrow_mut().push_str(&format!("iteration {i}: pending approval {iid} -> approve scope=session\n"));
                match http.request(
                    "POST",
                    &format!("/api/v1/sessions/{id}/interactions/{iid}"),
                    Some(json!({ "kind": "approval", "decision": "approved", "scope": "session" })),
                ) {
                    Ok(_) => {
                        scope_approved = true;
                    }
                    Err(e) => {
                        let _ = child.kill();
                        return fail(format!("scope approval: {e}"));
                    }
                }
            } else {
                log.borrow_mut().push_str(&format!("iteration {i}: pending {kind} {iid} -> auto-approve (selftest only)\n"));
                let _ = http.request(
                    "POST",
                    &format!("/api/v1/sessions/{id}/interactions/{iid}"),
                    Some(json!({ "kind": "approval", "decision": "approved" })),
                );
            }
            continue;
        }
        let activity = data
            .get("session")
            .and_then(|s| s.get("activity"))
            .and_then(Value::as_str)
            .unwrap_or("idle")
            .to_string();
        log.borrow_mut().push_str(&format!("iteration {i}: activity={activity}\n"));
        if activity == "turn" {
            saw_turn_activity = true;
        } else if saw_turn_activity {
            settled = true;
            break;
        }
    }
    if !settled {
        let _ = child.kill();
        return fail("turn did not settle within 40 iterations".into());
    }
    if approval_mode && !scope_approved {
        if attempt < max_attempts {
            log.borrow_mut().push_str(&format!("attempt {attempt}: no approval arrived, retrying\n"));
            continue;
        }
        log.borrow_mut().push_str(&format!(
            "approval observations: attempts={attempt} prompts_sent={attempt} scope_approved=false wait_pending_seen={wait_pending_seen} interactions_seen={interactions_seen}\n"
        ));
        log.borrow_mut().push_str("APPROVAL INCONCLUSIVE\n");
        let _ = child.kill();
        let _ = std::fs::write(log_path, &*log.borrow());
        return 2;
    }
    break;
    }
    match fetch_turn_lines(&http, &id) {
        Ok(lines) => {
            log.borrow_mut().push_str(&format!("turn lines: {}\n", lines.len()));
            for line in &lines {
                log.borrow_mut().push_str(&format!("[{}] {}\n", line.kind, truncate(&line.text, 300)));
            }
            let has_assistant = lines.iter().any(|l| l.kind == 1 && !l.text.trim().is_empty());
            let probe_removed = !created_probes.is_empty()
                && created_probes.iter().any(|p| !p.exists());
            let has_bash_tool = lines.iter().any(|l| {
                l.kind == 3
                    && (l.tool_name.to_lowercase().contains("bash")
                        || l.tool_name.to_lowercase().contains("shell")
                        || l.text.contains("kimi-approval-probe")
                        || l.tool_output.contains("kimi-approval-probe"))
            });
            let pass = has_assistant
                && (!approval_mode || (scope_approved && probe_removed && has_bash_tool));
            log.borrow_mut().push_str(&format!("probe_removed={probe_removed} has_bash_tool={has_bash_tool}
"));
            let _ = child.kill();
            let _ = std::fs::write(log_path, &*log.borrow());
            if pass {
                if approval_mode && scope_approved {
                    log.borrow_mut().push_str("APPROVAL SCOPE PASS\n");
                }
                log.borrow_mut().push_str("SELFTEST PASS\n");
                if std::fs::write(log_path, &*log.borrow()).is_err() { 1 } else { 0 }
            } else {
                log.borrow_mut().push_str("SELFTEST FAIL\n");
                let _ = std::fs::write(log_path, &*log.borrow());
                1
            }
        }
        Err(e) => {
            let _ = child.kill();
            fail(format!("fetch turns: {e}"))
        }
    }
}

pub fn fixture_enabled(name: &str) -> bool {
    cfg!(debug_assertions) && std::env::var(name).is_ok_and(|v| v == "1")
}
