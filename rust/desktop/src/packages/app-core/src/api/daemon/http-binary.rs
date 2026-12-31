use super::{client_header_block, detailed_error_string, Http, HttpCancellation, MAX_HTTP_RESPONSE_BYTES};
use std::io::{BufRead, BufReader, Read, Write};
use std::time::Duration;

const HEADER_LIMIT: usize = 64 * 1024;
const LINE_LIMIT: usize = 8 * 1024;
const ERROR_LIMIT: usize = 64 * 1024;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HttpBinaryOptions {
    pub prefix_bytes: Option<usize>,
    pub max_bytes: Option<usize>,
    pub no_store: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HttpBinaryResponse {
    pub bytes: Vec<u8>,
    pub mime: String,
    pub status: u16,
    pub headers: Vec<(String, String)>,
}

fn too_large(size: u64, limit: usize) -> String {
    format!("api code 41302: FileTooLargeError: file size {size} exceeds limit {limit}")
}

fn line(reader: &mut impl BufRead, budget: &mut usize) -> Result<String, String> {
    let mut bytes = Vec::new();
    loop {
        let available = reader.fill_buf().map_err(|error| format!("read: {error}"))?;
        if available.is_empty() { return Err("HTTP response ended inside a header or chunk line".into()); }
        let count = available.iter().position(|byte| *byte == b'\n').map_or(available.len(), |index| index + 1);
        if count > *budget || bytes.len().saturating_add(count) > LINE_LIMIT { return Err("HTTP response headers exceed their limit".into()); }
        bytes.extend_from_slice(&available[..count]);
        reader.consume(count);
        *budget -= count;
        if bytes.last() == Some(&b'\n') { break; }
    }
    if !bytes.ends_with(b"\r\n") { return Err("HTTP response line must end with CRLF".into()); }
    bytes.truncate(bytes.len() - 2);
    String::from_utf8(bytes).map_err(|_| "HTTP response contains an invalid header".into())
}

fn read_body(reader: &mut impl BufRead, headers: &[(String, String)], limit: usize, cancellation: &HttpCancellation) -> Result<Vec<u8>, String> {
    let mut length = None;
    let mut chunked = false;
    for (name, value) in headers {
        match name.as_str() {
            "content-length" => {
                let value = value.parse::<u64>().map_err(|_| "HTTP response has an invalid Content-Length")?;
                if length.is_some_and(|previous| previous != value) { return Err("HTTP response has conflicting Content-Length headers".into()); }
                length = Some(value);
            }
            "transfer-encoding" => {
                if chunked || !value.eq_ignore_ascii_case("chunked") { return Err("Unsupported HTTP transfer encoding".into()); }
                chunked = true;
            }
            "content-encoding" if !value.eq_ignore_ascii_case("identity") => return Err("Unexpected encoded binary HTTP response".into()),
            _ => {}
        }
    }
    if chunked && length.is_some() { return Err("HTTP response has ambiguous body framing".into()); }
    if length.is_some_and(|size| size > limit as u64) { return Err(too_large(length.unwrap_or(0), limit)); }
    let mut bytes = Vec::new();
    let mut buffer = [0u8; 16 * 1024];
    let mut remaining = if chunked { 0 } else { length.unwrap_or(u64::MAX) };
    let mut trailer_budget = HEADER_LIMIT;
    loop {
        cancellation.check()?;
        if chunked && remaining == 0 {
            let mut line_budget = LINE_LIMIT;
            let size = line(reader, &mut line_budget)?;
            let size = size.split(';').next().unwrap_or("");
            if size.is_empty() || !size.bytes().all(|byte| byte.is_ascii_hexdigit()) { return Err("HTTP response has an invalid chunk size".into()); }
            remaining = u64::from_str_radix(size, 16).map_err(|_| "HTTP chunk size overflow")?;
            if remaining == 0 {
                while !line(reader, &mut trailer_budget)?.is_empty() { cancellation.check()?; }
                break;
            }
        } else if !chunked && remaining == 0 { break; }
        let count = buffer.len().min(usize::try_from(remaining).unwrap_or(usize::MAX))
            .min(limit.saturating_sub(bytes.len()).saturating_add(1));
        let read = reader.read(&mut buffer[..count]).map_err(|error| format!("read: {error}"))?;
        if read == 0 {
            if chunked || length.is_some() { return Err("HTTP response body is truncated".into()); }
            break;
        }
        let size = bytes.len().checked_add(read).ok_or("Binary HTTP response size overflow")?;
        if size > limit { return Err(too_large(size as u64, limit)); }
        bytes.try_reserve(read).map_err(|_| "Binary HTTP response cannot be allocated")?;
        bytes.extend_from_slice(&buffer[..read]);
        remaining -= read as u64;
        if chunked && remaining == 0 {
            let mut delimiter = [0; 2];
            reader.read_exact(&mut delimiter).map_err(|error| format!("read chunk delimiter: {error}"))?;
            if delimiter != *b"\r\n" { return Err("HTTP chunk is missing its CRLF delimiter".into()); }
        }
    }
    cancellation.check()?;
    Ok(bytes)
}

fn receive(reader: &mut impl BufRead, options: HttpBinaryOptions, cancellation: &HttpCancellation, request_id: &str) -> Result<HttpBinaryResponse, String> {
    let mut budget = HEADER_LIMIT;
    let mut interim = 0;
    let (status, headers) = loop {
        let status_line = line(reader, &mut budget)?;
        let mut parts = status_line.splitn(3, ' ');
        if !matches!(parts.next(), Some("HTTP/1.1" | "HTTP/1.0")) { return Err("Invalid HTTP response version".into()); }
        let status = parts.next().and_then(|status| status.parse::<u16>().ok()).filter(|status| (100..=599).contains(status)).ok_or("Invalid HTTP response status")?;
        let mut headers = Vec::new();
        loop {
            let value = line(reader, &mut budget)?;
            if value.is_empty() { break; }
            let (name, value) = value.split_once(':').ok_or("Invalid HTTP response header")?;
            if name.is_empty() || !name.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&byte)) { return Err("Invalid HTTP response header name".into()); }
            let value = value.trim();
            if value.bytes().any(|byte| byte < 32 && byte != b'\t' || byte == 127) { return Err("Invalid HTTP response header value".into()); }
            headers.push((name.to_ascii_lowercase(), value.to_string()));
        }
        if (100..200).contains(&status) {
            interim += 1;
            if status == 101 || interim > 8 { return Err("Unsupported interim HTTP response".into()); }
            continue;
        }
        break (status, headers);
    };
    let success = (200..300).contains(&status);
    let limit = if success { options.prefix_bytes.or(options.max_bytes).unwrap_or(MAX_HTTP_RESPONSE_BYTES) } else { ERROR_LIMIT };
    let bytes = if matches!(status, 204 | 304) { Vec::new() } else { read_body(reader, &headers, limit, cancellation)? };
    let mime = headers.iter().find(|(name, _)| name == "content-type").map(|(_, value)| value.to_ascii_lowercase()).unwrap_or_default();
    let candidate = (bytes.len() <= ERROR_LIMIT).then(|| serde_json::from_slice::<serde_json::Value>(&bytes).ok()).flatten();
    let envelope = candidate.as_ref().filter(|value| !success || mime.contains("application/json")
        && value["code"].as_i64().is_some_and(|code| code != 0)
        && value.get("data").is_some_and(serde_json::Value::is_null)
        && value["request_id"].as_str() == Some(request_id));
    if let Some(envelope) = envelope {
        let code = envelope["code"].as_i64().unwrap_or(i64::from(status));
        if !success || code != 0 { return Err(detailed_error_string(code, envelope["msg"].as_str().unwrap_or("Binary HTTP request failed"))); }
    }
    if !success { return Err(format!("HTTP {status}")); }
    Ok(HttpBinaryResponse { bytes, mime, status, headers })
}

