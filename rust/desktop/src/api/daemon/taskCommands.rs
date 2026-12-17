

fn task_ws_seq() -> u64 {
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    SEQ.fetch_add(1, Ordering::SeqCst) + 1
}

fn spawn_task_command(
    http: Http,
    tx: Sender<BackendMsg>,
    session_id: String,
    agent_id: String,
    task_id: String,
    ty: &'static str,
) {
    std::thread::spawn(move || {
        let op = if ty == "task.stop" { "stop" } else { "background" }.to_string();
        let send_result = |tx: &Sender<BackendMsg>, code: i64, msg: String| {
            let _ = tx.send(BackendMsg::TaskCommandResult(
                session_id.clone(),
                agent_id.clone(),
                task_id.clone(),
                op.clone(),
                code,
                msg,
            ));
        };
        let task_path = ws_host_path(http.host_router.sessionHost(&session_id).as_deref());
        let (reader, mut writer) =
            match ws_connect_path(&http.addr, &http.token(), &task_path) {
            Ok(pair) => pair,
            Err(e) => {
                send_result(&tx, -1, e);
                return;
            }
        };
        let request_id = format!("gpui-task-{}", task_ws_seq());
        let frame = json!({
            "type": ty,
            "request_id": request_id.clone(),
            "session_id": session_id,
            "agent_id": agent_id,
            "task_id": task_id,
        })
        .to_string();
        if let Err(e) = ws_send_text(&mut writer, &frame) {
            send_result(&tx, -1, e.to_string());
            return;
        }
        let mut reader = WsReader::new(reader);
        let deadline = std::time::Instant::now() + Duration::from_secs(30);
        loop {
            if std::time::Instant::now() > deadline {
                send_result(&tx, -1, "task command timed out".to_string());
                return;
            }
            match reader.next_message() {
                Ok((9, payload)) => {
                    if ws_write_frame(&mut writer, 0xA, &payload).is_err() {
                        send_result(&tx, -1, "ws pong failed".to_string());
                        return;
                    }
                }
                Ok((1 | 2, payload)) => {
                    let Ok(text) = String::from_utf8(payload) else {
                        continue;
                    };
                    let Ok(value) = serde_json::from_str::<Value>(&text) else {
                        continue;
                    };
                    let ftype = value.get("type").and_then(Value::as_str).unwrap_or("");
                    if ftype == "ping" {
                        let _ = ws_send_text(&mut writer, "{\"type\":\"pong\"}");
                        continue;
                    }
                    if ftype == "task" {
                        if let Some(row) = parse_task_row(&value) {
                            let _ = tx.send(BackendMsg::TaskUpdated(
                                session_id.clone(),
                                agent_id.clone(),
                                row,
                            ));
                        }
                        continue;
                    }
                    if ftype != "response" {
                        continue;
                    }
                    if value.get("request_id").and_then(Value::as_str) != Some(request_id.as_str())
                    {
                        continue;
                    }
                    if let Some(task) = value.get("task") {
                        if let Some(row) = parse_task_row(task) {
                            let _ = tx.send(BackendMsg::TaskUpdated(
                                session_id.clone(),
                                agent_id.clone(),
                                row,
                            ));
                        }
                    }
                    let code = value.get("code").and_then(Value::as_i64).unwrap_or(-1);
                    let msg = value
                        .get("msg")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    send_result(&tx, code, msg);
                    return;
                }
                Ok((8, _)) => {
                    send_result(&tx, -1, "ws closed by server".to_string());
                    return;
                }
                Ok(_) => {}
                Err(WsReadError::Idle) | Err(WsReadError::MidFrame) => continue,
                Err(e) => {
                    send_result(&tx, -1, e.to_string());
                    return;
                }
            }
        }
    });
}

