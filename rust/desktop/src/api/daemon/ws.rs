//! WebSocket transport for the KAP daemon API (frame read/write, fanout bookkeeping).

fn ws_host_path(host_id: Option<&str>) -> String {
    match host_id {
        Some(id) if !id.is_empty() => format!(
            "/api/v1/hosts/{}/proxy/api/v1/ws",
            url_escape_segment(id)
        ),
        _ => "/api/v1/ws".to_string(),
    }
}

#[derive(Clone, Default)]
struct FanoutPending {
    approvals: std::collections::HashSet<String>,
    questions: std::collections::HashSet<String>,
}

fn fanout_pending_cell() -> &'static std::sync::Mutex<std::collections::HashMap<String, FanoutPending>>
{
    static CELL: OnceLock<
        std::sync::Mutex<std::collections::HashMap<String, FanoutPending>>,
    > = OnceLock::new();
    CELL.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

fn fanout_pending_set<'a>(
    entry: &'a mut FanoutPending,
    kind: &str,
) -> &'a mut std::collections::HashSet<String> {
    if kind == "approval" {
        &mut entry.approvals
    } else {
        &mut entry.questions
    }
}

fn fanout_pending_note(session_id: &str, interaction_id: &str, kind: &str, pending: bool) {
    if session_id.is_empty() || interaction_id.is_empty() {
        return;
    }
    if kind != "approval" && kind != "question" {
        return;
    }
    let mut map = tray_lock(fanout_pending_cell());
    if pending {
        fanout_pending_set(map.entry(session_id.to_string()).or_default(), kind)
            .insert(interaction_id.to_string());
    } else if let Some(entry) = map.get_mut(session_id) {
        fanout_pending_set(entry, kind).remove(interaction_id);
        if entry.approvals.is_empty() && entry.questions.is_empty() {
            map.remove(session_id);
        }
    }
}

fn fanout_pending_clear(session_id: &str) {
    if session_id.is_empty() {
        return;
    }
    tray_lock(fanout_pending_cell()).remove(session_id);
}

fn fanout_pending_counts(session_id: &str) -> Option<(u32, u32)> {
    let map = tray_lock(fanout_pending_cell());
    map.get(session_id)
        .map(|entry| (entry.approvals.len() as u32, entry.questions.len() as u32))
}

fn fanout_frame_session_id(frame: &Value) -> String {
    if let Some(payload) = frame.get("payload") {
        if let Some(sid) = payload.get("sessionId").and_then(Value::as_str) {
            if !sid.is_empty() {
                return sid.to_string();
            }
        }
    }
    frame
        .get("session_id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string()
}

fn fanout_pending_apply(frame: &Value, fallback_session: &str) {
    let ty = frame.get("type").and_then(Value::as_str).unwrap_or("");
    match ty {
        "interaction" => {
            let mut sid = frame
                .get("session_id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            if sid.is_empty() {
                sid = fallback_session.to_string();
            }
            let iid = frame
                .get("interaction_id")
                .and_then(Value::as_str)
                .unwrap_or("");
            let kind = frame.get("kind").and_then(Value::as_str).unwrap_or("");
            match frame.get("status").and_then(Value::as_str) {
                Some("pending") => fanout_pending_note(&sid, iid, kind, true),
                Some("ended") => fanout_pending_note(&sid, iid, kind, false),
                _ => {}
            }
        }
        "response" => {
            if frame.get("code").and_then(Value::as_i64) == Some(0) {
                fanout_pending_clear(fallback_session);
            }
        }
        "event.session.deleted" => {
            fanout_pending_clear(&fanout_frame_session_id(frame));
        }
        _ => {}
    }
}

fn fanout_learn(http: &Http, frame: &Value, dialed_host: Option<&str>) {
    http.host_router.learnFrame(
        frame,
        dialed_host,
        |f| fanout_frame_session_id(f),
    );
}

fn ws_connect(
    addr: &str,
    token: &str,
) -> Result<(BufReader<TcpStream>, TcpStream), String> {
    ws_connect_path(addr, token, "/api/v1/ws")
}

fn ws_connect_path(
    addr: &str,
    token: &str,
    path: &str,
) -> Result<(BufReader<TcpStream>, TcpStream), String> {
    if addr.contains(['\r', '\n']) || token.contains(['\r', '\n']) || path.contains(['\r', '\n']) {
        return Err("ws handshake: CR/LF in addr/token/path".to_string());
    }
    let stream = TcpStream::connect(addr).map_err(|e| format!("ws connect: {e}"))?;
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .map_err(|e| e.to_string())?;
    stream
        .set_write_timeout(Some(Duration::from_secs(10)))
        .map_err(|e| e.to_string())?;
    let mut writer = stream.try_clone().map_err(|e| e.to_string())?;
    let mut key_bytes = [0u8; 16];
    if getrandom::fill(&mut key_bytes).is_err() {
        let seed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64 ^ ((std::process::id() as u64) << 32))
            .unwrap_or(0x1234_5678);
        let mut x = seed | 1;
        for byte in &mut key_bytes {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            *byte = x as u8;
        }
    }
    let key = base64_encode(&key_bytes);
    let req = format!(
        "GET {path} HTTP/1.1\r\nHost: {addr}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\nSec-WebSocket-Protocol: kimi-code.bearer.{token}\r\nAuthorization: Bearer {token}\r\n\r\n"
    );
    writer.write_all(req.as_bytes()).map_err(|e| format!("ws handshake write: {e}"))?;
    writer.flush().map_err(|e| e.to_string())?;
    let mut reader = BufReader::new(stream);
    let mut status = String::new();
    reader.read_line(&mut status).map_err(|e| format!("ws handshake read: {e}"))?;
    let mut handshake_bytes = status.len();
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).map_err(|e| format!("ws handshake headers: {e}"))?;
        handshake_bytes += line.len();
        if handshake_bytes > 64 * 1024 {
            return Err("ws handshake: headers too large".to_string());
        }
        if line == "\r\n" || line == "\n" || line.is_empty() {
            break;
        }
    }
    if status.split_whitespace().nth(1) != Some("101") {
        return Err(format!("ws handshake rejected: {}", status.trim()));
    }
    reader
        .get_ref()
        .set_read_timeout(Some(Duration::from_millis(500)))
        .map_err(|e| e.to_string())?;
    Ok((reader, writer))
}

