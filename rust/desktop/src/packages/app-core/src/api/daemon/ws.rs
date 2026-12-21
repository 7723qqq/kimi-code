//! Event websocket: subscribe, reconnect, host routing (daemon/ws.ts).

use crate::api::*;
use crate::prelude::*;
use crate::prelude::*;
use crate::pathEncoding::*;
use crate::prelude::*;
use crate::prelude::*;
use crate::prelude::*;
use crate::hostRouting;

pub fn ws_host_path(host_id: Option<&str>) -> String {
    match host_id {
        Some(id) if !id.is_empty() => format!(
            "/api/v1/hosts/{}/proxy/api/v1/ws",
            url_escape_segment(id)
        ),
        _ => "/api/v1/ws".to_string(),
    }
}


#[derive(Clone, Default)]
pub struct FanoutPending {
    pub approvals: std::collections::HashSet<String>,
    pub questions: std::collections::HashSet<String>,
}

pub fn fanout_pending_cell() -> &'static std::sync::Mutex<std::collections::HashMap<String, FanoutPending>>
{
    static CELL: OnceLock<
        std::sync::Mutex<std::collections::HashMap<String, FanoutPending>>,
    > = OnceLock::new();
    CELL.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

pub fn fanout_pending_set<'a>(
    entry: &'a mut FanoutPending,
    kind: &str,
) -> &'a mut std::collections::HashSet<String> {
    if kind == "approval" {
        &mut entry.approvals
    } else {
        &mut entry.questions
    }
}