fn spawn_task_watch(
    http: Http,
    tx: Sender<BackendMsg>,
    session_id: String,
    agent_id: String,
    task_id: String,
    cancel: Arc<AtomicBool>,
) {
    std::thread::spawn(move || {
        let mut end_offset: Option<i64> = None;
        let mut backoff_ms: u64 = 1000;
        loop {
            if cancel.load(Ordering::SeqCst) {
                return;
            }
            let dialed_host = http.host_router.sessionHost(&session_id);
            let watch_path = ws_host_path(dialed_host.as_deref());
            let (reader, mut writer) =
                match ws_connect_path(&http.addr, &http.token(), &watch_path) {
                Ok(pair) => pair,
                Err(_) => {
                    std::thread::sleep(Duration::from_millis(backoff_ms));
                    backoff_ms = (backoff_ms * 2).min(5000);
                    continue;
                }
            };
            let request_id = format!("gpui-taskwatch-{}", task_ws_seq());
            let mut watch_frame = json!({
                "type": "task.watch",
                "request_id": request_id.clone(),
                "session_id": session_id,
                "agent_id": agent_id,
                "task_id": task_id,
            });
            if let Some(off) = end_offset {
                watch_frame["since_offset"] = json!(off);
            }
            if ws_send_text(&mut writer, &watch_frame.to_string()).is_err() {
                std::thread::sleep(Duration::from_millis(backoff_ms));
                backoff_ms = (backoff_ms * 2).min(5000);
                continue;
            }
            backoff_ms = 1000;
            let mut reader = WsReader::new(reader);
            let mut watch_failed = false;
            'watch_read: loop {
                if http.host_router.sessionHost(&session_id) != dialed_host {
                    break 'watch_read;
                }
                if cancel.load(Ordering::SeqCst) {
                    let unwatch_id = format!("gpui-taskwatch-{}", task_ws_seq());
                    let unwatch_frame = json!({
                        "type": "task.unwatch",
                        "request_id": unwatch_id,
                        "session_id": session_id,
                        "agent_id": agent_id,
                        "task_id": task_id,
                    })
                    .to_string();
                    let _ = ws_send_text(&mut writer, &unwatch_frame);
                    return;
                }
                match reader.next_message() {
                    Ok((9, payload)) => {
                        if ws_write_frame(&mut writer, 0xA, &payload).is_err() {
                            break 'watch_read;
                        }
                    }
                    Ok((1 | 2, payload)) => {
                        let Ok(text) = String::from_utf8(payload) else {
                            continue;
                        };
                        let Ok(value) = serde_json::from_str::<Value>(&text) else {
                            continue;
                        };
                        let ftype = value
                            .get("type")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        match ftype.as_str() {
                            "ping" => {
                                let _ = ws_send_text(&mut writer, "{\"type\":\"pong\"}");
                            }
                            "response" => {
                                if value.get("request_id").and_then(Value::as_str)
                                    != Some(request_id.as_str())
                                {
                                    continue;
                                }
                                if let Some(task) = value.get("task") {
                                    if let Some(row) = parse_task_row(task) {
                                        let _ = tx.send(BackendMsg::TaskUpdated(
                                            session_id.clone(),
                                            agent_id.clone(),
                                            row,
                                        ));
                                    }
                                }
                                let code =
                                    value.get("code").and_then(Value::as_i64).unwrap_or(-1);
                                if code != 0 {
                                    let _ = tx.send(BackendMsg::TaskOutputFailed(
                                        session_id.clone(),
                                        agent_id.clone(),
                                        task_id.clone(),
                                    ));
                                    watch_failed = true;
                                    break 'watch_read;
                                }
                            }
                            "task.output" => {
                                let off = value.get("offset").and_then(Value::as_i64);
                                let chunk = value.get("text").and_then(Value::as_str);
                                if let (Some(off), Some(chunk)) = (off, chunk) {
                                    end_offset = Some(off + chunk.len() as i64);
                                    let _ = tx.send(BackendMsg::TaskOutput(
                                        session_id.clone(),
                                        agent_id.clone(),
                                        task_id.clone(),
                                        off,
                                        chunk.to_string(),
                                    ));
                                }
                            }
                            "task" => {
                                if let Some(row) = parse_task_row(&value) {
                                    let _ = tx.send(BackendMsg::TaskUpdated(
                                        session_id.clone(),
                                        agent_id.clone(),
                                        row,
                                    ));
                                }
                            }
                            _ => {}
                        }
                    }
                    Ok((8, _)) => break 'watch_read,
                    Ok(_) => {}
                    Err(WsReadError::Idle) => continue 'watch_read,
                    Err(WsReadError::MidFrame) => continue 'watch_read,
                    Err(_) => break 'watch_read,
                }
            }
            if watch_failed || cancel.load(Ordering::SeqCst) {
                return;
            }
            std::thread::sleep(Duration::from_millis(backoff_ms));
            backoff_ms = (backoff_ms * 2).min(5000);
        }
    });
}
fn task_ws_seq() -> u64 {
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    SEQ.fetch_add(1, Ordering::SeqCst) + 1
}

