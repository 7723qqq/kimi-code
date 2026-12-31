//! Event websocket: subscribe, reconnect, host routing (daemon/ws.ts).

use crate::api::*;
use crate::prelude::*;
use crate::pathEncoding::*;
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
    if ty == "turns" || ty.starts_with("turn.") || ty.starts_with("item.") || ty == "turns.removed" {
        let sid = frame.get("session_id").and_then(Value::as_str).unwrap_or(fallback_session);
        let agent = frame.get("agent_id").and_then(Value::as_str).unwrap_or("main");
        session_snapshot_owner(sid, agent, "turns", true);
    }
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
            session_snapshot_owner(&sid, "", "interactions", true);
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
        "queue" => {
            let sid = frame.get("session_id").and_then(Value::as_str).unwrap_or(fallback_session);
            let agent = frame.get("agent_id").and_then(Value::as_str).unwrap_or("main");
            session_snapshot_owner(sid, agent, "queue", true);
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
    let address = std::net::ToSocketAddrs::to_socket_addrs(addr)
        .map_err(|e| format!("ws resolve: {e}"))?.next().ok_or("ws address has no endpoint")?;
    let stream = TcpStream::connect_timeout(&address, Duration::from_secs(5))
        .map_err(|e| format!("ws connect: {e}"))?;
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

    pub fn next_message(&mut self) -> Result<(u8, Vec<u8>), WsReadError> {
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

pub struct WsControlWorker {
    stop: Arc<AtomicBool>,
    socket: Arc<std::sync::Mutex<Option<TcpStream>>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl WsControlWorker {
    pub fn start(http: Http, tx: Sender<BackendMsg>) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let socket = Arc::new(std::sync::Mutex::new(None));
        let thread_stop = stop.clone();
        let thread_socket = socket.clone();
        let thread = std::thread::spawn(move || local_control_ws(http, tx, thread_stop, thread_socket));
        Self { stop, socket, thread: Some(thread) }
    }
}

impl Drop for WsControlWorker {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(socket) = tray_lock(&self.socket).take() {
            let _ = socket.shutdown(std::net::Shutdown::Both);
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn local_control_ws(
    http: Http,
    tx: Sender<BackendMsg>,
    stop: Arc<AtomicBool>,
    socket: Arc<std::sync::Mutex<Option<TcpStream>>>,
) {
    let mut retry_ms = 250u64;
    let mut connected_before = false;
    while !stop.load(Ordering::SeqCst) {
        if let Ok((reader, mut writer)) = ws_connect(&http.addr, &http.token()) {
            *tray_lock(&socket) = writer.try_clone().ok();
            if stop.load(Ordering::SeqCst) {
                break;
            }
            if tx.send(BackendMsg::WsFrame(json!({ "type": "client.connection", "connected": true }))).is_err() { return; }
            http.refresh_ws_hosts();
            if connected_before { send_sessions(&http, &tx); }
            connected_before = true;
            let mut reader = WsReader::new(reader);
            let mut last_activity = std::time::Instant::now();
            while !stop.load(Ordering::SeqCst) {
                match reader.next_message() {
                    Ok((9, payload)) => {
                        last_activity = std::time::Instant::now();
                        if ws_write_frame(&mut writer, 10, &payload).is_err() { break; }
                    }
                    Ok((1 | 2, payload)) => {
                        last_activity = std::time::Instant::now();
                        retry_ms = 250;
                        let Ok(value) = serde_json::from_slice::<Value>(&payload) else { continue; };
                        let ty = value.get("type").and_then(Value::as_str).unwrap_or("");
                        if ty == "ping" {
                            if ws_send_text(&mut writer, "{\"type\":\"pong\"}").is_err() { break; }
                        } else if ty.starts_with("event.") || matches!(ty, "ui_preferences" | "session.meta.updated") {
                            fanout_learn(&http, &value, None);
                            fanout_pending_apply(&value, "");
                            if ty == "event.host.changed" { send_sessions(&http, &tx); }
                            if tx.send(BackendMsg::WsFrame(value)).is_err() { return; }
                        }
                    }
                    Ok((8, payload)) => {
                        if payload.len() >= 2 && u16::from_be_bytes([payload[0], payload[1]]) == 1008 {
                            tray_lock(&socket).take();
                            let _ = tx.send(BackendMsg::WsFrame(json!({ "type": "client.connection", "connected": false })));
                            return;
                        }
                        break;
                    }
                    Ok(_) => {}
                    Err(WsReadError::Idle) if last_activity.elapsed() < Duration::from_secs(25) => {}
                    Err(_) => break,
                }
            }
            let _ = writer.shutdown(std::net::Shutdown::Both);
            tray_lock(&socket).take();
            if tx.send(BackendMsg::WsFrame(json!({ "type": "client.connection", "connected": false }))).is_err() { return; }
        }
        let deadline = std::time::Instant::now() + Duration::from_millis(retry_ms);
        while !stop.load(Ordering::SeqCst) && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(25));
        }
        retry_ms = (retry_ms * 2).min(5000);
    }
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
    let mut owner = SessionMessageOwner::new(&session_id, agent_ids.first().map(String::as_str).unwrap_or("main"));
    owner.generation = Some((generation.clone(), my_gen));
    let tx = SessionBackendSender::new(tx, Some(owner));
    let notify = |tx: &SessionBackendSender, text: String| {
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
        let dialed_host = http.host_router.ownerOf(&session_id);
        if let Some(host_id) = dialed_host.as_deref() {
            if http.ws_host_status(host_id).as_deref() != Some("ready") {
                ws_reconnect_sleep(&generation, my_gen, 100);
                continue;
            }
        }
        let host_revision = http.host_router.hostsRevision();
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
            if http.host_router.ownerOf(&session_id) != dialed_host
                || dialed_host.as_deref().is_some_and(|host| {
                    http.ws_host_status(host).as_deref() != Some("ready")
                        || http.host_router.hostsRevision() != host_revision
                })
            {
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
                                if stale(&generation) { return; }
                                if http.host_router.ownerOf(&session_id) != dialed_host
                                    || dialed_host.as_deref().is_some_and(|host| {
                                        http.ws_host_status(host).as_deref() != Some("ready")
                                            || http.host_router.hostsRevision() != host_revision
                                    }) { break 'read; }
                                let ty = value.get("type").and_then(Value::as_str).unwrap_or("");
                                if dialed_host.is_some() && ty == "event.host.changed" { continue; }
                                let frame_session = fanout_frame_session_id(&value);
                                if !ty.starts_with("event.") && !frame_session.is_empty()
                                    && frame_session != "__global__" && frame_session != session_id { continue; }
                                if !ty.starts_with("event.") && frame_session.is_empty() {
                                    value["session_id"] = json!(session_id);
                                }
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
                                        .map(|id| id == format!("gpui-sub-{sub_seq}"))
                                        .unwrap_or(false)
                                {
                                    fanout_pending_clear(&session_id);
                                    session_snapshot_owner(&session_id, "", "interactions", true);
                                    let _ = tx.send(BackendMsg::InteractionsReset(session_id.clone()));
                                }
                                if code != 0 && value.get("request_id").and_then(Value::as_str)
                                    == Some(format!("gpui-sub-{sub_seq}").as_str()) {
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
                                    let _ = tx.send(if side && !matches!(frame_type.as_str(), "interaction" | "queue") {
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
        let _ = writer.shutdown(std::net::Shutdown::Both);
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
        let task_path = ws_host_path(http.host_router.ownerOf(&session_id).as_deref());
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
                        if value.get("session_id").and_then(Value::as_str) != Some(session_id.as_str())
                            || value.get("agent_id").and_then(Value::as_str) != Some(agent_id.as_str())
                            || value.get("task_id").and_then(Value::as_str) != Some(task_id.as_str()) {
                            continue;
                        }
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
                Err(WsReadError::Idle) => continue,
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
            let dialed_host = http.host_router.ownerOf(&session_id);
            if dialed_host.as_deref().is_some_and(|host| http.ws_host_status(host).as_deref() != Some("ready")) {
                std::thread::sleep(Duration::from_millis(100));
                continue;
            }
            let host_revision = http.host_router.hostsRevision();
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
                if http.host_router.ownerOf(&session_id) != dialed_host
                    || dialed_host.as_deref().is_some_and(|host| {
                        http.ws_host_status(host).as_deref() != Some("ready")
                            || http.host_router.hostsRevision() != host_revision
                    }) {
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
                        if cancel.load(Ordering::SeqCst) { return; }
                        if http.host_router.ownerOf(&session_id) != dialed_host
                            || dialed_host.as_deref().is_some_and(|host| http.host_router.hostsRevision() != host_revision) {
                            break 'watch_read;
                        }
                        let ftype = value
                            .get("type")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        if matches!(ftype.as_str(), "task" | "task.output")
                            && (value.get("session_id").and_then(Value::as_str) != Some(session_id.as_str())
                                || value.get("agent_id").and_then(Value::as_str) != Some(agent_id.as_str())
                                || value.get("task_id").and_then(Value::as_str) != Some(task_id.as_str())) {
                            continue;
                        }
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
                    Err(WsReadError::MidFrame) => break 'watch_read,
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
    std::thread::spawn(move || ws_thread(http_ws, id, agent_ids, side, counter, gen, tx_ws));
}

fn task_output_key(session_id: &str, agent_id: &str, task_id: &str) -> String {
    format!("{session_id}\0{agent_id}\0{task_id}")
}

#[cfg(test)]
mod session_stream_tests {
    use super::*;
    use std::net::TcpListener;

    const WAIT: Duration = Duration::from_secs(8);

    fn loopback() -> (TcpListener, Http) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let http = Http {
            addr: listener.local_addr().unwrap().to_string(),
            token: Arc::new(std::sync::Mutex::new("stream-test-token".into())),
            token_from_file: false,
            host_router: Default::default(),
            session_hosts: Default::default(),
            ws_hosts: Default::default(),
        };
        (listener, http)
    }

    fn request(listener: &TcpListener) -> (TcpStream, String, Value) {
        let deadline = std::time::Instant::now() + WAIT;
        let mut stream = loop {
            match listener.accept() {
                Ok((stream, _)) => break stream,
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    assert!(std::time::Instant::now() < deadline, "loopback request timed out");
                    std::thread::sleep(Duration::from_millis(1));
                }
                Err(error) => panic!("accept: {error}"),
            }
        };
        stream.set_nonblocking(false).unwrap();
        stream.set_read_timeout(Some(WAIT)).unwrap();
        stream.set_write_timeout(Some(WAIT)).unwrap();
        let mut reader = BufReader::new(&mut stream);
        let mut first = String::new();
        reader.read_line(&mut first).unwrap();
        let path = first.split_whitespace().nth(1).unwrap().to_string();
        let mut length = 0usize;
        loop {
            let mut line = String::new();
            assert!(reader.read_line(&mut line).unwrap() > 0);
            if line == "\r\n" { break; }
            if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                length = value.trim().parse().unwrap();
            }
        }
        let mut body = vec![0; length];
        reader.read_exact(&mut body).unwrap();
        drop(reader);
        let body = if body.is_empty() { Value::Null } else { serde_json::from_slice(&body).unwrap() };
        (stream, path, body)
    }

    fn respond(mut stream: TcpStream, data: Value) {
        let body = json!({ "code": 0, "data": data }).to_string();
        write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
    }

    fn frame(stream: &mut TcpStream, value: Value) {
        let payload = value.to_string().into_bytes();
        let mut bytes = vec![0x81];
        if payload.len() < 126 {
            bytes.push(payload.len() as u8);
        } else {
            bytes.push(126);
            bytes.extend_from_slice(&(payload.len() as u16).to_be_bytes());
        }
        bytes.extend(payload);
        stream.write_all(&bytes).unwrap();
        stream.flush().unwrap();
    }

    fn until(mut condition: impl FnMut() -> bool) {
        let deadline = std::time::Instant::now() + WAIT;
        while !condition() {
            assert!(std::time::Instant::now() < deadline, "condition timed out");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn apply_owned(store: &mut SessionEventStore, rx: &Receiver<BackendMsg>, selected: &str) -> bool {
        let deadline = std::time::Instant::now() + WAIT;
        loop {
            match rx.recv_timeout(deadline.saturating_duration_since(std::time::Instant::now())).unwrap() {
                BackendMsg::Session(owner, message) => {
                    return store.accept(&owner, &message, Some(selected), "main");
                }
                _ => {}
            }
        }
    }

    #[core::prelude::v1::test]
    fn production_wait_keeps_multiple_interactions_owned_while_another_session_is_selected() {
        let (listener, http) = loopback();
        let server = std::thread::spawn(move || {
            let (stream, path, body) = request(&listener);
            assert_eq!(path, "/api/v1/sessions/wait-owner-a:wait");
            assert_eq!(body["timeout_ms"], 3000);
            respond(stream, json!({ "pending_interactions": [
                { "interaction_id": "approval-a", "kind": "approval", "agent_id": "worker", "request": { "tool_name": "Bash" } },
                { "interaction_id": "question-a", "kind": "question", "agent_id": "main", "request": { "questions": [] } }
            ] }));
        });
        let (tx, rx) = channel();
        poll_until_settled(&http, "wait-owner-a", &tx);
        let mut store = SessionEventStore::default();
        assert!(!apply_owned(&mut store, &rx, "wait-owner-b"));
        assert_eq!(store.sessions["wait-owner-a"].interactions.len(), 2);
        assert_eq!(store.sessions["wait-owner-a"].interactions[0].agent_id, "worker");
        assert!(!apply_owned(&mut store, &rx, "wait-owner-b"));
        assert!(!store.sessions.contains_key("wait-owner-b"));
        server.join().unwrap();
    }

    #[core::prelude::v1::test]
    fn production_wait_reconcile_queue_status_and_failure_all_retain_their_owner() {
        let (listener, http) = loopback();
        let server = std::thread::spawn(move || {
            let (stream, path, _) = request(&listener);
            assert!(path.ends_with("settled-owner:wait"));
            respond(stream, json!({ "session": { "activity": "idle" }, "pending_interactions": [] }));
            let (stream, path, _) = request(&listener);
            assert!(path.ends_with("/settled-owner/agents/main/turns?page_size=10"));
            respond(stream, json!({ "turns": [], "has_more": false }));
            let (stream, path, _) = request(&listener);
            assert!(path.ends_with("/settled-owner/prompts"));
            respond(stream, json!({ "queued": [{ "prompt_id": "queued-one", "content": [{ "type": "text", "text": "queued text" }] }] }));
            let (mut stream, path, _) = request(&listener);
            assert!(path.ends_with("failed-owner:wait"));
            let body = json!({ "code": 40401, "msg": "session unavailable" }).to_string();
            write!(stream, "HTTP/1.1 404 Not Found\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
        });
        let (tx, rx) = channel();
        poll_until_settled(&http, "settled-owner", &tx);
        let mut store = SessionEventStore::default();
        for _ in 0..4 { assert!(!apply_owned(&mut store, &rx, "selected-other")); }
        assert!(store.sessions["settled-owner"].views.contains_key("main"));
        assert_eq!(store.sessions["settled-owner"].queues["main"][0].id, "queued-one");
        poll_until_settled(&http, "failed-owner", &tx);
        let BackendMsg::Session(owner, error) = rx.recv_timeout(WAIT).unwrap() else { panic!("unowned failure"); };
        assert_eq!(owner.session_id, "failed-owner");
        assert!(matches!(error.as_ref(), BackendMsg::Failed(_)));
        assert!(!store.accept(&owner, &error, Some("selected-other"), "main"));
        server.join().unwrap();
    }

    #[core::prelude::v1::test]
    fn production_queue_snapshot_cannot_overwrite_a_newer_wire_snapshot() {
        let (listener, http) = loopback();
        let (started_tx, started_rx) = channel();
        let (release_tx, release_rx) = channel();
        let server = std::thread::spawn(move || {
            let (stream, _, _) = request(&listener);
            started_tx.send(()).unwrap();
            release_rx.recv_timeout(WAIT).unwrap();
            respond(stream, json!({ "queued": [{ "prompt_id": "old", "content": [{ "type": "text", "text": "old" }] }] }));
        });
        let (tx, rx) = channel();
        let fetch = std::thread::spawn(move || fetch_queued(&http, "queue-stale-owner", &tx));
        started_rx.recv_timeout(WAIT).unwrap();
        let newer = json!({ "type": "queue", "session_id": "queue-stale-owner", "agent_id": "main", "inputs": [
            { "prompt_id": "new", "content": [{ "type": "text", "text": "new" }] },
            { "prompt_id": "new", "content": [{ "type": "text", "text": "duplicate" }] }
        ], "canceled_prompt_ids": ["old", "new"] });
        fanout_pending_apply(&newer, "queue-stale-owner");
        let mut store = SessionEventStore::default();
        let owner = SessionMessageOwner::new("queue-stale-owner", "main");
        assert!(store.accept(&owner, &BackendMsg::WsFrame(newer), Some("queue-stale-owner"), "main"));
        release_tx.send(()).unwrap();
        fetch.join().unwrap();
        let BackendMsg::Session(old, message) = rx.recv_timeout(WAIT).unwrap() else { panic!("unowned queue"); };
        assert!(!store.accept(&old, &message, Some("queue-stale-owner"), "main"));
        assert_eq!(store.sessions["queue-stale-owner"].queues["main"].len(), 1);
        assert_eq!(store.sessions["queue-stale-owner"].queues["main"][0].id, "new");
        assert_eq!(store.sessions["queue-stale-owner"].canceled_prompt_ids["main"], ["old"]);
        server.join().unwrap();
    }

    fn upgrade(stream: &mut TcpStream) {
        stream.write_all(b"HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\r\n").unwrap();
        stream.flush().unwrap();
    }

    fn read_json(reader: &mut BufReader<TcpStream>) -> Value {
        let (opcode, bytes) = ws_read_message(reader).unwrap();
        assert_eq!(opcode, 1);
        serde_json::from_slice(&bytes).unwrap()
    }

    fn session_lists(listener: &TcpListener, session_id: &str) -> Option<TcpStream> {
        let mut pending_remote = None;
        let mut pages = 0;
        while pages < 2 {
            let (stream, path, _) = request(listener);
            if path == "/api/v1/hosts/dev/proxy/api/v1/ws" {
                assert!(pending_remote.is_none());
                pending_remote = Some(stream);
                continue;
            }
            assert!(path.starts_with("/api/v1/sessions?"), "unexpected path: {path}");
            respond(stream, json!({ "items": [{ "id": session_id, "host_id": "dev", "workspace_id": "remote-workspace" }] }));
            pages += 1;
        }
        pending_remote
    }

    fn drain_until(store: &mut SessionEventStore, rx: &Receiver<BackendMsg>, session_id: &str, mut complete: impl FnMut(&SessionEventStore) -> bool) {
        let deadline = std::time::Instant::now() + WAIT;
        while !complete(store) {
            let message = rx.recv_timeout(deadline.saturating_duration_since(std::time::Instant::now())).unwrap();
            if let BackendMsg::Session(owner, message) = message {
                store.accept(&owner, &message, Some(session_id), "main");
            }
        }
    }

    #[core::prelude::v1::test]
    fn production_local_control_recovers_remote_stream_and_replays_session_interactions_and_queues() {
        let (listener, http) = loopback();
        let session_id = "remote-stream-owner";
        http.host_router.setSessionHost(session_id, "dev");
        let (tx, rx) = channel();
        let control = WsControlWorker::start(http.clone(), tx.clone());
        let generation = Arc::new(AtomicU64::new(1));
        let stream_http = http.clone();
        let stream_generation = generation.clone();
        let stream_thread = std::thread::spawn(move || {
            ws_thread(stream_http, session_id.into(), vec!["main".into(), "worker".into()], false, stream_generation, 1, tx);
        });

        let (mut local, path, _) = request(&listener);
        assert_eq!(path, "/api/v1/ws");
        upgrade(&mut local);
        let (hosts, path, _) = request(&listener);
        assert_eq!(path, "/api/v1/hosts");
        respond(hosts, json!({ "items": [{ "id": "dev", "status": "ready" }] }));
        let (mut remote, path, _) = request(&listener);
        assert_eq!(path, "/api/v1/hosts/dev/proxy/api/v1/ws");
        upgrade(&mut remote);
        let mut remote_reader = BufReader::new(remote.try_clone().unwrap());
        let subscribed = read_json(&mut remote_reader);
        assert_eq!(subscribed["session_id"], session_id);
        assert_eq!(subscribed["agent_ids"], json!(["main", "worker"]));
        frame(&mut remote, json!({ "type": "response", "request_id": subscribed["request_id"], "code": 0 }));
        frame(&mut remote, json!({ "type": "interaction", "session_id": session_id, "agent_id": "worker", "interaction_id": "worker-approval", "kind": "approval", "status": "pending", "request": { "tool_name": "Bash" } }));
        frame(&mut remote, json!({ "type": "interaction", "session_id": session_id, "agent_id": "main", "interaction_id": "main-question", "kind": "question", "status": "pending", "request": { "questions": [] } }));
        frame(&mut remote, json!({ "type": "queue", "session_id": session_id, "agent_id": "main", "inputs": [{ "prompt_id": "from-other-client", "content": [{ "type": "text", "text": "live queue" }] }], "canceled_prompt_ids": ["canceled"] }));
        let mut store = SessionEventStore::default();
        drain_until(&mut store, &rx, session_id, |store| store.sessions.get(session_id).is_some_and(|state| {
            state.interactions.len() == 2 && state.queues.get("main").is_some_and(|rows| rows.len() == 1)
        }));
        assert_eq!(store.sessions[session_id].interactions[0].agent_id, "worker");
        assert_eq!(store.sessions[session_id].queues["main"][0].id, "from-other-client");
        assert_eq!(store.sessions[session_id].canceled_prompt_ids["main"], ["canceled"]);
        frame(&mut remote, json!({ "type": "event.host.changed", "payload": { "hosts": [] } }));
        frame(&mut remote, json!({ "type": "queue", "session_id": "unrelated-session", "agent_id": "main", "inputs": [] }));
        frame(&mut remote, json!({ "type": "ping" }));
        assert_eq!(read_json(&mut remote_reader)["type"], "pong");
        assert_eq!(http.host_router.hostStatus("dev").as_deref(), Some("ready"));
        assert!(!store.sessions.contains_key("unrelated-session"));

        frame(&mut local, json!({ "type": "event.host.changed", "payload": { "hosts": [{ "id": "dev", "status": "disconnected" }] } }));
        assert!(session_lists(&listener, session_id).is_none());
        until(|| http.host_router.hostStatus("dev").as_deref() == Some("disconnected"));
        assert!(ws_read_message(&mut remote_reader).is_err());
        frame(&mut local, json!({ "type": "event.host.changed", "payload": { "hosts": [{ "id": "dev", "status": "ready" }] } }));
        let mut restored = session_lists(&listener, session_id).unwrap_or_else(|| {
            let (stream, path, _) = request(&listener);
            assert_eq!(path, "/api/v1/hosts/dev/proxy/api/v1/ws");
            stream
        });
        upgrade(&mut restored);
        let mut restored_reader = BufReader::new(restored.try_clone().unwrap());
        let resubscribed = read_json(&mut restored_reader);
        assert_eq!(resubscribed["agent_ids"], json!(["main", "worker"]));
        assert_ne!(resubscribed["request_id"], subscribed["request_id"]);
        frame(&mut restored, json!({ "type": "response", "request_id": resubscribed["request_id"], "code": 0 }));
        frame(&mut restored, json!({ "type": "interaction", "session_id": session_id, "agent_id": "worker", "interaction_id": "replayed-approval", "kind": "approval", "status": "pending", "request": { "tool_name": "Read" } }));
        frame(&mut restored, json!({ "type": "queue", "session_id": session_id, "agent_id": "main", "inputs": [] }));
        drain_until(&mut store, &rx, session_id, |store| {
            let state = &store.sessions[session_id];
            state.interactions.len() == 1 && state.interactions[0].iid == "replayed-approval"
                && state.queues.get("main").is_some_and(Vec::is_empty)
        });
        frame(&mut restored, json!({ "type": "interaction", "session_id": session_id, "agent_id": "worker", "interaction_id": "replayed-approval", "kind": "approval", "status": "ended" }));
        drain_until(&mut store, &rx, session_id, |store| store.sessions[session_id].interactions.is_empty());

        local.shutdown(std::net::Shutdown::Both).unwrap();
        let (mut next_local, path, _) = request(&listener);
        assert_eq!(path, "/api/v1/ws");
        upgrade(&mut next_local);
        let (hosts, path, _) = request(&listener);
        assert_eq!(path, "/api/v1/hosts");
        respond(hosts, json!({ "items": [{ "id": "dev", "status": "ready" }] }));
        assert!(session_lists(&listener, session_id).is_none());
        drop(control);
        let mut next_local_reader = BufReader::new(next_local);
        assert!(ws_read_message(&mut next_local_reader).is_err());
        generation.fetch_add(1, Ordering::SeqCst);
        stream_thread.join().unwrap();
        assert!(ws_read_message(&mut restored_reader).is_err());
        assert!(matches!(listener.accept(), Err(error) if error.kind() == std::io::ErrorKind::WouldBlock));
    }

    #[core::prelude::v1::test]
    fn production_host_learning_preserves_local_authority_and_applies_empty_snapshots() {
        let router = hostRouting::HostRouter::default();
        assert!(!router.hostsKnown());
        router.learnFrame(&json!({ "type": "event.host.changed", "payload": { "hosts": [{ "id": "dev", "status": "ready" }] } }), None, fanout_frame_session_id);
        router.setSessionHost("remote", "dev");
        router.setWorkspaceHost("workspace", "dev");
        let revision = router.hostsRevision();
        router.learnFrame(&json!({ "type": "event.host.changed", "payload": { "hosts": [{ "id": "untrusted", "status": "ready" }] } }), Some("dev"), fanout_frame_session_id);
        assert_eq!(router.hostStatus("dev").as_deref(), Some("ready"));
        assert!(router.hostStatus("untrusted").is_none());
        assert_eq!(router.hostsRevision(), revision);
        router.learnFrame(&json!({ "type": "event.host.changed", "payload": { "hosts": [] } }), None, fanout_frame_session_id);
        assert!(router.hostsKnown());
        assert!(router.hostStatus("dev").is_none());
        assert!(router.ownerOf("remote").is_none());
        assert!(router.workspaceHost("workspace").is_none());
        router.learnFrame(&json!({ "type": "event.host.changed", "payload": { "hosts": [{ "id": "dev", "status": "ready" }] } }), None, fanout_frame_session_id);
        router.learnFrame(&json!({ "type": "event.session.created", "payload": { "session": { "id": "remote" } } }), Some("dev"), fanout_frame_session_id);
        assert_eq!(router.ownerOf("remote").as_deref(), Some("dev"));
    }

    #[core::prelude::v1::test]
    fn session_event_retention_bounds_sessions_views_queues_and_canceled_ids() {
        let mut store = SessionEventStore::default();
        for index in 0..65 {
            let owner = SessionMessageOwner::new(&format!("retention-session-{index}"), "main");
            store.record(&owner, &BackendMsg::Queued(vec![]));
        }
        assert_eq!(store.sessions.len(), 64);
        assert!(!store.sessions.contains_key("retention-session-0"));
        let main = SessionMessageOwner::new("retention-agents", "main");
        let page = json!({ "turns": [], "has_more": false });
        store.record(&main, &BackendMsg::AgentPage("main".into(), page.clone()));
        store.record(&main, &BackendMsg::Queued(vec![]));
        for index in 0..260 {
            let agent = format!("worker-{index}");
            let owner = SessionMessageOwner::new("retention-agents", &agent);
            store.record(&owner, &BackendMsg::SidePage(page.clone()));
            store.record(&owner, &BackendMsg::SideWsFrame("retention-agents".into(), agent.clone(), json!({
                "type": "queue", "session_id": "retention-agents", "agent_id": agent,
                "inputs": [], "canceled_prompt_ids": ["canceled"]
            })));
            let state = &store.sessions["retention-agents"];
            assert!(state.views.len() <= 128);
            assert!(state.queues.len() <= 128);
            assert!(state.canceled_prompt_ids.len() <= 128);
        }
        let state = &store.sessions["retention-agents"];
        assert!(state.views.contains_key("main"));
        assert!(state.views.contains_key("worker-259"));
        assert!(state.queues.contains_key("main"));
        assert!(state.queues.contains_key("worker-259"));
        assert_eq!(state.canceled_prompt_ids["worker-259"], ["canceled"]);
    }

    #[core::prelude::v1::test]
    fn context_request_construction_sequences_responses_and_errors_per_session_and_agent() {
        let first = UiCmd::RefreshContext("context-owner".into(), "main".into(), vec![], 0, 100, false);
        let first = first.message_owner(None).unwrap();
        let detail = UiCmd::FetchContextItem("context-owner".into(), "main".into(), "old-item".into());
        let detail = detail.message_owner(None).unwrap();
        let next = UiCmd::RefreshContext("context-owner".into(), "main".into(), vec!["user".into()], 0, 100, false);
        let next = next.message_owner(None).unwrap();
        let next_detail = UiCmd::FetchContextItem("context-owner".into(), "main".into(), "next-item".into());
        assert!(!first.is_live());
        assert!(!detail.is_live());
        assert!(next.is_live());
        assert!(next_detail.message_owner(None).unwrap().is_live());
        let mut store = SessionEventStore::default();
        assert!(!store.accept(&first, &BackendMsg::ContextFailed("old".into()), Some("context-owner"), "main"));
        assert!(!store.accept(&detail, &BackendMsg::ContextItemDetail(json!({ "id": "old-item" })), Some("context-owner"), "main"));
        assert!(!store.accept(&next, &BackendMsg::ContextFailed("main only".into()), Some("context-owner"), "worker"));
        assert!(!store.accept(&next, &BackendMsg::ContextFailed("owner only".into()), Some("other"), "main"));
        assert!(store.accept(&next, &BackendMsg::ContextFailed("current".into()), Some("context-owner"), "main"));
    }
}