pub fn fanout_pending_note(session_id: &str, interaction_id: &str, kind: &str, pending: bool) {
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

pub fn fanout_pending_clear(session_id: &str) {
    if session_id.is_empty() {
        return;
    }
    tray_lock(fanout_pending_cell()).remove(session_id);
}

pub fn fanout_pending_counts(session_id: &str) -> Option<(u32, u32)> {
    let map = tray_lock(fanout_pending_cell());
    map.get(session_id)
        .map(|entry| (entry.approvals.len() as u32, entry.questions.len() as u32))
}

pub fn fanout_frame_session_id(frame: &Value) -> String {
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

pub fn fanout_pending_apply(frame: &Value, fallback_session: &str) {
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

pub fn fanout_learn(http: &Http, frame: &Value, dialed_host: Option<&str>) {
    http.host_router.learnFrame(
        frame,
        dialed_host,
        |f| fanout_frame_session_id(f),
    );
}

pub fn ws_connect(
    addr: &str,
    token: &str,
) -> Result<(BufReader<TcpStream>, TcpStream), String> {
    ws_connect_path(addr, token, "/api/v1/ws")
}

pub fn ws_connect_path(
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

pub const WS_MAX_FRAME_BYTES: u64 = 16 * 1024 * 1024;
pub const WS_MAX_MESSAGE_BYTES: usize = 16 * 1024 * 1024;

pub enum WsReadError {
    Idle,
    MidFrame,
    Io(std::io::Error),
}

impl std::fmt::Display for WsReadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            WsReadError::Idle => write!(f, "ws idle timeout"),
            WsReadError::MidFrame => write!(f, "ws read timeout mid-frame"),
            WsReadError::Io(e) => write!(f, "{e}"),
        }
    }
}

impl From<std::io::Error> for WsReadError {
    fn from(e: std::io::Error) -> Self {
        WsReadError::Io(e)
    }
}

pub fn ws_read_exact_tracked(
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

pub fn ws_read_frame_tracked(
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

pub struct WsReader {
    inner: BufReader<TcpStream>,
    frag_opcode: Option<u8>,
    frag_data: Vec<u8>,
    pending_control: Option<(u8, Vec<u8>)>,
}

impl WsReader {
    pub fn new(inner: BufReader<TcpStream>) -> Self {
        WsReader {
            inner,
            frag_opcode: None,
            frag_data: Vec::new(),
            pending_control: None,
        }
    }

    fn next_message(&mut self) -> Result<(u8, Vec<u8>), WsReadError> {
        if let Some(pending) = self.pending_control.take() {
            return Ok(pending);
        }
        loop {
            let mut started = false;
            let (fin, op, payload) = match ws_read_frame_tracked(&mut self.inner, &mut started) {
                Ok(frame) => frame,
                Err(WsReadError::Idle) if self.frag_opcode.is_some() => {
                    return Err(WsReadError::MidFrame);
                }
                Err(e) => return Err(e),
            };
            match op {
                8 | 9 | 10 => {
                    if !fin || payload.len() > 125 {
                        return Err(WsReadError::Io(std::io::Error::new(
                            std::io::ErrorKind::InvalidData,
                            "ws malformed control frame",
                        )));
                    }
                    if self.frag_opcode.is_some() {
                        if self.pending_control.is_none() {
                            self.pending_control = Some((op, payload));
                        }
                        continue;
                    }
                    return Ok((op, payload));
                }
                1 | 2 => {
                    if self.frag_opcode.is_some() {
                        return Err(WsReadError::Io(std::io::Error::new(
                            std::io::ErrorKind::InvalidData,
                            "ws new data frame during fragmented message",
                        )));
                    }
                    if fin {
                        return Ok((op, payload));
                    }
                    self.frag_opcode = Some(op);
                    self.frag_data = payload;
                }
                0 => {
                    let Some(frag_op) = self.frag_opcode else {
                        return Err(WsReadError::Io(std::io::Error::new(
                            std::io::ErrorKind::InvalidData,
                            "ws continuation without start frame",
                        )));
                    };
                    self.frag_data.extend(payload);
                    if self.frag_data.len() > WS_MAX_MESSAGE_BYTES {
                        return Err(WsReadError::Io(std::io::Error::new(
                            std::io::ErrorKind::InvalidData,
                            "ws fragmented message too large",
                        )));
                    }
                    if fin {
                        let data = std::mem::take(&mut self.frag_data);
                        self.frag_opcode = None;
                        return Ok((frag_op, data));
                    }
                }
                _ => {
                    return Err(WsReadError::Io(std::io::Error::new(
                        std::io::ErrorKind::InvalidData,
                        format!("ws unknown opcode {op}"),
                    )));
                }
            }
        }
    }
}

pub fn ws_read_message(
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

pub fn ws_write_frame(writer: &mut TcpStream, opcode: u8, payload: &[u8]) -> std::io::Result<()> {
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

pub fn ws_send_text(writer: &mut TcpStream, text: &str) -> std::io::Result<()> {
    ws_write_frame(writer, 1, text.as_bytes())
}

pub fn ws_is_timeout(e: &std::io::Error) -> bool {
    e.kind() == std::io::ErrorKind::WouldBlock || e.kind() == std::io::ErrorKind::TimedOut
}

pub fn ws_thread(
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

pub fn ws_reconnect_sleep(generation: &Arc<AtomicU64>, my_gen: u64, total_ms: u64) {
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

pub fn task_ws_seq() -> u64 {
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    SEQ.fetch_add(1, Ordering::SeqCst) + 1
}

pub fn spawn_task_command(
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

pub fn spawn_task_watch(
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

pub fn external_server_connect() -> Option<Result<Http, String>> {
    let raw = std::env::var("KIMI_SERVER_URL").ok()?;
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    Some(external_server_connect_inner(trimmed))
}

pub fn external_server_connect_inner(value: &str) -> Result<Http, String> {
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
        session_hosts: Arc::new(std::sync::Mutex::new(std::collections::HashMap::new())),
        ws_hosts: Arc::new(std::sync::Mutex::new(std::collections::HashMap::new())),
    })
}

pub fn continue_pending_sessions(http: Http) {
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


pub fn discovered_agent_ids(http: &Http, session_id: &str) -> Vec<String> {
    let mut ids: Vec<String> = vec!["main".to_string()];
    if let Ok(data) = http.request("GET", &format!("/api/v1/sessions/{session_id}"), None) {
        http.remember_session_host(
            session_id,
            data.get("host_id")
                .or_else(|| data.get("hostId"))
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

pub fn spawn_super_events(http: &Http, generation: &Arc<AtomicU64>, tx: &Sender<BackendMsg>) {
    let gen = generation.fetch_add(1, Ordering::SeqCst) + 1;
    let addr = http.addr.clone();
    let token = http.token();
    let counter = generation.clone();
    let tx_ev = tx.clone();
    std::thread::spawn(move || {
        // The WS snapshot stream yields no frames from the desktop backend
        // in this environment (verified with Bun and Node clients: connect
        // then abnormal close), while the SSE endpoint streams snapshots
        // immediately. Read SSE here; frame semantics mirror the WS ones.
        let stale = |c: &Arc<AtomicU64>| c.load(Ordering::SeqCst) != gen;
        let mut backoff_ms: u64 = 1000;
        loop {
            if stale(&counter) {
                return;
            }
            let connected = (|| -> Result<(), String> {
                let mut stream = TcpStream::connect(&addr)
                    .map_err(|e| format!("sse connect: {e}"))?;
                stream
                    .set_read_timeout(Some(Duration::from_millis(500)))
                    .map_err(|e| e.to_string())?;
                let req = format!(
                    "GET /api/v1/superagent/events HTTP/1.0\r\nHost: {addr}\r\nAuthorization: Bearer {token}\r\nAccept: text/event-stream\r\n\r\n\r\n"
                );
                stream
                    .write_all(req.as_bytes())
                    .map_err(|e| format!("sse write: {e}"))?;
                let mut reader = BufReader::new(stream);
                let mut status = String::new();
                loop {
                    match reader.read_line(&mut status) {
                        Ok(_) => break,
                        Err(e) if ws_is_timeout(&e) => {
                            if stale(&counter) {
                                return Ok(());
                            }
                            continue;
                        }
                        Err(e) => return Err(format!("sse read: {e}")),
                    }
                }
                if !status.contains("200") {
                    let mut rest = String::new();
                    let deadline = std::time::Instant::now() + Duration::from_secs(10);
                    loop {
                        let mut line = String::new();
                        match reader.read_line(&mut line) {
                            Ok(0) => break,
                            Ok(_) => {
                                rest.push_str(&line);
                                if rest.contains("40423") {
                                    let _ = tx_ev.send(BackendMsg::SuperUnavailable);
                                    return Err("SUPER_UNAVAILABLE".to_string());
                                }
                                if rest.len() > 8192 {
                                    break;
                                }
                            }
                            Err(e) if ws_is_timeout(&e) => {
                                if stale(&counter) {
                                    return Ok(());
                                }
                                if std::time::Instant::now() >= deadline {
                                    break;
                                }
                                continue;
                            }
                            Err(_) => break,
                        }
                    }
                    return Err(format!("sse status: {status} {}", rest.trim()));
                }
                // Consume headers.
                let mut header_bytes = 0usize;
                loop {
                    let mut line = String::new();
                    match reader.read_line(&mut line) {
                        Ok(0) => return Err("sse closed during headers".to_string()),
                        Ok(_) => {
                            header_bytes += line.len();
                            if header_bytes > 64 * 1024 {
                                return Err("sse headers too large".to_string());
                            }
                            if line == "\r\n" || line == "\n" {
                                break;
                            }
                        }
                        Err(e) if ws_is_timeout(&e) => {
                            if stale(&counter) {
                                return Ok(());
                            }
                            continue;
                        }
                        Err(e) => return Err(format!("sse headers: {e}")),
                    }
                }
                let mut event_name = String::new();
                let mut data_buf = String::new();
                let mut parse_failures: u64 = 0;
                loop {
                    if stale(&counter) {
                        return Ok(());
                    }
                    let mut line = String::new();
                    match reader.read_line(&mut line) {
                        Ok(0) => return Err("sse closed".to_string()),
                        Ok(_) => {
                            let trimmed = line.trim_end_matches(['\r', '\n']);
                            if trimmed.is_empty() {
                                if !data_buf.is_empty() {
                                    match serde_json::from_str::<Value>(&data_buf) {
                                        Ok(value) => {
                                            match event_name.as_str() {
                                                "superagent.attention" => {
                                                    let _ = tx_ev.send(BackendMsg::SuperAttention(value));
                                                }
                                                _ => {
                                                    let _ = tx_ev.send(BackendMsg::SuperSnapshot(value));
                                                }
                                            }
                                        }
                                        Err(_) => {
                                            parse_failures += 1;
                                            if parse_failures == 1 {
                                                let _ = tx_ev.send(BackendMsg::Status(
                                                    "superagent 事件解析失败，已丢弃该事件".into(),
                                                ));
                                            }
                                        }
                                    }
                                    data_buf.clear();
                                    event_name.clear();
                                }
                                continue;
                            }
                            if let Some(rest) = trimmed.strip_prefix("event:") {
                                event_name = rest.trim().to_string();
                            } else if let Some(rest) = trimmed.strip_prefix("data:") {
                                if !data_buf.is_empty() {
                                    data_buf.push('\n');
                                }
                                data_buf.push_str(rest.strip_prefix(' ').unwrap_or(rest));
                                if data_buf.len() > 8 * 1024 * 1024 {
                                    return Err("sse event too large".to_string());
                                }
                            }
                        }
                        Err(e) if ws_is_timeout(&e) => {
                            if line.len() > 8 * 1024 * 1024 {
                                return Err("sse line too large".to_string());
                            }
                            continue;
                        }
                        Err(e) => return Err(format!("sse read: {e}")),
                    }
                }
            })();
            if stale(&counter) {
                return;
            }
            if let Err(e) = &connected {
                if e == "SUPER_UNAVAILABLE" {
                    return;
                }
            }
            if connected.is_ok() {
                backoff_ms = 1000;
            }
            ws_reconnect_sleep(&counter, gen, backoff_ms);
            backoff_ms = (backoff_ms * 2).min(5000);
        }
    });
}

pub fn spawn_ws_for(
    http: &Http,
    generation: &Arc<AtomicU64>,
    session_id: &str,
    tx: &Sender<BackendMsg>,
) {
    spawn_ws_for_agent(
        http,
        generation,
        session_id,
        vec!["main".to_string()],
        false,
        tx,
    );
}

pub fn spawn_ws_for_agent(
    http: &Http,
    generation: &Arc<AtomicU64>,
    session_id: &str,
    agent_ids: Vec<String>,
    side: bool,
    tx: &Sender<BackendMsg>,
) {
    let gen = generation.fetch_add(1, Ordering::SeqCst) + 1;
    let counter = generation.clone();
    let tx_ws = tx.clone();
    let id = session_id.to_string();
    let http_ws = http.clone();
    let http_refresh = http.clone();
    std::thread::spawn(move || http_refresh.refresh_ws_hosts());
    std::thread::spawn(move || ws_thread(http_ws, id, agent_ids, side, counter, gen, tx_ws));
}