const WS_MAX_FRAME_BYTES: u64 = 16 * 1024 * 1024;

const WS_MAX_MESSAGE_BYTES: usize = 16 * 1024 * 1024;

enum WsReadError {
    Idle,
    MidFrame,
    Io(std::io::Error),
}

fn ws_read_exact_tracked(
    reader: &mut BufReader<TcpStream>,
    buf: &mut [u8],
    started: &mut bool,
) -> Result<(), WsReadError> {
    let mut filled = 0usize;
    while filled < buf.len() {
        match reader.read(&mut buf[filled..]) {
            Ok(0) => {
                return Err(WsReadError::Io(std::io::Error::new(
                    std::io::ErrorKind::UnexpectedEof,
                    "ws stream closed mid-frame",
                )));
            }
            Ok(n) => {
                filled += n;
                *started = true;
            }
            Err(e) if ws_is_timeout(&e) => {
                return Err(if filled > 0 || *started {
                    WsReadError::MidFrame
                } else {
                    WsReadError::Idle
                });
            }
            Err(e) => return Err(WsReadError::Io(e)),
        }
    }
    Ok(())
}

fn ws_read_frame_tracked(
    reader: &mut BufReader<TcpStream>,
    started: &mut bool,
) -> Result<(bool, u8, Vec<u8>), WsReadError> {
    let mut head = [0u8; 2];
    ws_read_exact_tracked(reader, &mut head, started)?;
    let fin = head[0] & 0x80 != 0;
    let opcode = head[0] & 0x0f;
    let masked = head[1] & 0x80 != 0;
    let mut len = (head[1] & 0x7f) as u64;
    if len == 126 {
        let mut b = [0u8; 2];
        ws_read_exact_tracked(reader, &mut b, started)?;
        len = u16::from_be_bytes(b) as u64;
    } else if len == 127 {
        let mut b = [0u8; 8];
        ws_read_exact_tracked(reader, &mut b, started)?;
        len = u64::from_be_bytes(b);
        if len >> 63 != 0 {
            return Err(WsReadError::Io(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "ws frame length MSB set",
            )));
        }
    }
    if len > WS_MAX_FRAME_BYTES {
        return Err(WsReadError::Io(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("ws frame too large: {len} bytes"),
        )));
    }
    let mask: Option<[u8; 4]> = if masked {
        let mut m = [0u8; 4];
        ws_read_exact_tracked(reader, &mut m, started)?;
        Some(m)
    } else {
        None
    };
    let mut payload = vec![0u8; len as usize];
    ws_read_exact_tracked(reader, &mut payload, started)?;
    if let Some(m) = mask {
        for (i, byte) in payload.iter_mut().enumerate() {
            *byte ^= m[i % 4];
        }
    }
    Ok((fin, opcode, payload))
}

struct WsReader {
    inner: BufReader<TcpStream>,
    frag_opcode: Option<u8>,
    frag_data: Vec<u8>,
    pending_control: Option<(u8, Vec<u8>)>,
}

fn ws_read_message(
    reader: &mut BufReader<TcpStream>,
) -> std::io::Result<(u8, Vec<u8>)> {
    let mut frag_opcode: Option<u8> = None;
    let mut data: Vec<u8> = Vec::new();
    loop {
        let mut started = false;
        let (fin, op, payload) = ws_read_frame_tracked(reader, &mut started).map_err(|e| match e {
            WsReadError::Io(inner) => inner,
            other => std::io::Error::new(std::io::ErrorKind::WouldBlock, other.to_string()),
        })?;
        match op {
            8 | 9 | 10 => {
                if frag_opcode.is_some() {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::InvalidData,
                        "ws control frame inside fragmented message (compat reader)",
                    ));
                }
                return Ok((op, payload));
            }
            1 | 2 => {
                if frag_opcode.is_some() {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::InvalidData,
                        "ws new data frame during fragmented message",
                    ));
                }
                if fin {
                    return Ok((op, payload));
                }
                frag_opcode = Some(op);
                data = payload;
            }
            0 => {
                let Some(frag_op) = frag_opcode else {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::InvalidData,
                        "ws continuation without start frame",
                    ));
                };
                data.extend(payload);
                if data.len() > WS_MAX_MESSAGE_BYTES {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::InvalidData,
                        "ws fragmented message too large",
                    ));
                }
                if fin {
                    return Ok((frag_op, data));
                }
            }
            _ => {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    format!("ws unknown opcode {op}"),
                ));
            }
        }
    }
}

fn ws_write_frame(writer: &mut TcpStream, opcode: u8, payload: &[u8]) -> std::io::Result<()> {
    let mut frame = Vec::with_capacity(payload.len() + 14);
    frame.push(0x80 | opcode);
    let len = payload.len();
    if len < 126 {
        frame.push(0x80 | len as u8);
    } else if len <= 0xffff {
        frame.push(0x80 | 126);
        frame.extend_from_slice(&(len as u16).to_be_bytes());
    } else {
        frame.push(0x80 | 127);
        frame.extend_from_slice(&(len as u64).to_be_bytes());
    }
    let mut mask = [0u8; 4];
    if getrandom::fill(&mut mask).is_err() {
        let seed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64 ^ ((std::process::id() as u64) << 32))
            .unwrap_or(0x9e37_79b9);
        mask = [(seed >> 24) as u8, (seed >> 16) as u8, (seed >> 8) as u8, seed as u8];
    }
    frame.extend_from_slice(&mask);
    frame.extend(payload.iter().enumerate().map(|(i, b)| b ^ mask[i % 4]));
    writer.write_all(&frame)?;
    writer.flush()
}

