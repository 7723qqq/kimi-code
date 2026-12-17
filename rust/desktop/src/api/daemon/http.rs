/! HTTP transport of the KAP daemon API (frame parsing, chunked decoding, envelope).

const MAX_HTTP_RESPONSE_BYTES: usize = 64 * 1024 * 1024;

fn read_http_capped(stream: &TcpStream, limit: usize) -> Result<Vec<u8>, String> {
    let mut limited = stream
        .try_clone()
        .map_err(|e| format!("read: {e}"))?
        .take(limit as u64 + 1);
    let mut raw = Vec::new();
    limited
        .read_to_end(&mut raw)
        .map_err(|e| format!("read: {e}"))?;
    if raw.len() > limit {
        return Err(tr_fmt_named(initial_locale(), "HTTP 响应过大（上限 {limit} 字节）", &[("limit", (limit).to_string())]));
    }
    Ok(raw)
}

const MAX_DECHUNKED_BYTES: usize = 64 * 1024 * 1024;

fn dechunk_bytes(input: &[u8]) -> Result<Vec<u8>, String> {
    let mut out: Vec<u8> = Vec::new();
    let mut rest: &[u8] = input;
    loop {
        let Some(nl) = rest.windows(2).position(|w| w == b"\r\n") else {
            return Err("dechunk: missing chunk-size line".to_string());
        };
        let size_line = String::from_utf8_lossy(&rest[..nl]).into_owned();
        let size_str = size_line.split(';').next().unwrap_or("").trim();
        let size = usize::from_str_radix(size_str, 16)
            .map_err(|_| format!("dechunk: bad chunk size {size_line:?}"))?;
        if size == 0 {
            return Ok(out);
        }
        let start = nl + 2;
        let end = start
            .checked_add(size)
            .ok_or_else(|| "dechunk: chunk size overflow".to_string())?;
        if end + 2 > rest.len() {
            return Err("dechunk: truncated chunk".to_string());
        }
        if &rest[end..end + 2] != b"\r\n" {
            return Err("dechunk: chunk not CRLF-terminated".to_string());
        }
        out.extend_from_slice(&rest[start..end]);
        if out.len() > MAX_DECHUNKED_BYTES {
            return Err("dechunk: body too large".to_string());
        }
        rest = &rest[end + 2..];
    }
}

fn parse_envelope(text: &str) -> Result<Value, String> {
    parse_envelope_allow(text, &[])
}

fn parse_envelope_allow(text: &str, allow_codes: &[i64]) -> Result<Value, String> {
    let (head, rest) = text
        .split_once("\r\n\r\n")
        .ok_or_else(|| " malformed HTTP response".to_string())?;
    let status: u32 = head
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let body_text = if head.to_lowercase().contains("transfer-encoding: chunked") {
        dechunk(rest)?
    } else {
        rest.to_string()
    };
    if status == 204 && body_text.is_empty() {
        return Ok(Value::Null);
    }
    if !(200..300).contains(&status) {
        return Err(format!("HTTP {status}: {}", truncate(&body_text, 300)));
    }
    let value: Value = serde_json::from_str(&body_text).map_err(|e| format!("json: {e}"))?;
    let code = value.get("code").and_then(Value::as_i64).unwrap_or(0);
    if code != 0 && !allow_codes.contains(&code) {
        return Err(format!(
            "api code {code}: {}",
            value.get("msg").and_then(Value::as_str).unwrap_or("")
        ));
    }
    Ok(value.get("data").cloned().unwrap_or(Value::Null))
}

