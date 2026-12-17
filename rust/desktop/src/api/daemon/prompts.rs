/! Prompt submission and attachment upload.

fn random_hex16() -> String {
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

fn http_is_network_error(err: &str) -> bool {
    err.starts_with("connect ")
        || err.starts_with("read:")
        || err.starts_with("write:")
}

fn submit_with_network_retry<F>(mut send: F) -> Result<Value, String>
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

fn prompt_submit_failed(data: &Value) -> bool {
    data.get("status").and_then(Value::as_str) == Some("failed")
}

fn skills_json(skills: &[(String, String, String)]) -> Value {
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

#[derive(Clone, Debug)]
struct UploadedFile {
    id: String,
    name: String,
    media_type: String,
    size: i64,
}

fn prompt_content_parts(text: &str, attachments: &[UploadedFile]) -> Value {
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

fn submit_prompt(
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
fn submit_prompt_for_queue_flush(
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

fn submit_side_prompt(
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

fn guess_media_type(path: &str) -> &'static str {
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

const MAX_UPLOAD_BYTES: u64 = 100 * 1024 * 1024;

fn upload_file(http: &Http, path: &str) -> Result<UploadedFile, String> {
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
fn random_hex16() -> String {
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

fn http_is_network_error(err: &str) -> bool {
    err.starts_with("connect ")
        || err.starts_with("read:")
        || err.starts_with("write:")
}

fn submit_with_network_retry<F>(mut send: F) -> Result<Value, String>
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

fn prompt_submit_failed(data: &Value) -> bool {
    data.get("status").and_then(Value::as_str) == Some("failed")
}

fn skills_json(skills: &[(String, String, String)]) -> Value {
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

#[derive(Clone, Debug)]
struct UploadedFile {
    id: String,
    name: String,
    media_type: String,
    size: i64,
}

fn prompt_content_parts(text: &str, attachments: &[UploadedFile]) -> Value {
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

fn submit_prompt(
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
fn submit_prompt_for_queue_flush(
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

fn submit_side_prompt(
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

fn guess_media_type(path: &str) -> &'static str {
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

const MAX_UPLOAD_BYTES: u64 = 100 * 1024 * 1024;

fn upload_file(http: &Http, path: &str) -> Result<UploadedFile, String> {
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