fn ws_send_text(writer: &mut TcpStream, text: &str) -> std::io::Result<()> {
    ws_write_frame(writer, 1, text.as_bytes())
}

fn ws_is_timeout(e: &std::io::Error) -> bool {
    e.kind() == std::io::ErrorKind::WouldBlock || e.kind() == std::io::ErrorKind::TimedOut
}

fn ws_thread(
    http: Http,
    session_id: String,
    agent_ids: Vec<String>,
    side: bool,
    generation: Arc<AtomicU64>,
    my_gen: u64,
    tx: Sender<BackendMsg>,
) {
    let stale = |c: &Arc<AtomicU64>| c.load(Ordering::SeqCst) != my_gen;
    let notify = |tx: &Sender<BackendMsg>, text: String| {
        let _ = tx.send(if side {
            BackendMsg::SideStatus(text)
        } else {
            BackendMsg::Status(text)
        });
    };
    // Reconnect with backoff until the generation is superseded (session
    // switch). After resubscribing the server replays the latest turns page,
    // which mergeLatestPage reconciles against the current view.
    let mut backoff_ms: u64 = 1000;
    let mut known_agents: Vec<String> = agent_ids.clone();
    let mut sub_seq: u64 = 0;
    loop {
        if stale(&generation) {
            return;
        }
        let dialed_host = http.host_router.sessionHost(&session_id);
        if let Some(host_id) = dialed_host.as_deref() {
            if let Some(status) = http.ws_host_status(host_id) {
                if status != "ready" {
                    ws_reconnect_sleep(&generation, my_gen, backoff_ms);
                    backoff_ms = (backoff_ms * 2).min(5000);
                    continue;
                }
            }
        }
        let ws_path = ws_host_path(dialed_host.as_deref());
        let (reader, mut writer) = match ws_connect_path(&http.addr, &http.token(), &ws_path) {
            Ok(pair) => pair,
            Err(e) => {
                if !stale(&generation) {
                    notify(&tx, tr_fmt_named(initial_locale(), "WS 连接失败: {e}（重试中）", &[("e", (e).to_string())]));
                }
                ws_reconnect_sleep(&generation, my_gen, backoff_ms);
                backoff_ms = (backoff_ms * 2).min(5000);
                continue;
            }
        };
        sub_seq += 1;
        let sub = json!({
            "type": "subscribe",
            "request_id": format!("gpui-sub-{sub_seq}"),
            "session_id": session_id,
            "agent_ids": known_agents.clone(),
        })
        .to_string();
        if let Err(e) = ws_send_text(&mut writer, &sub) {
            if !stale(&generation) {
                notify(&tx, tr_fmt_named(initial_locale(), "WS subscribe 发送失败: {e}（重试中）", &[("e", (e).to_string())]));
            }
            ws_reconnect_sleep(&generation, my_gen, backoff_ms);
            backoff_ms = (backoff_ms * 2).min(5000);
            continue;
        }
        let mut ws_reader = WsReader::new(reader);
        let mut last_activity = std::time::Instant::now();
        'read: loop {
            if stale(&generation) {
                return;
            }
            if http.host_router.sessionHost(&session_id) != dialed_host {
                break 'read;
            }
            match ws_reader.next_message() {
                Ok((opcode, payload)) => {
                    last_activity = std::time::Instant::now();
                    match opcode {
                    1 | 2 => {
                        backoff_ms = 1000;
                        if let Ok(text) = String::from_utf8(payload) {
                            if let Ok(mut value) = serde_json::from_str::<Value>(&text) {
                                if let Some(host_id) = dialed_host.as_deref() {
                                    if let Some(obj) = value.as_object_mut() {
                                        obj.insert(
                                            "host_id".to_string(),
                                            Value::String(host_id.to_string()),
                                        );
                                    }
                                }
                                fanout_pending_apply(&value, &session_id);
                                fanout_learn(&http, &value, dialed_host.as_deref());
                                if let Some(aid) = value
                                .get("agent_id")
                                .and_then(Value::as_str)
                                .filter(|s| !s.is_empty())
                                .map(|s| s.to_string())
                            {
                                if !known_agents.contains(&aid) && known_agents.len() < 128 {
                                    known_agents.push(aid);
                                    sub_seq += 1;
                                    let resub = json!({
                                        "type": "subscribe",
                                        "request_id": format!("gpui-sub-{sub_seq}"),
                                        "session_id": session_id,
                                        "agent_ids": known_agents.clone(),
                                    })
                                    .to_string();
                                    if let Err(e) = ws_send_text(&mut writer, &resub) {
                                        notify(&tx, tr_fmt_named(initial_locale(), "WS 重订阅失败: {e}", &[("e", (e).to_string())]));
                                        break 'read;
                                    }
                                }
                            }
                            if value.get("type").and_then(Value::as_str) == Some("response") {
                                let code = value.get("code").and_then(Value::as_i64).unwrap_or(-1);
                                if code == 0
                                    && !side
                                    && !stale(&generation)
                                    && value
                                        .get("request_id")
                                        .and_then(Value::as_str)
                                        .map(|id| id.starts_with("gpui-sub-"))
                                        .unwrap_or(false)
                                {
                                    let _ = tx.send(BackendMsg::InteractionsReset(session_id.clone()));
                                }
                                if code != 0 && !matches!(code, 40001 | 40401 | 40930) {
                                    if !stale(&generation) {
                                        notify(&tx, tr_fmt_named(initial_locale(), "WS 订阅失败 (code {code})，正在重试", &[("code", (code).to_string())]));
                                    }
                                    break 'read;
                                }
                            }
                            let frame_type = value
                                .get("type")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string();
                            let mut task_frame_handled = false;
                            if !side && !stale(&generation) {
                                match frame_type.as_str() {
                                    "task.list" => {
                                        let fsid = value
                                            .get("session_id")
                                            .and_then(Value::as_str)
                                            .filter(|s| !s.is_empty())
                                            .map(|s| s.to_string())
                                            .unwrap_or_else(|| session_id.clone());
                                        let fagent = value
                                            .get("agent_id")
                                            .and_then(Value::as_str)
                                            .filter(|s| !s.is_empty())
                                            .map(|s| s.to_string())
                                            .unwrap_or_else(|| "main".to_string());
                                        let rows: Vec<TaskRow> = value
                                            .get("tasks")
                                            .and_then(Value::as_array)
                                            .map(|arr| {
                                                arr.iter().filter_map(parse_task_row).collect()
                                            })
                                            .unwrap_or_default();
                                        let _ = tx.send(BackendMsg::TaskList(fsid, fagent, rows));
                                        task_frame_handled = true;
                                    }
                                    "task" => {
                                        if let Some(row) = parse_task_row(&value) {
                                            let fsid = value
                                                .get("session_id")
                                                .and_then(Value::as_str)
                                                .filter(|s| !s.is_empty())
                                                .map(|s| s.to_string())
                                                .unwrap_or_else(|| session_id.clone());
                                            let fagent = value
                                                .get("agent_id")
                                                .and_then(Value::as_str)
                                                .filter(|s| !s.is_empty())
                                                .map(|s| s.to_string())
                                                .unwrap_or_else(|| "main".to_string());
                                            let _ =
                                                tx.send(BackendMsg::TaskUpdated(fsid, fagent, row));
                                            task_frame_handled = true;
                                        }
                                    }
                                    "task.output" => {
                                        let fsid = value
                                            .get("session_id")
                                            .and_then(Value::as_str)
                                            .unwrap_or("")
                                            .to_string();
                                        let fagent = value
                                            .get("agent_id")
                                            .and_then(Value::as_str)
                                            .unwrap_or("")
                                            .to_string();
                                        let ftask = value
                                            .get("task_id")
                                            .and_then(Value::as_str)
                                            .unwrap_or("")
                                            .to_string();
                                        let foffset =
                                            value.get("offset").and_then(Value::as_i64);
                                        let ftext = value
                                            .get("text")
                                            .and_then(Value::as_str)
                                            .map(|s| s.to_string());
                                        if !fsid.is_empty()
                                            && !fagent.is_empty()
                                            && !ftask.is_empty()
                                        {
                                            if let (Some(off), Some(text)) = (foffset, ftext) {
                                                let _ = tx.send(BackendMsg::TaskOutput(
                                                    fsid, fagent, ftask, off, text,
                                                ));
                                                task_frame_handled = true;
                                            }
                                        }
                                    }
                                    _ => {}
                                }
                            }
                            if task_frame_handled {
                            } else if value.get("type").and_then(Value::as_str) == Some("ping") {
                                    let _ = ws_send_text(&mut writer, "{\"type\":\"pong\"}");
                                } else if !stale(&generation) {
                                    let _ = tx.send(if side {
                                        let frame_agent = value
                                            .get("agent_id")
                                            .and_then(Value::as_str)
                                            .unwrap_or("")
                                            .to_string();
                                        BackendMsg::SideWsFrame(
                                            session_id.clone(),
                                            frame_agent,
                                            value,
                                        )
                                    } else {
                                        BackendMsg::WsFrame(value)
                                    });
                                }
                            }
                        }
                    }
                    9 => {
                        if let Err(e) = ws_write_frame(&mut writer, 0xA, &payload) {
                            notify(&tx, tr_fmt_named(initial_locale(), "WS pong 发送失败: {e}", &[("e", (e).to_string())]));
                            break 'read;
                        }
                    }
                    8 => {
                        let code = if payload.len() >= 2 {
                            u16::from_be_bytes([payload[0], payload[1]])
                        } else {
                            1005
                        };
                        if code == 1008 {
                            notify(
                                &tx,
                                "WS 连接被服务端拒绝（1008），已停止重连；请检查登录状态".into(),
                            );
                            return;
                        }
                        break 'read;
                    }
                    _ => {}
                    }
                },
                Err(WsReadError::Idle) => {
                    if last_activity.elapsed() > std::time::Duration::from_secs(25) {
                        if !stale(&generation) {
                            notify(&tx, "WS 长时间无活动，正在重连".into());
                        }
                        break 'read;
                    }
                    continue 'read;
                }
                Err(e) => {
                    if stale(&generation) {
                        return;
                    }
                    notify(&tx, tr_fmt_named(initial_locale(), "WS 断开: {e}（重连中）", &[("e", (e).to_string())]));
                    break 'read;
                }
            }
        }
        if stale(&generation) {
            return;
        }
        notify(&tx, "WS 已断开，正在重连…".into());
        ws_reconnect_sleep(&generation, my_gen, backoff_ms);
        backoff_ms = (backoff_ms * 2).min(5000);
    }
}