fn parse_envelope_detailed(text: &str) -> Result<Value, (i64, String, Value)> {
    let (head, rest) = text.split_once("\r\n\r\n").ok_or_else(|| {
        (0i64, "malformed HTTP response".to_string(), Value::Null)
    })?;
    let status: u32 = head
        .split_whitespace()
        .nth(1)
        .and_then(|x| x.parse().ok())
        .unwrap_or(0);
    let body_text = if head.to_lowercase().contains("transfer-encoding: chunked") {
        match dechunk(rest) {
            Ok(text) => text,
            Err(e) => return Err((status as i64, e, Value::Null)),
        }
    } else {
        rest.to_string()
    };
    if status == 204 && body_text.is_empty() {
        return Ok(Value::Null);
    }
    if !(200..300).contains(&status) {
        return Err((
            status as i64,
            format!("HTTP {status}: {}", truncate(&body_text, 300)),
            Value::Null,
        ));
    }
    let value: Value =
        serde_json::from_str(&body_text).map_err(|e| (0i64, format!("json: {e}"), Value::Null))?;
    let code = value.get("code").and_then(Value::as_i64).unwrap_or(0);
    if code != 0 {
        return Err((
            code,
            value
                .get("msg")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            value.get("details").cloned().unwrap_or(Value::Null),
        ));
    }
    Ok(value.get("data").cloned().unwrap_or(Value::Null))
}

const SESSION_OCCUPIED_CODE: i64 = 40931;

fn detailed_error_string(code: i64, msg: &str) -> String {
    if code == 0 || msg.starts_with("HTTP ") {
        msg.to_string()
    } else {
        format!("api code {code}: {msg}")
    }
}

fn occupied_holder_display(details: &Value) -> String {
    details
        .get("holder")
        .and_then(|h| {
            h.get("clientDisplayName")
                .or_else(|| h.get("client_display_name"))
                .and_then(Value::as_str)
        })
        .unwrap_or("")
        .to_string()
}

fn is_already_resolved_error(e: &str) -> bool {
    e.contains("api code 40902")
        || e.contains("\"code\":40902")
        || e.contains("\"code\": 40902")
}

fn dechunk(input: &str) -> Result<String, String> {
    let bytes = dechunk_bytes(input.as_bytes())?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        format!("{}…", s.chars().take(max).collect::<String>())
    }
}

const MAX_B64_DECODED_BYTES: usize = 32 * 1024 * 1024;

fn b64_decode(input: &str) -> Option<Vec<u8>> {
    fn val(c: u8) -> Option<u32> {
        match c {
            b'A'..=b'Z' => Some((c - b'A') as u32),
            b'a'..=b'z' => Some((c - b'a' + 26) as u32),
            b'0'..=b'9' => Some((c - b'0' + 52) as u32),
            b'+' | b'-' => Some(62),
            b'/' | b'_' => Some(63),
            b'=' => Some(64),
            _ => None,
        }
    }
    let mut bytes: Vec<u8> = input.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if bytes.is_empty() {
        return None;
    }
    match bytes.len() % 4 {
        0 => {}
        2 => bytes.extend_from_slice(b"=="),
        3 => bytes.push(b'='),
        _ => return None,
    }
    if bytes.len() / 4 * 3 > MAX_B64_DECODED_BYTES {
        return None;
    }
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len() * 3 / 4);
    let mut i = 0usize;
    while i + 4 <= bytes.len() {
        let is_last_quad = i + 4 >= bytes.len();
        let v0 = val(bytes[i])?;
        let v1 = val(bytes[i + 1])?;
        let v2 = val(bytes[i + 2])?;
        let v3 = val(bytes[i + 3])?;
        if v0 == 64 || v1 == 64 {
            return None;
        }
        if v2 == 64 && v3 != 64 {
            return None;
        }
        if (v2 == 64 || v3 == 64) && !is_last_quad {
            return None;
        }
        out.push(((v0 << 2) | (v1 >> 4)) as u8);
        if v2 != 64 {
            out.push((((v1 & 0xF) << 4) | (v2 >> 2)) as u8);
        }
        if v3 != 64 {
            out.push((((v2 & 0x3) << 6) | v3) as u8);
        }
        i += 4;
    }
    Some(out)
}

fn pretty_json(text: &str) -> String {
    match serde_json::from_str::<Value>(text) {
        Ok(v) => serde_json::to_string_pretty(&v).unwrap_or_else(|_| text.to_string()),
        Err(_) => text.to_string(),
    }
}