impl Http {
    pub fn request_binary(&self, path: &str, options: HttpBinaryOptions, cancellation: &HttpCancellation) -> Result<HttpBinaryResponse, String> {
        if options.prefix_bytes == Some(0) { return Err("Media prefix size must be a positive integer".into()); }
        if options.max_bytes == Some(0) { return Err("Media maximum size must be a positive integer".into()); }
        cancellation.check()?;
        self.refresh_token();
        let first = self.request_binary_once(path, options, cancellation);
        cancellation.check()?;
        let unauthorized = first.as_ref().err().is_some_and(|error| error.starts_with("HTTP 401") || error.starts_with("api code 40101"));
        if unauthorized && self.refresh_token() {
            cancellation.check()?;
            self.request_binary_once(path, options, cancellation)
        } else { first }
    }

    fn request_binary_once(&self, path: &str, options: HttpBinaryOptions, cancellation: &HttpCancellation) -> Result<HttpBinaryResponse, String> {
        let lifecycle = self.lifecycle();
        if let Some(lifecycle) = &lifecycle { lifecycle.check()?; }
        let stream = cancellation.connect(&self.addr, Duration::from_secs(30))?;
        let _request_registration = cancellation.register(&stream)?;
        let _lifecycle_registration = lifecycle.as_ref().map(|lifecycle| lifecycle.register(&stream)).transpose()?;
        stream.set_read_timeout(Some(Duration::from_secs(30))).map_err(|error| error.to_string())?;
        stream.set_write_timeout(Some(Duration::from_secs(30))).map_err(|error| error.to_string())?;
        let path = self.routed_path(path);
        if !path.starts_with('/') || path.bytes().any(|byte| byte <= 32 || byte == 127) || self.addr.chars().any(char::is_control) || self.token().chars().any(char::is_control) {
            return Err("Invalid binary HTTP request target or credentials".into());
        }
        let headers = client_header_block();
        let request_id = headers.lines().find_map(|line| line.strip_prefix("X-Request-Id: ")).ok_or("HTTP request identity is missing")?;
        let mut request = format!("GET {path} HTTP/1.1\r\nHost: {}\r\nAuthorization: Bearer {}\r\nConnection: close\r\nAccept: */*\r\nAccept-Encoding: identity\r\n{headers}", self.addr, self.token());
        if let Some(prefix) = options.prefix_bytes { request.push_str(&format!("Range: bytes=0-{}\r\n", prefix - 1)); }
        if options.no_store { request.push_str("Cache-Control: no-store\r\n"); }
        request.push_str("\r\n");
        let mut stream = stream;
        stream.write_all(request.as_bytes()).map_err(|error| format!("write: {error}"))?;
        let result = receive(&mut BufReader::new(&stream), options, cancellation, request_id);
        let _ = stream.shutdown(std::net::Shutdown::Both);
        cancellation.check()?;
        if let Some(lifecycle) = &lifecycle { lifecycle.check()?; }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn read(raw: &[u8], options: HttpBinaryOptions) -> Result<HttpBinaryResponse, String> {
        receive(&mut Cursor::new(raw), options, &HttpCancellation::default(), "request-1")
    }

    #[test]
    fn reads_fixed_chunked_and_unframed_binary_without_utf8_conversion() {
        let fixed = read(b"HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: 3\r\n\r\n\x00\xffx", HttpBinaryOptions::default()).unwrap();
        assert_eq!(fixed.bytes, [0, 255, b'x']);
        assert_eq!(fixed.mime, "image/png");
        assert_eq!(read(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\n\x00x\r\n1;ext=1\r\ny\r\n0\r\nX-End: yes\r\n\r\n", HttpBinaryOptions::default()).unwrap().bytes, b"\0xy");
        assert_eq!(read(b"HTTP/1.0 200 OK\r\n\r\nabc", HttpBinaryOptions::default()).unwrap().bytes, b"abc");
    }

    #[test]
    fn range_limits_stop_an_ignored_range_and_validate_transfer_framing() {
        let options = HttpBinaryOptions { prefix_bytes: Some(2), ..Default::default() };
        assert!(read(b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\nabc", options).unwrap_err().contains("41302"));
        assert!(read(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n0\r\n\r\n", options).unwrap_err().contains("41302"));
        for raw in [b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\nab".as_slice(), b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nContent-Length: 0\r\n\r\n0\r\n\r\n", b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nContent-Length: 3\r\n\r\nabc"] { assert!(read(raw, HttpBinaryOptions::default()).is_err()); }
    }

    #[test]
    fn file_json_is_preserved_and_only_request_owned_error_envelopes_fail() {
        let file = b"{\"code\":41302,\"msg\":\"sample\",\"data\":null,\"request_id\":\"other\"}";
        let response = [b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\r\n".as_slice(), file].concat();
        assert_eq!(read(&response, HttpBinaryOptions::default()).unwrap().bytes, file);
        let response = String::from_utf8(response).unwrap().replace("other", "request-1");
        assert!(read(response.as_bytes(), HttpBinaryOptions::default()).unwrap_err().starts_with("api code 41302:"));
    }
}