fn ws_reconnect_sleep(generation: &Arc<AtomicU64>, my_gen: u64, total_ms: u64) {
    let jitter = (SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64 % 251)
        .unwrap_or(0)) as u64;
    let total_ms = total_ms + jitter;
    let mut slept: u64 = 0;
    while slept < total_ms {
        if generation.load(Ordering::SeqCst) != my_gen {
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
        slept += 100;
    }
}
fn ws_host_path(host_id: Option<&str>) -> String {
    match host_id {
        Some(id) if !id.is_empty() => format!(
            "/api/v1/hosts/{}/proxy/api/v1/ws",
            url_escape_segment(id)
        ),
        _ => "/api/v1/ws".to_string(),
    }
}

#[derive(Clone, Default)]
struct FanoutPending {
    approvals: std::collections::HashSet<String>,
    questions: std::collections::HashSet<String>,
}

fn fanout_pending_cell() -> &'static std::sync::Mutex<std::collections::HashMap<String, FanoutPending>>
{
    static CELL: OnceLock<
        std::sync::Mutex<std::collections::HashMap<String, FanoutPending>>,
    > = OnceLock::new();
    CELL.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

fn fanout_pending_set<'a>(
    entry: &'a mut FanoutPending,
    kind: &str,
) -> &'a mut std::collections::HashSet<String> {
    if kind == "approval" {
        &mut entry.approvals
    } else {
        &mut entry.questions
    }
}