fn spawn_task_command(
    http: Http,
    tx: Sender<BackendMsg>,
    session_id: String,
    agent_id: String,
    task_id: String,
    ty: &'static str,
) {
    std::thread::spawn(move || {
        let op = if ty == "task.stop" { "stop" } else { "background" }.to_string();
        let send_result = |tx: &Sender<BackendMsg>, code: i64, msg: String| {
            let _ = tx.send(BackendMsg::TaskCommandResult(
                session_id.clone(),
                agent_id.clone(),
                task_id.clone(),
                op.clone(),
                code,
                msg,
            ));
        };
        let task_path = ws_host_path(http.host_router.sessionHost(&session_id).as_deref());
        let (reader, mut writer) =
            match ws_connect_path(&http.addr, &http.token(), &task_path) {
            Ok(pair) => pair,
            Err(e) => {
                send_result(&tx, -1, e);
                return;
            }
        };
        let request_id = format!("gpui-task-{}", task_ws_seq());
        let frame = json!({
            "type": ty,
            "request_id": request_id.clone(),
            "session_id": session_id,
            "agent_id": agent_id,
            "task_id": task_id,
        })
        .to_string();
        if let Err(e) = ws_send_text(&mut writer, &frame) {
            send_result(&tx, -1, e.to_string());
            return;
        }
        let mut reader = WsReader::new(reader);
        let deadline = std::time::Instant::now() + Duration::from_secs(30);
        loop {
            if std::time::Instant::now() > deadline {
                send_result(&tx, -1, "task command timed out".to_string());
                return;
            }
            match reader.next_message() {
                Ok((9, payload)) => {
                    if ws_write_frame(&mut writer, 0xA, &payload).is_err() {
                        send_result(&tx, -1, "ws pong failed".to_string());
                        return;
                    }
                }
                Ok((1 | 2, payload)) => {
                    let Ok(text) = String::from_utf8(payload) else {
                        continue;
                    };
                    let Ok(value) = serde_json::from_str::<Value>(&text) else {
                        continue;
                    };
                    let ftype = value.get("type").and_then(Value::as_str).unwrap_or("");
                    if ftype == "ping" {
                        let _ = ws_send_text(&mut writer, "{\"type\":\"pong\"}");
                        continue;
                    }
                    if ftype == "task" {
                        if let Some(row) = parse_task_row(&value) {
                            let _ = tx.send(BackendMsg::TaskUpdated(
                                session_id.clone(),
                                agent_id.clone(),
                                row,
                            ));
                        }
                        continue;
                    }
                    if ftype != "response" {
                        continue;
                    }
                    if value.get("request_id").and_then(Value::as_str) != Some(request_id.as_str())
                    {
                        continue;
                    }
                    if let Some(task) = value.get("task") {
                        if let Some(row) = parse_task_row(task) {
                            let _ = tx.send(BackendMsg::TaskUpdated(
                                session_id.clone(),
                                agent_id.clone(),
                                row,
                            ));
                        }
                    }
                    let code = value.get("code").and_then(Value::as_i64).unwrap_or(-1);
                    let msg = value
                        .get("msg")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    send_result(&tx, code, msg);
                    return;
                }
                Ok((8, _)) => {
                    send_result(&tx, -1, "ws closed by server".to_string());
                    return;
                }
                Ok(_) => {}
                Err(WsReadError::Idle) | Err(WsReadError::MidFrame) => continue,
                Err(e) => {
                    send_result(&tx, -1, e.to_string());
                    return;
                }
            }
        }
    });
}