fn base64_encode(data: &[u8]) -> String {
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
const MAX_HTTP_RESPONSE_BYTES: usize = 64 * 1024 * 1024;

fn read_http_capped(stream: &TcpStream, limit: usize) -> Result<Vec<u8>, String> {
    let mut limited = stream
        .try_clone()
        .map_err(|e| format!("read: {e}"))?
        .take(limit as u64 + 1);
    let mut raw = Vec::new();
    limited
        .read_to_end(&mut raw)
        .map_err(|e| format!("read: {e}"))?;
    if raw.len() > limit {
        return Err(tr_fmt_named(initial_locale(), "HTTP 响应过大（上限 {limit} 字节）", &[("limit", (limit).to_string())]));
    }
    Ok(raw)
}

const MAX_DECHUNKED_BYTES: usize = 64 * 1024 * 1024;

fn dechunk_bytes(input: &[u8]) -> Result<Vec<u8>, String> {
    let mut out: Vec<u8> = Vec::new();
    let mut rest: &[u8] = input;
    loop {
        let Some(nl) = rest.windows(2).position(|w| w == b"\r\n") else {
            return Err("dechunk: missing chunk-size line".to_string());
        };
        let size_line = String::from_utf8_lossy(&rest[..nl]).into_owned();
        let size_str = size_line.split(';').next().unwrap_or("").trim();
        let size = usize::from_str_radix(size_str, 16)
            .map_err(|_| format!("dechunk: bad chunk size {size_line:?}"))?;
        if size == 0 {
            return Ok(out);
        }
        let start = nl + 2;
        let end = start
            .checked_add(size)
            .ok_or_else(|| "dechunk: chunk size overflow".to_string())?;
        if end + 2 > rest.len() {
            return Err("dechunk: truncated chunk".to_string());
        }
        if &rest[end..end + 2] != b"\r\n" {
            return Err("dechunk: chunk not CRLF-terminated".to_string());
        }
        out.extend_from_slice(&rest[start..end]);
        if out.len() > MAX_DECHUNKED_BYTES {
            return Err("dechunk: body too large".to_string());
        }
        rest = &rest[end + 2..];
    }
}

fn parse_envelope(text: &str) -> Result<Value, String> {
    parse_envelope_allow(text, &[])
}

fn parse_envelope_allow(text: &str, allow_codes: &[i64]) -> Result<Value, String> {
    let (head, rest) = text
        .split_once("\r\n\r\n")
        .ok_or_else(|| " malformed HTTP response".to_string())?;
    let status: u32 = head
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let body_text = if head.to_lowercase().contains("transfer-encoding: chunked") {
        dechunk(rest)?
    } else {
        rest.to_string()
    };
    if status == 204 && body_text.is_empty() {
        return Ok(Value::Null);
    }
    if !(200..300).contains(&status) {
        return Err(format!("HTTP {status}: {}", truncate(&body_text, 300)));
    }
    let value: Value = serde_json::from_str(&body_text).map_err(|e| format!("json: {e}"))?;
    let code = value.get("code").and_then(Value::as_i64).unwrap_or(0);
    if code != 0 && !allow_codes.contains(&code) {
        return Err(format!(
            "api code {code}: {}",
            value.get("msg").and_then(Value::as_str).unwrap_or("")
        ));
    }
    Ok(value.get("data").cloned().unwrap_or(Value::Null))
}

fn parse_envelope_detailed(text: &str) -> Result<Value, (i64, String, Value)> {
    let (head, rest) = text.split_once("\r\n\r\n").ok_or_else(|| {
        (0i64, "malformed HTTP response".to_string(), Value::Null)
    })?;
    let status: u32 = head
        .split_whitespace()
        .nth(1)
        .and_then(|x| x.parse().ok())
        .unwrap_or(0);
    let body_text = if head.to_lowercase().contains("transfer-encoding: chunked") {
        match dechunk(rest) {
            Ok(text) => text,
            Err(e) => return Err((status as i64, e, Value::Null)),
        }
    } else {
        rest.to_string()
    };
    if status == 204 && body_text.is_empty() {
        return Ok(Value::Null);
    }
    if !(200..300).contains(&status) {
        return Err((
            status as i64,
            format!("HTTP {status}: {}", truncate(&body_text, 300)),
            Value::Null,
        ));
    }
    let value: Value =
        serde_json::from_str(&body_text).map_err(|e| (0i64, format!("json: {e}"), Value::Null))?;
    let code = value.get("code").and_then(Value::as_i64).unwrap_or(0);
    if code != 0 {
        return Err((
            code,
            value
                .get("msg")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            value.get("details").cloned().unwrap_or(Value::Null),
        ));
    }
    Ok(value.get("data").cloned().unwrap_or(Value::Null))
}

const SESSION_OCCUPIED_CODE: i64 = 40931;

fn detailed_error_string(code: i64, msg: &str) -> String {
    if code == 0 || msg.starts_with("HTTP ") {
        msg.to_string()
    } else {
        format!("api code {code}: {msg}")
    }
}

fn occupied_holder_display(details: &Value) -> String {
    details
        .get("holder")
        .and_then(|h| {
            h.get("clientDisplayName")
                .or_else(|| h.get("client_display_name"))
                .and_then(Value::as_str)
        })
        .unwrap_or("")
        .to_string()
}

fn is_already_resolved_error(e: &str) -> bool {
    e.contains("api code 40902")
        || e.contains("\"code\":40902")
        || e.contains("\"code\": 40902")
}

fn dechunk(input: &str) -> Result<String, String> {
    let bytes = dechunk_bytes(input.as_bytes())?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        format!("{}…", s.chars().take(max).collect::<String>())
    }
}