fn fanout_pending_note(session_id: &str, interaction_id: &str, kind: &str, pending: bool) {
    if session_id.is_empty() || interaction_id.is_empty() {
        return;
    }
    if kind != "approval" && kind != "question" {
        return;
    }
    let mut map = tray_lock(fanout_pending_cell());
    if pending {
        fanout_pending_set(map.entry(session_id.to_string()).or_default(), kind)
            .insert(interaction_id.to_string());
    } else if let Some(entry) = map.get_mut(session_id) {
        fanout_pending_set(entry, kind).remove(interaction_id);
        if entry.approvals.is_empty() && entry.questions.is_empty() {
            map.remove(session_id);
        }
    }
}

fn fanout_pending_clear(session_id: &str) {
    if session_id.is_empty() {
        return;
    }
    tray_lock(fanout_pending_cell()).remove(session_id);
}

fn fanout_pending_counts(session_id: &str) -> Option<(u32, u32)> {
    let map = tray_lock(fanout_pending_cell());
    map.get(session_id)
        .map(|entry| (entry.approvals.len() as u32, entry.questions.len() as u32))
}

fn fanout_frame_session_id(frame: &Value) -> String {
    if let Some(payload) = frame.get("payload") {
        if let Some(sid) = payload.get("sessionId").and_then(Value::as_str) {
            if !sid.is_empty() {
                return sid.to_string();
            }
        }
    }
    frame
        .get("session_id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string()
}

fn fanout_pending_apply(frame: &Value, fallback_session: &str) {
    let ty = frame.get("type").and_then(Value::as_str).unwrap_or("");
    match ty {
        "interaction" => {
            let mut sid = frame
                .get("session_id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            if sid.is_empty() {
                sid = fallback_session.to_string();
            }
            let iid = frame
                .get("interaction_id")
                .and_then(Value::as_str)
                .unwrap_or("");
            let kind = frame.get("kind").and_then(Value::as_str).unwrap_or("");
            match frame.get("status").and_then(Value::as_str) {
                Some("pending") => fanout_pending_note(&sid, iid, kind, true),
                Some("ended") => fanout_pending_note(&sid, iid, kind, false),
                _ => {}
            }
        }
        "response" => {
            if frame.get("code").and_then(Value::as_i64) == Some(0) {
                fanout_pending_clear(fallback_session);
            }
        }
        "event.session.deleted" => {
            fanout_pending_clear(&fanout_frame_session_id(frame));
        }
        _ => {}
    }
}

fn fanout_learn(http: &Http, frame: &Value, dialed_host: Option<&str>) {
    http.host_router.learnFrame(
        frame,
        dialed_host,
        |f| fanout_frame_session_id(f),
    );
}

fn ws_connect(
    addr: &str,
    token: &str,
) -> Result<(BufReader<TcpStream>, TcpStream), String> {
    ws_connect_path(addr, token, "/api/v1/ws")
}

fn ws_connect_path(
    addr: &str,
    token: &str,
    path: &str,
) -> Result<(BufReader<TcpStream>, TcpStream), String> {
    if addr.contains(['\r', '\n']) || token.contains(['\r', '\n']) || path.contains(['\r', '\n']) {
        return Err("ws handshake: CR/LF in addr/token/path".to_string());
    }
    let stream = TcpStream::connect(addr).map_err(|e| format!("ws connect: {e}"))?;
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .map_err(|e| e.to_string())?;
    stream
        .set_write_timeout(Some(Duration::from_secs(10)))
        .map_err(|e| e.to_string())?;
    let mut writer = stream.try_clone().map_err(|e| e.to_string())?;
    let mut key_bytes = [0u8; 16];
    if getrandom::fill(&mut key_bytes).is_err() {
        let seed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64 ^ ((std::process::id() as u64) << 32))
            .unwrap_or(0x1234_5678);
        let mut x = seed | 1;
        for byte in &mut key_bytes {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            *byte = x as u8;
        }
    }
    let key = base64_encode(&key_bytes);
    let req = format!(
        "GET {path} HTTP/1.1\r\nHost: {addr}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\nSec-WebSocket-Protocol: kimi-code.bearer.{token}\r\nAuthorization: Bearer {token}\r\n\r\n"
    );
    writer.write_all(req.as_bytes()).map_err(|e| format!("ws handshake write: {e}"))?;
    writer.flush().map_err(|e| e.to_string())?;
    let mut reader = BufReader::new(stream);
    let mut status = String::new();
    reader.read_line(&mut status).map_err(|e| format!("ws handshake read: {e}"))?;
    let mut handshake_bytes = status.len();
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).map_err(|e| format!("ws handshake headers: {e}"))?;
        handshake_bytes += line.len();
        if handshake_bytes > 64 * 1024 {
            return Err("ws handshake: headers too large".to_string());
        }
        if line == "\r\n" || line == "\n" || line.is_empty() {
            break;
        }
    }
    if status.split_whitespace().nth(1) != Some("101") {
        return Err(format!("ws handshake rejected: {}", status.trim()));
    }
    reader
        .get_ref()
        .set_read_timeout(Some(Duration::from_millis(500)))
        .map_err(|e| e.to_string())?;
    Ok((reader, writer))
}

