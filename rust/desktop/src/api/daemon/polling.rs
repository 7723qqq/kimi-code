

fn polling_sessions() -> &'static std::sync::Mutex<std::collections::HashSet<String>> {
    static POLLING: std::sync::OnceLock<
        std::sync::Mutex<std::collections::HashSet<String>>,
    > = std::sync::OnceLock::new();
    POLLING.get_or_init(|| std::sync::Mutex::new(std::collections::HashSet::new()))
}

fn spawn_poll_until_settled(http: &Http, session_id: &str, tx: &Sender<BackendMsg>) {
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

fn poll_until_settled(http: &Http, session_id: &str, tx: &Sender<BackendMsg>) {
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
fn polling_sessions() -> &'static std::sync::Mutex<std::collections::HashSet<String>> {
    static POLLING: std::sync::OnceLock<
        std::sync::Mutex<std::collections::HashSet<String>>,
    > = std::sync::OnceLock::new();
    POLLING.get_or_init(|| std::sync::Mutex::new(std::collections::HashSet::new()))
}

fn spawn_poll_until_settled(http: &Http, session_id: &str, tx: &Sender<BackendMsg>) {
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

fn poll_until_settled(http: &Http, session_id: &str, tx: &Sender<BackendMsg>) {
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