const MAX_B64_DECODED_BYTES: usize = 32 * 1024 * 1024;

fn b64_decode(input: &str) -> Option<Vec<u8>> {
    fn val(c: u8) -> Option<u32> {
        match c {
            b'A'..=b'Z' => Some((c - b'A') as u32),
            b'a'..=b'z' => Some((c - b'a' + 26) as u32),
            b'0'..=b'9' => Some((c - b'0' + 52) as u32),
            b'+' | b'-' => Some(62),
            b'/' | b'_' => Some(63),
            b'=' => Some(64),
            _ => None,
        }
    }
    let mut bytes: Vec<u8> = input.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if bytes.is_empty() {
        return None;
    }
    match bytes.len() % 4 {
        0 => {}
        2 => bytes.extend_from_slice(b"=="),
        3 => bytes.push(b'='),
        _ => return None,
    }
    if bytes.len() / 4 * 3 > MAX_B64_DECODED_BYTES {
        return None;
    }
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len() * 3 / 4);
    let mut i = 0usize;
    while i + 4 <= bytes.len() {
        let is_last_quad = i + 4 >= bytes.len();
        let v0 = val(bytes[i])?;
        let v1 = val(bytes[i + 1])?;
        let v2 = val(bytes[i + 2])?;
        let v3 = val(bytes[i + 3])?;
        if v0 == 64 || v1 == 64 {
            return None;
        }
        if v2 == 64 && v3 != 64 {
            return None;
        }
        if (v2 == 64 || v3 == 64) && !is_last_quad {
            return None;
        }
        out.push(((v0 << 2) | (v1 >> 4)) as u8);
        if v2 != 64 {
            out.push((((v1 & 0xF) << 4) | (v2 >> 2)) as u8);
        }
        if v3 != 64 {
            out.push((((v2 & 0x3) << 6) | v3) as u8);
        }
        i += 4;
    }
    Some(out)
}

fn pretty_json(text: &str) -> String {
    match serde_json::from_str::<Value>(text) {
        Ok(v) => serde_json::to_string_pretty(&v).unwrap_or_else(|_| text.to_string()),
        Err(_) => text.to_string(),
    }
}

fn base64_encode(data: &[u8]) -> String {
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