const WS_MAX_FRAME_BYTES: u64 = 16 * 1024 * 1024;

const WS_MAX_MESSAGE_BYTES: usize = 16 * 1024 * 1024;

enum WsReadError {
    Idle,
    MidFrame,
    Io(std::io::Error),
}

fn ws_read_exact_tracked(
    reader: &mut BufReader<TcpStream>,
    buf: &mut [u8],
    started: &mut bool,
) -> Result<(), WsReadError> {
    let mut filled = 0usize;
    while filled < buf.len() {
        match reader.read(&mut buf[filled..]) {
            Ok(0) => {
                return Err(WsReadError::Io(std::io::Error::new(
                    std::io::ErrorKind::UnexpectedEof,
                    "ws stream closed mid-frame",
                )));
            }
            Ok(n) => {
                filled += n;
                *started = true;
            }
            Err(e) if ws_is_timeout(&e) => {
                return Err(if filled > 0 || *started {
                    WsReadError::MidFrame
                } else {
                    WsReadError::Idle
                });
            }
            Err(e) => return Err(WsReadError::Io(e)),
        }
    }
    Ok(())
}

fn ws_read_frame_tracked(
    reader: &mut BufReader<TcpStream>,
    started: &mut bool,
) -> Result<(bool, u8, Vec<u8>), WsReadError> {
    let mut head = [0u8; 2];
    ws_read_exact_tracked(reader, &mut head, started)?;
    let fin = head[0] & 0x80 != 0;
    let opcode = head[0] & 0x0f;
    let masked = head[1] & 0x80 != 0;
    let mut len = (head[1] & 0x7f) as u64;
    if len == 126 {
        let mut b = [0u8; 2];
        ws_read_exact_tracked(reader, &mut b, started)?;
        len = u16::from_be_bytes(b) as u64;
    } else if len == 127 {
        let mut b = [0u8; 8];
        ws_read_exact_tracked(reader, &mut b, started)?;
        len = u64::from_be_bytes(b);
        if len >> 63 != 0 {
            return Err(WsReadError::Io(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "ws frame length MSB set",
            )));
        }
    }
    if len > WS_MAX_FRAME_BYTES {
        return Err(WsReadError::Io(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("ws frame too large: {len} bytes"),
        )));
    }
    let mask: Option<[u8; 4]> = if masked {
        let mut m = [0u8; 4];
        ws_read_exact_tracked(reader, &mut m, started)?;
        Some(m)
    } else {
        None
    };
    let mut payload = vec![0u8; len as usize];
    ws_read_exact_tracked(reader, &mut payload, started)?;
    if let Some(m) = mask {
        for (i, byte) in payload.iter_mut().enumerate() {
            *byte ^= m[i % 4];
        }
    }
    Ok((fin, opcode, payload))
}

struct WsReader {
    inner: BufReader<TcpStream>,
    frag_opcode: Option<u8>,
    frag_data: Vec<u8>,
    pending_control: Option<(u8, Vec<u8>)>,
}

fn ws_read_message(
    reader: &mut BufReader<TcpStream>,
) -> std::io::Result<(u8, Vec<u8>)> {
    let mut frag_opcode: Option<u8> = None;
    let mut data: Vec<u8> = Vec::new();
    loop {
        let mut started = false;
        let (fin, op, payload) = ws_read_frame_tracked(reader, &mut started).map_err(|e| match e {
            WsReadError::Io(inner) => inner,
            other => std::io::Error::new(std::io::ErrorKind::WouldBlock, other.to_string()),
        })?;
        match op {
            8 | 9 | 10 => {
                if frag_opcode.is_some() {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::InvalidData,
                        "ws control frame inside fragmented message (compat reader)",
                    ));
                }
                return Ok((op, payload));
            }
            1 | 2 => {
                if frag_opcode.is_some() {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::InvalidData,
                        "ws new data frame during fragmented message",
                    ));
                }
                if fin {
                    return Ok((op, payload));
                }
                frag_opcode = Some(op);
                data = payload;
            }
            0 => {
                let Some(frag_op) = frag_opcode else {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::InvalidData,
                        "ws continuation without start frame",
                    ));
                };
                data.extend(payload);
                if data.len() > WS_MAX_MESSAGE_BYTES {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::InvalidData,
                        "ws fragmented message too large",
                    ));
                }
                if fin {
                    return Ok((frag_op, data));
                }
            }
            _ => {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    format!("ws unknown opcode {op}"),
                ));
            }
        }
    }
}

fn ws_write_frame(writer: &mut TcpStream, opcode: u8, payload: &[u8]) -> std::io::Result<()> {
    let mut frame = Vec::with_capacity(payload.len() + 14);
    frame.push(0x80 | opcode);
    let len = payload.len();
    if len < 126 {
        frame.push(0x80 | len as u8);
    } else if len <= 0xffff {
        frame.push(0x80 | 126);
        frame.extend_from_slice(&(len as u16).to_be_bytes());
    } else {
        frame.push(0x80 | 127);
        frame.extend_from_slice(&(len as u64).to_be_bytes());
    }
    let mut mask = [0u8; 4];
    if getrandom::fill(&mut mask).is_err() {
        let seed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64 ^ ((std::process::id() as u64) << 32))
            .unwrap_or(0x9e37_79b9);
        mask = [(seed >> 24) as u8, (seed >> 16) as u8, (seed >> 8) as u8, seed as u8];
    }
    frame.extend_from_slice(&mask);
    frame.extend(payload.iter().enumerate().map(|(i, b)| b ^ mask[i % 4]));
    writer.write_all(&frame)?;
    writer.flush()
}