fn spawn_task_watch(
    http: Http,
    tx: Sender<BackendMsg>,
    session_id: String,
    agent_id: String,
    task_id: String,
    cancel: Arc<AtomicBool>,
) {
    std::thread::spawn(move || {
        let mut end_offset: Option<i64> = None;
        let mut backoff_ms: u64 = 1000;
        loop {
            if cancel.load(Ordering::SeqCst) {
                return;
            }
            let dialed_host = http.host_router.sessionHost(&session_id);
            let watch_path = ws_host_path(dialed_host.as_deref());
            let (reader, mut writer) =
                match ws_connect_path(&http.addr, &http.token(), &watch_path) {
                Ok(pair) => pair,
                Err(_) => {
                    std::thread::sleep(Duration::from_millis(backoff_ms));
                    backoff_ms = (backoff_ms * 2).min(5000);
                    continue;
                }
            };
            let request_id = format!("gpui-taskwatch-{}", task_ws_seq());
            let mut watch_frame = json!({
                "type": "task.watch",
                "request_id": request_id.clone(),
                "session_id": session_id,
                "agent_id": agent_id,
                "task_id": task_id,
            });
            if let Some(off) = end_offset {
                watch_frame["since_offset"] = json!(off);
            }
            if ws_send_text(&mut writer, &watch_frame.to_string()).is_err() {
                std::thread::sleep(Duration::from_millis(backoff_ms));
                backoff_ms = (backoff_ms * 2).min(5000);
                continue;
            }
            backoff_ms = 1000;
            let mut reader = WsReader::new(reader);
            let mut watch_failed = false;
            'watch_read: loop {
                if http.host_router.sessionHost(&session_id) != dialed_host {
                    break 'watch_read;
                }
                if cancel.load(Ordering::SeqCst) {
                    let unwatch_id = format!("gpui-taskwatch-{}", task_ws_seq());
                    let unwatch_frame = json!({
                        "type": "task.unwatch",
                        "request_id": unwatch_id,
                        "session_id": session_id,
                        "agent_id": agent_id,
                        "task_id": task_id,
                    })
                    .to_string();
                    let _ = ws_send_text(&mut writer, &unwatch_frame);
                    return;
                }
                match reader.next_message() {
                    Ok((9, payload)) => {
                        if ws_write_frame(&mut writer, 0xA, &payload).is_err() {
                            break 'watch_read;
                        }
                    }
                    Ok((1 | 2, payload)) => {
                        let Ok(text) = String::from_utf8(payload) else {
                            continue;
                        };
                        let Ok(value) = serde_json::from_str::<Value>(&text) else {
                            continue;
                        };
                        let ftype = value
                            .get("type")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        match ftype.as_str() {
                            "ping" => {
                                let _ = ws_send_text(&mut writer, "{\"type\":\"pong\"}");
                            }
                            "response" => {
                                if value.get("request_id").and_then(Value::as_str)
                                    != Some(request_id.as_str())
                                {
                                    continue;
                                }
                                if let Some(task) = value.get("task") {
                                    if let Some(row) = parse_task_row(task) {
                                        let _ = tx.send(BackendMsg::TaskUpdated(
                                            session_id.clone(),
                                            agent_id.clone(),
                                            row,
                                        ));
                                    }
                                }
                                let code =
                                    value.get("code").and_then(Value::as_i64).unwrap_or(-1);
                                if code != 0 {
                                    let _ = tx.send(BackendMsg::TaskOutputFailed(
                                        session_id.clone(),
                                        agent_id.clone(),
                                        task_id.clone(),
                                    ));
                                    watch_failed = true;
                                    break 'watch_read;
                                }
                            }
                            "task.output" => {
                                let off = value.get("offset").and_then(Value::as_i64);
                                let chunk = value.get("text").and_then(Value::as_str);
                                if let (Some(off), Some(chunk)) = (off, chunk) {
                                    end_offset = Some(off + chunk.len() as i64);
                                    let _ = tx.send(BackendMsg::TaskOutput(
                                        session_id.clone(),
                                        agent_id.clone(),
                                        task_id.clone(),
                                        off,
                                        chunk.to_string(),
                                    ));
                                }
                            }
                            "task" => {
                                if let Some(row) = parse_task_row(&value) {
                                    let _ = tx.send(BackendMsg::TaskUpdated(
                                        session_id.clone(),
                                        agent_id.clone(),
                                        row,
                                    ));
                                }
                            }
                            _ => {}
                        }
                    }
                    Ok((8, _)) => break 'watch_read,
                    Ok(_) => {}
                    Err(WsReadError::Idle) => continue 'watch_read,
                    Err(WsReadError::MidFrame) => continue 'watch_read,
                    Err(_) => break 'watch_read,
                }
            }
            if watch_failed || cancel.load(Ordering::SeqCst) {
                return;
            }
            std::thread::sleep(Duration::from_millis(backoff_ms));
            backoff_ms = (backoff_ms * 2).min(5000);
        }
    });
}