fn ws_send_text(writer: &mut TcpStream, text: &str) -> std::io::Result<()> {
    ws_write_frame(writer, 1, text.as_bytes())
}

fn ws_is_timeout(e: &std::io::Error) -> bool {
    e.kind() == std::io::ErrorKind::WouldBlock || e.kind() == std::io::ErrorKind::TimedOut
}

fn ws_thread(
    http: Http,
    session_id: String,
    agent_ids: Vec<String>,
    side: bool,
    generation: Arc<AtomicU64>,
    my_gen: u64,
    tx: Sender<BackendMsg>,
) {
    let stale = |c: &Arc<AtomicU64>| c.load(Ordering::SeqCst) != my_gen;
    let notify = |tx: &Sender<BackendMsg>, text: String| {
        let _ = tx.send(if side {
            BackendMsg::SideStatus(text)
        } else {
            BackendMsg::Status(text)
        });
    };
    // Reconnect with backoff until the generation is superseded (session
    // switch). After resubscribing the server replays the latest turns page,
    // which mergeLatestPage reconciles against the current view.
    let mut backoff_ms: u64 = 1000;
    let mut known_agents: Vec<String> = agent_ids.clone();
    let mut sub_seq: u64 = 0;
    loop {
        if stale(&generation) {
            return;
        }
        let dialed_host = http.host_router.sessionHost(&session_id);
        if let Some(host_id) = dialed_host.as_deref() {
            if let Some(status) = http.ws_host_status(host_id) {
                if status != "ready" {
                    ws_reconnect_sleep(&generation, my_gen, backoff_ms);
                    backoff_ms = (backoff_ms * 2).min(5000);
                    continue;
                }
            }
        }
        let ws_path = ws_host_path(dialed_host.as_deref());
        let (reader, mut writer) = match ws_connect_path(&http.addr, &http.token(), &ws_path) {
            Ok(pair) => pair,
            Err(e) => {
                if !stale(&generation) {
                    notify(&tx, tr_fmt_named(initial_locale(), "WS 连接失败: {e}（重试中）", &[("e", (e).to_string())]));
                }
                ws_reconnect_sleep(&generation, my_gen, backoff_ms);
                backoff_ms = (backoff_ms * 2).min(5000);
                continue;
            }
        };
        sub_seq += 1;
        let sub = json!({
            "type": "subscribe",
            "request_id": format!("gpui-sub-{sub_seq}"),
            "session_id": session_id,
            "agent_ids": known_agents.clone(),
        })
        .to_string();
        if let Err(e) = ws_send_text(&mut writer, &sub) {
            if !stale(&generation) {
                notify(&tx, tr_fmt_named(initial_locale(), "WS subscribe 发送失败: {e}（重试中）", &[("e", (e).to_string())]));
            }
            ws_reconnect_sleep(&generation, my_gen, backoff_ms);
            backoff_ms = (backoff_ms * 2).min(5000);
            continue;
        }
        let mut ws_reader = WsReader::new(reader);
        let mut last_activity = std::time::Instant::now();
        'read: loop {
            if stale(&generation) {
                return;
            }
            if http.host_router.sessionHost(&session_id) != dialed_host {
                break 'read;
            }
            match ws_reader.next_message() {
                Ok((opcode, payload)) => {
                    last_activity = std::time::Instant::now();
                    match opcode {
                    1 | 2 => {
                        backoff_ms = 1000;
                        if let Ok(text) = String::from_utf8(payload) {
                            if let Ok(mut value) = serde_json::from_str::<Value>(&text) {
                                if let Some(host_id) = dialed_host.as_deref() {
                                    if let Some(obj) = value.as_object_mut() {
                                        obj.insert(
                                            "host_id".to_string(),
                                            Value::String(host_id.to_string()),
                                        );
                                    }
                                }
                                fanout_pending_apply(&value, &session_id);
                                fanout_learn(&http, &value, dialed_host.as_deref());
                                if let Some(aid) = value
                                .get("agent_id")
                                .and_then(Value::as_str)
                                .filter(|s| !s.is_empty())
                                .map(|s| s.to_string())
                            {
                                if !known_agents.contains(&aid) && known_agents.len() < 128 {
                                    known_agents.push(aid);
                                    sub_seq += 1;
                                    let resub = json!({
                                        "type": "subscribe",
                                        "request_id": format!("gpui-sub-{sub_seq}"),
                                        "session_id": session_id,
                                        "agent_ids": known_agents.clone(),
                                    })
                                    .to_string();
                                    if let Err(e) = ws_send_text(&mut writer, &resub) {
                                        notify(&tx, tr_fmt_named(initial_locale(), "WS 重订阅失败: {e}", &[("e", (e).to_string())]));
                                        break 'read;
                                    }
                                }
                            }
                            if value.get("type").and_then(Value::as_str) == Some("response") {
                                let code = value.get("code").and_then(Value::as_i64).unwrap_or(-1);
                                if code == 0
                                    && !side
                                    && !stale(&generation)
                                    && value
                                        .get("request_id")
                                        .and_then(Value::as_str)
                                        .map(|id| id.starts_with("gpui-sub-"))
                                        .unwrap_or(false)
                                {
                                    let _ = tx.send(BackendMsg::InteractionsReset(session_id.clone()));
                                }
                                if code != 0 && !matches!(code, 40001 | 40401 | 40930) {
                                    if !stale(&generation) {
                                        notify(&tx, tr_fmt_named(initial_locale(), "WS 订阅失败 (code {code})，正在重试", &[("code", (code).to_string())]));
                                    }
                                    break 'read;
                                }
                            }
                            let frame_type = value
                                .get("type")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string();
                            let mut task_frame_handled = false;
                            if !side && !stale(&generation) {
                                match frame_type.as_str() {
                                    "task.list" => {
                                        let fsid = value
                                            .get("session_id")
                                            .and_then(Value::as_str)
                                            .filter(|s| !s.is_empty())
                                            .map(|s| s.to_string())
                                            .unwrap_or_else(|| session_id.clone());
                                        let fagent = value
                                            .get("agent_id")
                                            .and_then(Value::as_str)
                                            .filter(|s| !s.is_empty())
                                            .map(|s| s.to_string())
                                            .unwrap_or_else(|| "main".to_string());
                                        let rows: Vec<TaskRow> = value
                                            .get("tasks")
                                            .and_then(Value::as_array)
                                            .map(|arr| {
                                                arr.iter().filter_map(parse_task_row).collect()
                                            })
                                            .unwrap_or_default();
                                        let _ = tx.send(BackendMsg::TaskList(fsid, fagent, rows));
                                        task_frame_handled = true;
                                    }
                                    "task" => {
                                        if let Some(row) = parse_task_row(&value) {
                                            let fsid = value
                                                .get("session_id")
                                                .and_then(Value::as_str)
                                                .filter(|s| !s.is_empty())
                                                .map(|s| s.to_string())
                                                .unwrap_or_else(|| session_id.clone());
                                            let fagent = value
                                                .get("agent_id")
                                                .and_then(Value::as_str)
                                                .filter(|s| !s.is_empty())
                                                .map(|s| s.to_string())
                                                .unwrap_or_else(|| "main".to_string());
                                            let _ =
                                                tx.send(BackendMsg::TaskUpdated(fsid, fagent, row));
                                            task_frame_handled = true;
                                        }
                                    }
                                    "task.output" => {
                                        let fsid = value
                                            .get("session_id")
                                            .and_then(Value::as_str)
                                            .unwrap_or("")
                                            .to_string();
                                        let fagent = value
                                            .get("agent_id")
                                            .and_then(Value::as_str)
                                            .unwrap_or("")
                                            .to_string();
                                        let ftask = value
                                            .get("task_id")
                                            .and_then(Value::as_str)
                                            .unwrap_or("")
                                            .to_string();
                                        let foffset =
                                            value.get("offset").and_then(Value::as_i64);
                                        let ftext = value
                                            .get("text")
                                            .and_then(Value::as_str)
                                            .map(|s| s.to_string());
                                        if !fsid.is_empty()
                                            && !fagent.is_empty()
                                            && !ftask.is_empty()
                                        {
                                            if let (Some(off), Some(text)) = (foffset, ftext) {
                                                let _ = tx.send(BackendMsg::TaskOutput(
                                                    fsid, fagent, ftask, off, text,
                                                ));
                                                task_frame_handled = true;
                                            }
                                        }
                                    }
                                    _ => {}
                                }
                            }
                            if task_frame_handled {
                            } else if value.get("type").and_then(Value::as_str) == Some("ping") {
                                    let _ = ws_send_text(&mut writer, "{\"type\":\"pong\"}");
                                } else if !stale(&generation) {
                                    let _ = tx.send(if side {
                                        let frame_agent = value
                                            .get("agent_id")
                                            .and_then(Value::as_str)
                                            .unwrap_or("")
                                            .to_string();
                                        BackendMsg::SideWsFrame(
                                            session_id.clone(),
                                            frame_agent,
                                            value,
                                        )
                                    } else {
                                        BackendMsg::WsFrame(value)
                                    });
                                }
                            }
                        }
                    }
                    9 => {
                        if let Err(e) = ws_write_frame(&mut writer, 0xA, &payload) {
                            notify(&tx, tr_fmt_named(initial_locale(), "WS pong 发送失败: {e}", &[("e", (e).to_string())]));
                            break 'read;
                        }
                    }
                    8 => {
                        let code = if payload.len() >= 2 {
                            u16::from_be_bytes([payload[0], payload[1]])
                        } else {
                            1005
                        };
                        if code == 1008 {
                            notify(
                                &tx,
                                "WS 连接被服务端拒绝（1008），已停止重连；请检查登录状态".into(),
                            );
                            return;
                        }
                        break 'read;
                    }
                    _ => {}
                    }
                },
                Err(WsReadError::Idle) => {
                    if last_activity.elapsed() > std::time::Duration::from_secs(25) {
                        if !stale(&generation) {
                            notify(&tx, "WS 长时间无活动，正在重连".into());
                        }
                        break 'read;
                    }
                    continue 'read;
                }
                Err(e) => {
                    if stale(&generation) {
                        return;
                    }
                    notify(&tx, tr_fmt_named(initial_locale(), "WS 断开: {e}（重连中）", &[("e", (e).to_string())]));
                    break 'read;
                }
            }
        }
        if stale(&generation) {
            return;
        }
        notify(&tx, "WS 已断开，正在重连…".into());
        ws_reconnect_sleep(&generation, my_gen, backoff_ms);
        backoff_ms = (backoff_ms * 2).min(5000);
    }
}

fn ws_reconnect_sleep(generation: &Arc<AtomicU64>, my_gen: u64, total_ms: u64) {
    let jitter = (SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64 % 251)
        .unwrap_or(0)) as u64;
    let total_ms = total_ms + jitter;
    let mut slept: u64 = 0;
    while slept < total_ms {
        if generation.load(Ordering::SeqCst) != my_gen {
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
        slept += 100;
    }
}
