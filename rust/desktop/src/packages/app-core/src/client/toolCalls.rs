//! Port of `packages/app-core/src/client/toolCalls.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_core::src::api::types::{AppApprovalRequest, AppTask};
use crate::packages::app_core::src::client::diff_lines::{
    build_diff_lines, build_verbatim_diff_lines, build_whole_file_diff_lines, DiffViewLine,
    DiffViewLineKind,
};
use crate::packages::app_core::src::client::types::{AgentMember, ToolMedia};

use crate::packages::app_core::src::lib::normalize_tool_name::normalize_tool_name;
use crate::packages::app_core::src::lib::shell_danger::detect_shell_danger;
use crate::prelude::*;
use serde_json::Map;

pub const TS_SOURCE: &str = "packages/app-core/src/client/toolCalls.ts";
pub const TS_LINES: usize = 627;

pub const TS_FUNCTIONS: &[&str] = &[
    "normalizeToolMedia",
    "withReadMediaDetails",
    "toolResultText",
    "normalizeToolOutput",
    "agentIdFromOutput",
    "toAgentMember",
    "buildApprovalBlock",
    "parsePlanSavedPath",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("normalizeToolMedia", "function"),
    ("withReadMediaDetails", "function"),
    ("toolResultText", "function"),
    ("normalizeToolOutput", "function"),
    ("agentIdFromOutput", "function"),
    ("toAgentMember", "function"),
    ("buildApprovalBlock", "function"),
    ("parsePlanSavedPath", "function"),
];

const CAPTION_OPENING: &str = "<system>Image compressed to fit model limits:";
const CAPTION_CLOSING: &str = "</system>";

fn is_js_space(ch: char) -> bool {
    ch.is_whitespace()
}

fn skip_ws(text: &str, mut index: usize) -> usize {
    while index < text.len() {
        let Some(ch) = text[index..].chars().next() else {
            break;
        };
        if !is_js_space(ch) {
            break;
        }
        index += ch.len_utf8();
    }
    index
}

fn starts_with_ci(text: &str, index: usize, needle: &str) -> bool {
    index <= text.len()
        && text.len() - index >= needle.len()
        && text.as_bytes()[index..index + needle.len()].eq_ignore_ascii_case(needle.as_bytes())
}

fn find_ci_from(text: &str, needle: &str, start: usize) -> Option<usize> {
    if start >= text.len() {
        return None;
    }
    let lower = text.to_ascii_lowercase();
    let needle = needle.to_ascii_lowercase();
    lower[start..].find(&needle).map(|found| start + found)
}

fn find_ci(text: &str, needle: &str) -> Option<usize> {
    find_ci_from(text, needle, 0)
}

fn parse_digits(text: &str, mut index: usize) -> Option<(String, usize)> {
    let start = index;
    let bytes = text.as_bytes();
    while index < bytes.len() && bytes[index].is_ascii_digit() {
        index += 1;
    }
    if index == start {
        None
    } else {
        Some((text[start..index].to_string(), index))
    }
}

fn is_ascii_word_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

fn is_word_boundary_before(text: &str, index: usize) -> bool {
    match text[..index].chars().next_back() {
        Some(ch) if ch.is_ascii() => !is_ascii_word_byte(ch as u8),
        Some(_) => true,
        None => true,
    }
}

fn is_read_media_tool(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    let Some(rest) = lower.strip_prefix("read") else {
        return false;
    };
    let rest = rest
        .strip_prefix('-')
        .or_else(|| rest.strip_prefix('_'))
        .unwrap_or(rest);
    rest == "media" || rest == "mediafile"
}

fn parse_data_url(text: &str) -> Option<(String, String)> {
    let rest = text.strip_prefix("data:")?;
    let marker = rest.find(";base64,")?;
    let mime = &rest[..marker];
    if mime.is_empty() || mime.contains(';') {
        return None;
    }
    let payload = &rest[marker + ";base64,".len()..];
    Some((mime.to_string(), payload.to_string()))
}

fn parse_media_path_tag_exact(text: &str) -> Option<(String, String)> {
    let rest = text.strip_prefix('<')?;
    let kind = ["image", "video", "audio"]
        .into_iter()
        .find(|kind| rest.starts_with(kind))?;
    let after_kind = &rest[kind.len()..];
    let ws_end = skip_ws(after_kind, 0);
    if ws_end == 0 {
        return None;
    }
    let rest = after_kind[ws_end..].strip_prefix("path=\"")?;
    let quote = rest.find('"')?;
    let path = &rest[..quote];
    if path.is_empty() {
        return None;
    }
    if &rest[quote + 1..] != ">" {
        return None;
    }
    Some((kind.to_string(), path.to_string()))
}

fn parse_media_path_in_text(text: &str) -> Option<String> {
    let mut start = 0usize;
    while let Some(found) = text[start..].find('<') {
        let at = start + found;
        let rest = &text[at + 1..];
        if let Some(kind) = ["image", "video", "audio"]
            .into_iter()
            .find(|kind| rest.starts_with(kind))
        {
            let after_kind = &rest[kind.len()..];
            let ws_end = skip_ws(after_kind, 0);
            if ws_end > 0 {
                if let Some(after_path) = after_kind[ws_end..].strip_prefix("path=\"") {
                    if let Some(quote) = after_path.find('"') {
                        if quote > 0 && after_path[quote + 1..].starts_with('>') {
                            return Some(after_path[..quote].to_string());
                        }
                    }
                }
            }
        }
        start = at + 1;
    }
    None
}

fn is_media_wrapper_only(text: &str) -> bool {
    let Some(rest) = text.strip_prefix('<') else {
        return false;
    };
    let Some(kind) = ["image", "video", "audio"]
        .into_iter()
        .find(|kind| rest.starts_with(kind))
    else {
        return false;
    };
    let after_kind = &rest[kind.len()..];
    let ws_end = skip_ws(after_kind, 0);
    if ws_end == 0 {
        return false;
    }
    let Some(after_path) = after_kind[ws_end..].strip_prefix("path=\"") else {
        return false;
    };
    let Some(quote) = after_path.find('"') else {
        return false;
    };
    let Some(after_tag) = after_path[quote + 1..].strip_prefix('>') else {
        return false;
    };
    let after_ws = skip_ws(after_tag, 0);
    let tail = &after_tag[after_ws..];
    tail.is_empty() || tail == format!("</{kind}>")
}

fn parse_system_mime(text: &str) -> Option<String> {
    let mut from = 0usize;
    while let Some(found) = find_ci_from(text, "mime type:", from) {
        let mut index = skip_ws(text, found + "mime type:".len());
        let start = index;
        while index < text.len() {
            let ch = text[index..].chars().next()?;
            if ch == '.' || is_js_space(ch) {
                break;
            }
            index += ch.len_utf8();
        }
        if index > start {
            return Some(text[start..index].to_string());
        }
        from = found + 1;
    }
    None
}

fn parse_system_size(text: &str) -> Option<String> {
    let mut from = 0usize;
    while let Some(found) = find_ci_from(text, "size:", from) {
        let index = skip_ws(text, found + "size:".len());
        if let Some((digits, after)) = parse_digits(text, index) {
            let after = skip_ws(text, after);
            if starts_with_ci(text, after, "bytes") {
                return Some(digits);
            }
        }
        from = found + 1;
    }
    None
}

fn parse_original_dimensions(text: &str) -> Option<(String, String)> {
    let mut from = 0usize;
    while let Some(found) = find_ci_from(text, "original dimensions:", from) {
        let index = skip_ws(text, found + "original dimensions:".len());
        if let Some((width, after_w)) = parse_digits(text, index) {
            if text[after_w..].starts_with('x') {
                if let Some((height, after_h)) = parse_digits(text, after_w + 1) {
                    let after_h = skip_ws(text, after_h);
                    if starts_with_ci(text, after_h, "pixels") {
                        return Some((width, height));
                    }
                }
            }
        }
        from = found + 1;
    }
    None
}

fn parse_downsampled_dimensions(text: &str) -> Option<(String, String)> {
    let needle = "downsampled to";
    let mut from = 0usize;
    while let Some(found) = find_ci_from(text, needle, from) {
        if !is_word_boundary_before(text, found) {
            from = found + 1;
            continue;
        }
        let index = skip_ws(text, found + needle.len());
        if let Some((width, after_w)) = parse_digits(text, index) {
            if text[after_w..].starts_with('x') {
                if let Some((height, after_h)) = parse_digits(text, after_w + 1) {
                    let after_h = skip_ws(text, after_h);
                    if starts_with_ci(text, after_h, "pixels") {
                        return Some((width, height));
                    }
                }
            }
        }
        from = found + 1;
    }
    None
}

fn parse_region_dimensions(text: &str) -> Option<(String, String)> {
    let needle = "showing region";
    let mut from = 0usize;
    while let Some(found) = find_ci_from(text, needle, from) {
        if !is_word_boundary_before(text, found) {
            from = found + 1;
            continue;
        }
        let mut cursor = skip_ws(text, found + needle.len());
        let mut ok = true;
        macro_rules! literal {
            ($value:expr) => {{
                cursor = skip_ws(text, cursor);
                if text[cursor..].starts_with($value) {
                    cursor += $value.len();
                    true
                } else {
                    ok = false;
                    false
                }
            }};
        }
        if ok && literal!("(") && literal!("x=") {
            let Some((_x, after_x)) = parse_digits(text, cursor) else {
                from = found + 1;
                continue;
            };
            cursor = after_x;
            if literal!(",") && literal!("y=") {
                let Some((_y, after_y)) = parse_digits(text, cursor) else {
                    from = found + 1;
                    continue;
                };
                cursor = after_y;
                if literal!(",") && literal!("width=") {
                    let Some((width, after_w)) = parse_digits(text, cursor) else {
                        from = found + 1;
                        continue;
                    };
                    cursor = after_w;
                    if literal!(",") && literal!("height=") {
                        let Some((height, after_h)) = parse_digits(text, cursor) else {
                            from = found + 1;
                            continue;
                        };
                        cursor = after_h;
                        if text[cursor..].starts_with(')') {
                            return Some((width, height));
                        }
                    }
                }
            }
        }
        let _ = ok;
        from = found + 1;
    }
    None
}

fn dimensions_from_media_text(text: &str) -> Option<String> {
    let (width, height) = parse_downsampled_dimensions(text)
        .or_else(|| parse_region_dimensions(text))
        .or_else(|| parse_original_dimensions(text))?;
    if !width.is_empty() && !height.is_empty() {
        Some(format!("{width}x{height}"))
    } else {
        None
    }
}

fn is_file_store_id(id: &str) -> bool {
    let Some(rest) = id.strip_prefix("f_") else {
        return false;
    };
    if rest.len() == 26 && rest.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return true;
    }
    if rest.len() == 36 {
        let bytes = rest.as_bytes();
        if bytes[8] == b'-'
            && bytes[13] == b'-'
            && bytes[18] == b'-'
            && bytes[23] == b'-'
        {
            return bytes.iter().enumerate().all(|(index, byte)| {
                matches!(index, 8 | 13 | 18 | 23) || byte.is_ascii_hexdigit()
            });
        }
    }
    false
}

fn file_id_from_cache_path(path: &str) -> Option<String> {
    let base = path.rsplit(['\\', '/']).next().unwrap_or("");
    let dot = base.rfind('.');
    let id = match dot {
        Some(index) if index > 0 => &base[..index],
        _ => base,
    };
    if is_file_store_id(id) {
        Some(id.to_string())
    } else {
        None
    }
}

fn bytes_from_base64(b64: &str) -> f64 {
    if b64.is_empty() {
        return 0.0;
    }
    let padding = if b64.ends_with("==") {
        2.0
    } else if b64.ends_with('=') {
        1.0
    } else {
        0.0
    };
    ((b64.len() as f64) * 3.0 / 4.0).floor() - padding
}

fn content_parts_from_output(output: &Value) -> Option<Vec<Value>> {
    if let Some(array) = output.as_array() {
        return Some(array.clone());
    }
    let text = output.as_str()?;
    let parsed: Value = serde_json::from_str(text).ok()?;
    parsed.as_array().cloned()
}

#[derive(Clone, Debug, PartialEq)]
struct MediaUrlPart {
    kind: String,
    url: String,
    file_id: Option<String>,
    session_id: Option<String>,
}

fn media_url_part(
    part: &Map<String, Value>,
    session_id: Option<&str>,
    get_session_media_url: Option<&dyn Fn(&str, &str) -> String>,
) -> Option<MediaUrlPart> {
    let part_type = part.get("type").and_then(Value::as_str)?;
    if part_type == "image" || part_type == "video" {
        let session_id = session_id?;
        let source = part.get("source")?.as_object()?;
        if source.get("kind").and_then(Value::as_str) != Some("session_media") {
            return None;
        }
        let file_id = source.get("file_id").and_then(Value::as_str)?;
        let url = get_session_media_url
            .map(|getter| getter(session_id, file_id))
            .unwrap_or_default();
        return Some(MediaUrlPart {
            kind: part_type.to_string(),
            url,
            file_id: Some(file_id.to_string()),
            session_id: Some(session_id.to_string()),
        });
    }
    let kind = match part_type {
        "image_url" => "image",
        "video_url" => "video",
        "audio_url" => "audio",
        _ => return None,
    };
    let holder_key = match kind {
        "image" => "imageUrl",
        "video" => "videoUrl",
        _ => "audioUrl",
    };
    let holder = part.get(holder_key)?.as_object()?;
    let url = holder.get("url").and_then(Value::as_str)?;
    Some(MediaUrlPart {
        kind: kind.to_string(),
        url: url.to_string(),
        file_id: None,
        session_id: None,
    })
}

fn saved_attachment_path(quoted: &str) -> Option<String> {
    let value: Value = serde_json::from_str(quoted).ok()?;
    value.as_str().map(str::to_string)
}

fn is_mcp_file_id(id: &str) -> bool {
    let Some(rest) = id.strip_prefix("f_mcp_") else {
        return false;
    };
    !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_hexdigit())
}

fn parse_quoted_inner(text: &str, start: usize) -> Option<(String, usize)> {
    if !text[start..].starts_with('"') {
        return None;
    }
    let mut index = start + 1;
    let inner_start = index;
    while index < text.len() {
        let byte = text.as_bytes()[index];
        if byte == b'"' {
            return Some((text[inner_start..index].to_string(), index + 1));
        }
        if byte == b'\n' || byte == b'\r' {
            return None;
        }
        if byte == b'\\' {
            let next = text[index + 1..].chars().next()?;
            if next == '\n' || next == '\r' {
                return None;
            }
            index += 1 + next.len_utf8();
        } else {
            let ch = text[index..].chars().next()?;
            index += ch.len_utf8();
        }
    }
    None
}

#[derive(Clone, Debug, PartialEq)]
struct AttachmentNotice {
    index: usize,
    saved_path_quoted: Option<String>,
    file_id: String,
    mime: String,
    size: String,
}

fn parse_saved_prefix_before(text: &str, ref_index: usize) -> Option<(usize, String)> {
    if ref_index == 0 {
        return None;
    }
    let before = text[..ref_index].strip_suffix('\n')?;
    let prefix = "Original attachment saved at: ";
    let prefix_index = before.rfind(prefix)?;
    let quoted = &before[prefix_index + prefix.len()..];
    let (_inner, end) = parse_quoted_inner(quoted, 0)?;
    if end != quoted.len() {
        return None;
    }
    Some((prefix_index, quoted.to_string()))
}

fn parse_attachment_notice_at(text: &str, ref_index: usize) -> Option<AttachmentNotice> {
    let prefix = "Attachment reference: \"kimi-file://";
    let rest = text[ref_index..].strip_prefix(prefix)?;
    let quote = rest.find('"')?;
    if quote == 0 {
        return None;
    }
    let file_id = &rest[..quote];
    if file_id.contains('\n') || file_id.contains('\r') {
        return None;
    }
    let mut cursor = ref_index + prefix.len() + quote;
    cursor = cursor.checked_add(1)?;
    if !text[cursor..].starts_with('\n') {
        return None;
    }
    cursor += 1;
    let relative_prefix = "Session-relative attachment: ";
    if !text[cursor..].starts_with(relative_prefix) {
        return None;
    }
    cursor += relative_prefix.len();
    let (_relative, end) = parse_quoted_inner(text, cursor)?;
    cursor = end;
    if !text[cursor..].starts_with('\n') {
        return None;
    }
    cursor += 1;
    let mime_prefix = "MIME: ";
    if !text[cursor..].starts_with(mime_prefix) {
        return None;
    }
    cursor += mime_prefix.len();
    let (mime, end) = parse_quoted_inner(text, cursor)?;
    cursor = end;
    let size_prefix = "; size: ";
    if !text[cursor..].starts_with(size_prefix) {
        return None;
    }
    cursor += size_prefix.len();
    let (size, after_size) = parse_digits(text, cursor)?;
    cursor = after_size;
    if !text[cursor..].starts_with(" bytes") {
        return None;
    }
    cursor += " bytes".len();
    if text[cursor..].contains('\n') {
        return None;
    }
    let (index, saved_path_quoted) = match parse_saved_prefix_before(text, ref_index) {
        Some((start, quoted)) => (start, Some(quoted)),
        None => (ref_index, None),
    };
    Some(AttachmentNotice {
        index,
        saved_path_quoted,
        file_id: file_id.to_string(),
        mime,
        size,
    })
}

fn find_attachment_notice(text: &str) -> Option<AttachmentNotice> {
    let needle = "Attachment reference: \"kimi-file://";
    let mut from = 0usize;
    while let Some(found) = text[from..].find(needle) {
        let index = from + found;
        if let Some(notice) = parse_attachment_notice_at(text, index) {
            return Some(notice);
        }
        from = index + 1;
    }
    None
}

fn trailing_caption_start(trimmed: &str) -> Option<usize> {
    if !trimmed.ends_with(CAPTION_CLOSING) {
        return None;
    }
    let start = trimmed.rfind(CAPTION_OPENING)?;
    let first_close = trimmed[start..].find(CAPTION_CLOSING)?;
    if first_close != trimmed.len() - start - CAPTION_CLOSING.len() {
        return None;
    }
    Some(start)
}

#[derive(Clone, Debug, PartialEq)]
struct ToolResultTrailer {
    body: String,
    notices: Vec<AttachmentNotice>,
}

fn parse_tool_result_trailer(text: &str) -> ToolResultTrailer {
    let mut rest = text.to_string();
    let mut notices: Vec<AttachmentNotice> = Vec::new();
    loop {
        let trimmed = rest.trim_end().to_string();
        if let Some(start) = trailing_caption_start(&trimmed) {
            rest = trimmed[..start].to_string();
            continue;
        }
        let Some(notice) = find_attachment_notice(&trimmed) else {
            notices.reverse();
            return ToolResultTrailer {
                body: trimmed,
                notices,
            };
        };
        rest = trimmed[..notice.index].to_string();
        notices.push(notice);
    }
}

fn strip_tool_result_notices(text: &str) -> String {
    let trailer = parse_tool_result_trailer(text);
    if is_media_wrapper_only(trailer.body.trim()) {
        String::new()
    } else {
        trailer.body
    }
}

fn browser_tool_media(
    output: &Value,
    session_id: Option<&str>,
    get_session_media_url: Option<&dyn Fn(&str, &str) -> String>,
) -> Option<ToolMedia> {
    let parts: Vec<&Value> = match output.as_array() {
        Some(array) => array.iter().collect(),
        None => vec![output],
    };
    let mut text = String::new();
    let mut inline: Option<String> = None;
    for raw in parts {
        if let Some(raw_text) = raw.as_str() {
            text.push_str(raw_text);
            text.push('\n');
        }
        let Some(part) = raw.as_object() else {
            continue;
        };
        if part.get("type").and_then(Value::as_str) == Some("text") {
            if let Some(part_text) = part.get("text").and_then(Value::as_str) {
                text.push_str(part_text);
                text.push('\n');
            }
        }
        if let Some(media) = media_url_part(part, None, None) {
            if media.kind == "image" && inline.is_none() {
                inline = Some(media.url);
            }
        }
    }
    let trailer = parse_tool_result_trailer(&text);
    let saved = trailer
        .notices
        .into_iter()
        .find(|notice| is_mcp_file_id(&notice.file_id) && notice.mime.starts_with("image/"));
    if let (Some(saved), Some(session_id), Some(getter)) = (saved, session_id, get_session_media_url) {
        let bytes = saved.size.parse::<f64>().ok().filter(|v| v.is_finite());
        return Some(ToolMedia {
            kind: "image".to_string(),
            url: getter(session_id, &saved.file_id),
            path: saved
                .saved_path_quoted
                .as_deref()
                .and_then(saved_attachment_path)
                .unwrap_or_default(),
            name: String::new(),
            mimeType: saved.mime,
            bytes: bytes.unwrap_or(0.0),
            dimensions: String::new(),
            fileId: saved.file_id,
            sessionId: session_id.to_string(),
        });
    }
    let inline = inline?;
    let data = parse_data_url(&inline);
    let mime_type = data
        .as_ref()
        .map(|(mime, _)| mime.clone())
        .unwrap_or_default();
    let bytes = match data.as_ref() {
        Some((_, payload)) if !payload.is_empty() => bytes_from_base64(payload),
        _ => 0.0,
    };
    Some(ToolMedia {
        kind: "image".to_string(),
        url: inline,
        path: String::new(),
        name: String::new(),
        mimeType: mime_type,
        bytes,
        dimensions: String::new(),
        fileId: String::new(),
        sessionId: String::new(),
    })
}

pub fn normalize_tool_media(
    tool_name: &str,
    output: &Value,
    session_id: Option<&str>,
    get_session_media_url: Option<&dyn Fn(&str, &str) -> String>,
) -> Option<ToolMedia> {
    if tool_name == crate::packages::app_core::src::lib::browser_tool_name::BROWSER_TOOL_NAME {
        return browser_tool_media(output, session_id, get_session_media_url);
    }
    if !is_read_media_tool(tool_name) {
        return None;
    }
    let parts = content_parts_from_output(output)?;
    let mut path: Option<String> = None;
    let mut tag_kind: Option<String> = None;
    let mut mime_type: Option<String> = None;
    let mut bytes: Option<f64> = None;
    let mut dimensions: Option<String> = None;
    let mut media: Option<MediaUrlPart> = None;
    for raw in parts {
        let Some(part) = raw.as_object() else {
            continue;
        };
        if part.get("type").and_then(Value::as_str) == Some("text") {
            if let Some(text) = part.get("text").and_then(Value::as_str) {
                if let Some((kind, tag_path)) = parse_media_path_tag_exact(text) {
                    tag_kind = Some(kind);
                    path = Some(tag_path);
                }
                if let Some(mime) = parse_system_mime(text) {
                    mime_type = Some(mime);
                }
                if let Some(size) = parse_system_size(text) {
                    if let Ok(number) = size.parse::<f64>() {
                        bytes = Some(number);
                    }
                }
                if let Some(dims) = dimensions_from_media_text(text) {
                    dimensions = Some(dims);
                }
                continue;
            }
        }
        if let Some(next_media) = media_url_part(part, session_id, get_session_media_url) {
            media = Some(next_media);
        }
    }
    let media = media?;
    if let Some((mime, payload)) = parse_data_url(&media.url) {
        mime_type = Some(mime);
        if !payload.is_empty() {
            bytes = Some(bytes_from_base64(&payload));
        }
    }
    let file_id = media.file_id.or_else(|| {
        if media.url.starts_with("ms://") {
            path.as_deref().and_then(file_id_from_cache_path)
        } else {
            None
        }
    });
    let resolved_kind = if !media.kind.is_empty() {
        media.kind
    } else if let Some(tk) = tag_kind.filter(|s| !s.is_empty()) {
        tk
    } else {
        "image".to_string()
    };
    Some(ToolMedia {
        kind: resolved_kind,
        url: media.url,
        path: path.unwrap_or_default(),
        name: String::new(),
        mimeType: mime_type.unwrap_or_default(),
        bytes: bytes.unwrap_or(0.0),
        dimensions: dimensions.unwrap_or_default(),
        fileId: file_id.unwrap_or_default(),
        sessionId: media.session_id.unwrap_or_default(),
    })
}

pub fn with_read_media_details(
    tool_name: &str,
    media: Option<ToolMedia>,
    output: &str,
    note: Option<&str>,
) -> Option<ToolMedia> {
    let media = media?;
    if !is_read_media_tool(tool_name) {
        return Some(media);
    }
    let size = note.and_then(parse_system_size);
    let dims = note.and_then(dimensions_from_media_text);
    let mut next = media;
    if let Some(path) = parse_media_path_in_text(output) {
        next.path = path;
    }
    if let Some(size) = size {
        if let Ok(number) = size.parse::<f64>() {
            next.bytes = number;
        }
    }
    if let Some(dims) = dims {
        next.dimensions = dims;
    }
    Some(next)
}

pub fn tool_result_text(output: &Value) -> Option<String> {
    if let Some(text) = output.as_str() {
        return Some(strip_tool_result_notices(text));
    }
    let array = output.as_array()?;
    for part in array {
        if let Some(text) = part.as_str() {
            return Some(strip_tool_result_notices(text));
        }
        let Some(object) = part.as_object() else {
            continue;
        };
        if object.get("type").and_then(Value::as_str) == Some("text") {
            if let Some(text) = object.get("text").and_then(Value::as_str) {
                return Some(strip_tool_result_notices(text));
            }
        }
    }
    None
}

pub fn normalize_tool_output(output: &Value) -> Option<Vec<String>> {
    if output.is_null() {
        return None;
    }
    if let Some(text) = output.as_str() {
        return Some(text.split('\n').map(str::to_string).collect());
    }
    if let Some(array) = output.as_array() {
        let mut lines: Vec<String> = Vec::new();
        for part in array {
            if let Some(text) = part.as_str() {
                lines.extend(text.split('\n').map(str::to_string));
            } else if let Some(object) = part.as_object() {
                let part_type = object.get("type").and_then(Value::as_str);
                if part_type == Some("text") {
                    if let Some(text) = object.get("text").and_then(Value::as_str) {
                        lines.extend(text.split('\n').map(str::to_string));
                    } else {
                        lines.push("[text]".to_string());
                    }
                } else if part_type == Some("think") {
                    if let Some(text) = object.get("think").and_then(Value::as_str) {
                        lines.extend(text.split('\n').map(str::to_string));
                    } else {
                        lines.push("[think]".to_string());
                    }
                } else if part_type == Some("image_url") || part_type == Some("image") {
                    lines.push("[image]".to_string());
                } else if let Some(part_type) = part_type {
                    lines.push(format!("[{part_type}]"));
                } else {
                    lines.push(serde_json::to_string(part).unwrap_or_else(|_| "null".to_string()));
                }
            }
        }
        if lines.is_empty() {
            None
        } else {
            Some(lines)
        }
    } else {
        Some(vec![
            serde_json::to_string(output).unwrap_or_else(|_| "null".to_string()),
        ])
    }
}

pub fn agent_id_from_output(tool_name: &str, output: Option<&[String]>) -> Option<String> {
    if normalize_tool_name(tool_name) != "task" {
        return None;
    }
    for line in output? {
        let Some(rest) = line.strip_prefix("agent_id:") else {
            continue;
        };
        let rest = rest.trim_start();
        if rest.is_empty() {
            continue;
        }
        let mut token_end = rest.len();
        for (index, ch) in rest.char_indices() {
            if is_js_space(ch) {
                token_end = index;
                break;
            }
        }
        let token = &rest[..token_end];
        if !token.is_empty() && rest[token_end..].trim().is_empty() {
            return Some(token.to_string());
        }
    }
    None
}

pub fn to_agent_member(task: &AppTask, recovered_command: Option<&str>) -> AgentMember {
    let phase = match task.status.as_str() {
        "completed" => "completed".to_string(),
        "failed" => "failed".to_string(),
        "cancelled" => "cancelled".to_string(),
        _ => {
            if task.subagentPhase.is_empty() {
                "working".to_string()
            } else {
                task.subagentPhase.clone()
            }
        }
    };
    let prompt = if task.command.is_empty() {
        recovered_command.unwrap_or("").to_string()
    } else {
        task.command.clone()
    };
    AgentMember {
        id: if task.agentId.is_empty() {
            task.id.clone()
        } else {
            task.agentId.clone()
        },
        toolCallId: task.parentToolCallId.clone(),
        name: task.description.clone(),
        kind: Value::String(task.kind.clone()),
        subagentType: task.subagentType.clone(),
        model: task.model.clone(),
        thinkingEffort: task.thinkingEffort.clone(),
        phase,
        status: task.status.clone(),
        prompt,
        outputLines: task.outputLines.clone(),
        outputLoading: false,
        outputUnavailable: false,
        text: task.text.clone(),
        suspendedReason: task.suspendedReason.clone(),
        swarmIndex: task.swarmIndex,
    }
}

fn contains_delete_force_flag(command: &str) -> bool {
    for token in command.split_whitespace() {
        let lower = token.to_ascii_lowercase();
        if lower == "--force" || lower == "/f" {
            return true;
        }
        if let Some(rest) = lower.strip_prefix('-') {
            if !rest.is_empty()
                && rest.bytes().all(|b| b.is_ascii_lowercase())
                && rest.contains('f')
            {
                return true;
            }
        }
    }
    false
}

fn contains_world_writable_marker(command: &str) -> bool {
    let lower = command.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    for (index, _) in lower.match_indices("777") {
        let before_ok = index == 0 || !is_ascii_word_byte(bytes[index - 1]);
        let after_index = index + 3;
        let after_ok = after_index >= bytes.len() || !is_ascii_word_byte(bytes[after_index]);
        if after_ok {
            if before_ok {
                return true;
            }
            if index > 0 && bytes[index - 1] == b'0' {
                let zero_index = index - 1;
                let zero_before_ok =
                    zero_index == 0 || !is_ascii_word_byte(bytes[zero_index - 1]);
                if zero_before_ok {
                    return true;
                }
            }
        }
    }
    let needle = "a+rwx";
    let mut from = 0usize;
    while let Some(found) = lower[from..].find(needle) {
        let index = from + found;
        let before_ok = index == 0 || !is_ascii_word_byte(bytes[index - 1]);
        let after_index = index + needle.len();
        let after_ok = after_index >= bytes.len() || !is_ascii_word_byte(bytes[after_index]);
        if before_ok && after_ok {
            return true;
        }
        from = index + 1;
    }
    false
}

fn contains_recursive_flag(command: &str) -> bool {
    for token in command.split_whitespace() {
        if token == "--recursive" {
            return true;
        }
        if let Some(rest) = token.strip_prefix('-') {
            if !rest.is_empty()
                && rest.bytes().all(|b| b.is_ascii_alphabetic())
                && rest.contains('R')
            {
                return true;
            }
        }
    }
    false
}

fn is_sensitive_write_target(target: &str) -> bool {
    if target.eq_ignore_ascii_case("$profile") {
        return true;
    }
    let final_segment = target
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(target)
        .to_ascii_lowercase();
    matches!(
        final_segment.as_str(),
        ".bashrc"
            | ".zshrc"
            | ".profile"
            | ".bash_profile"
            | ".bash_login"
            | ".zprofile"
            | "authorized_keys"
            | "profile.ps1"
            | "microsoft.powershell_profile.ps1"
    )
}

#[derive(Clone, Debug, PartialEq)]
struct CommandApprovalSummary {
    action: String,
    risk: String,
    command_count: f64,
    target: Option<String>,
    command_name: Option<String>,
    privileged: Option<bool>,
}

fn parse_command_summary(value: Option<&Value>) -> Option<CommandApprovalSummary> {
    let record = value?.as_object()?;
    let action = record.get("action")?.as_str()?;
    const ACTIONS: &[&str] = &[
        "fork_bomb",
        "disk_write",
        "system_power",
        "download_and_execute",
        "delete_recursive",
        "git_destructive",
        "git_push_force",
        "privilege_escalate",
        "dynamic",
        "unanalyzable",
        "change_permissions",
        "change_owner",
        "write_file",
        "delete",
        "move",
        "git_push",
        "git_commit",
        "install_packages",
        "download",
        "run_script",
        "copy",
        "build",
        "run_tests",
        "run_command",
    ];
    if !ACTIONS.contains(&action) {
        return None;
    }
    let risk = record.get("risk")?.as_str()?;
    if !matches!(risk, "high" | "medium" | "low") {
        return None;
    }
    let command_count = record.get("commandCount")?.as_f64()?;
    if !command_count.is_finite() || command_count < 0.0 {
        return None;
    }
    Some(CommandApprovalSummary {
        action: action.to_string(),
        risk: risk.to_string(),
        command_count,
        target: record.get("target").and_then(Value::as_str).map(str::to_string),
        command_name: record
            .get("commandName")
            .and_then(Value::as_str)
            .map(str::to_string),
        privileged: if record.get("privileged").and_then(Value::as_bool) == Some(true) {
            Some(true)
        } else {
            None
        },
    })
}

#[derive(Clone, Debug, PartialEq)]
struct ApprovalPolicyReason {
    kind: String,
    detail: Option<String>,
}

fn parse_approval_reason(value: Option<&Value>) -> Option<ApprovalPolicyReason> {
    let record = value?.as_object()?;
    let kind = record.get("kind")?.as_str()?;
    const KINDS: &[&str] = &[
        "dangerous_command",
        "unanalyzable_command",
        "read_only_rejected",
        "sensitive_file",
        "git_control_path",
        "guardian",
        "user_rule",
        "fallback",
    ];
    if !KINDS.contains(&kind) {
        return None;
    }
    Some(ApprovalPolicyReason {
        kind: kind.to_string(),
        detail: record.get("detail").and_then(Value::as_str).map(str::to_string),
    })
}

fn danger_from_summary(summary: &CommandApprovalSummary, command: &str) -> Option<String> {
    if summary.risk != "high" {
        return None;
    }
    match summary.action.as_str() {
        "delete_recursive" => Some("rm -rf".to_string()),
        "delete" => {
            if summary.privileged == Some(true) && !contains_delete_force_flag(command) {
                Some("sudo".to_string())
            } else {
                Some("rm -f".to_string())
            }
        }
        "disk_write" => Some(match summary.command_name.as_deref() {
            Some("dd") => "dd of=…".to_string(),
            Some(name) if name.starts_with("mkfs") => "mkfs".to_string(),
            _ => "> /dev/…".to_string(),
        }),
        "fork_bomb" => Some("fork bomb".to_string()),
        "git_push_force" => Some("git push --force".to_string()),
        "git_destructive" => Some(
            summary
                .target
                .clone()
                .unwrap_or_else(|| "git reset --hard".to_string()),
        ),
        "change_permissions" => {
            if summary.privileged == Some(true) && !contains_world_writable_marker(command) {
                Some("sudo".to_string())
            } else {
                Some("chmod 777".to_string())
            }
        }
        "change_owner" => {
            if summary.privileged == Some(true) && !contains_recursive_flag(command) {
                Some("sudo".to_string())
            } else {
                Some("chown -R".to_string())
            }
        }
        "download_and_execute" => Some("curl | sh".to_string()),
        "system_power" => Some("shutdown / reboot".to_string()),
        "privilege_escalate" => Some("sudo".to_string()),
        "dynamic" => Some("$(…)".to_string()),
        "unanalyzable" => Some("unanalyzable".to_string()),
        "write_file" => {
            if summary.privileged == Some(true)
                && !summary
                    .target
                    .as_deref()
                    .is_some_and(is_sensitive_write_target)
            {
                Some("sudo".to_string())
            } else {
                Some(summary.target.clone().unwrap_or_else(|| "write".to_string()))
            }
        }
        _ => {
            if summary.privileged == Some(true) {
                Some("sudo".to_string())
            } else {
                None
            }
        }
    }
}

fn diff_kind_name(kind: &DiffViewLineKind) -> &'static str {
    match kind {
        DiffViewLineKind::Add => "add",
        DiffViewLineKind::Del => "del",
        DiffViewLineKind::Context => "context",
        DiffViewLineKind::Hunk => "hunk",
    }
}

fn diff_lines_to_value(lines: &[DiffViewLine]) -> Value {
    Value::Array(
        lines
            .iter()
            .map(|line| {
                let mut object = Map::new();
                object.insert(
                    "type".to_string(),
                    Value::String(diff_kind_name(&line.kind).to_string()),
                );
                object.insert("text".to_string(), Value::String(line.text.clone()));
                if let Some(old_no) = line.old_no {
                    object.insert("oldNo".to_string(), json!(old_no));
                }
                if let Some(new_no) = line.new_no {
                    object.insert("newNo".to_string(), json!(new_no));
                }
                Value::Object(object)
            })
            .collect(),
    )
}

fn shell_diff_from_edit(before: &str, after: &str) -> Vec<DiffViewLine> {
    build_diff_lines(before, after).unwrap_or_else(|| build_verbatim_diff_lines(before, after))
}

fn whole_or_verbatim_diff(before: &str, after: &str) -> Vec<DiffViewLine> {
    build_whole_file_diff_lines(before, after, None, None)
        .unwrap_or_else(|| build_verbatim_diff_lines(before, after))
}

fn summary_to_value(summary: &CommandApprovalSummary) -> Value {
    let mut object = Map::new();
    object.insert("action".to_string(), Value::String(summary.action.clone()));
    object.insert("risk".to_string(), Value::String(summary.risk.clone()));
    object.insert("commandCount".to_string(), json!(summary.command_count));
    if let Some(target) = &summary.target {
        object.insert("target".to_string(), Value::String(target.clone()));
    }
    if let Some(command_name) = &summary.command_name {
        object.insert(
            "commandName".to_string(),
            Value::String(command_name.clone()),
        );
    }
    if summary.privileged == Some(true) {
        object.insert("privileged".to_string(), Value::Bool(true));
    }
    Value::Object(object)
}

fn reason_to_value(reason: &ApprovalPolicyReason) -> Value {
    let mut object = Map::new();
    object.insert("kind".to_string(), Value::String(reason.kind.clone()));
    if let Some(detail) = &reason.detail {
        object.insert("detail".to_string(), Value::String(detail.clone()));
    }
    Value::Object(object)
}

fn optional_string(object: &mut Map<String, Value>, key: &str, value: Option<String>) {
    if let Some(value) = value {
        object.insert(key.to_string(), Value::String(value));
    }
}

pub fn build_approval_block(approval: &AppApprovalRequest) -> Value {
    let empty = Map::new();
    let display = approval.display.as_object().unwrap_or(&empty);
    let kind = display
        .get("kind")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    if approval.toolName == crate::packages::app_core::src::lib::browser_tool_name::BROWSER_TOOL_NAME {
        let input = display
            .get("detail")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        return json!({ "kind": "browser", "input": Value::Object(input) });
    }
    match kind.as_str() {
        "diff" => {
            let path = display
                .get("path")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            if let Some(diff) = display.get("diff").and_then(Value::as_array) {
                return json!({ "kind": "diff", "path": path, "diff": diff.clone() });
            }
            let before = display
                .get("old_text")
                .and_then(Value::as_str)
                .or_else(|| display.get("before").and_then(Value::as_str));
            let after = display
                .get("new_text")
                .and_then(Value::as_str)
                .or_else(|| display.get("after").and_then(Value::as_str));
            let diff = match (before, after) {
                (Some(before), Some(after)) => {
                    diff_lines_to_value(&whole_or_verbatim_diff(before, after))
                }
                _ => json!([]),
            };
            json!({ "kind": "diff", "path": path, "diff": diff })
        }
        "file_io" => {
            let path = display
                .get("path")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let operation = display
                .get("operation")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            if operation == "write" {
                if let Some(content) = display.get("content").and_then(Value::as_str) {
                    return json!({ "kind": "file", "path": path, "content": content });
                }
            }
            if operation == "edit" {
                if let (Some(before), Some(after)) = (
                    display.get("before").and_then(Value::as_str),
                    display.get("after").and_then(Value::as_str),
                ) {
                    return json!({
                        "kind": "diff",
                        "path": path,
                        "diff": diff_lines_to_value(&shell_diff_from_edit(before, after)),
                    });
                }
            }
            let mut object = Map::new();
            object.insert("kind".to_string(), Value::String("fileop".to_string()));
            object.insert(
                "op".to_string(),
                Value::String(if operation.is_empty() {
                    kind.clone()
                } else {
                    operation
                }),
            );
            object.insert("path".to_string(), Value::String(path));
            optional_string(
                &mut object,
                "detail",
                display
                    .get("detail")
                    .and_then(Value::as_str)
                    .map(str::to_string),
            );
            if !approval.toolName.is_empty() {
                object.insert(
                    "tool".to_string(),
                    Value::String(approval.toolName.clone()),
                );
            }
            Value::Object(object)
        }
        "shell" | "command" => {
            let command = display
                .get("command")
                .and_then(Value::as_str)
                .map(str::to_string)
                .unwrap_or_else(|| approval.action.clone());
            let summary = parse_command_summary(display.get("summary"));
            let approval_reason = parse_approval_reason(display.get("approvalReason"));
            let danger = if let Some(danger) = display.get("danger").and_then(Value::as_str) {
                Some(danger.to_string())
            } else if let Some(summary) = summary.as_ref() {
                danger_from_summary(summary, &command)
            } else {
                detect_shell_danger(&command).map(str::to_string)
            };
            let mut object = Map::new();
            object.insert("kind".to_string(), Value::String("shell".to_string()));
            object.insert("command".to_string(), Value::String(command));
            optional_string(
                &mut object,
                "cwd",
                display
                    .get("cwd")
                    .and_then(Value::as_str)
                    .map(str::to_string),
            );
            optional_string(
                &mut object,
                "language",
                display
                    .get("language")
                    .and_then(Value::as_str)
                    .map(str::to_string),
            );
            optional_string(
                &mut object,
                "description",
                display
                    .get("description")
                    .and_then(Value::as_str)
                    .map(str::to_string),
            );
            if let Some(summary) = &summary {
                object.insert("summary".to_string(), summary_to_value(summary));
            }
            if let Some(reason) = &approval_reason {
                object.insert("approvalReason".to_string(), reason_to_value(reason));
            }
            optional_string(&mut object, "danger", danger);
            Value::Object(object)
        }
        "file_content" | "file" => {
            let path = display
                .get("path")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let content = display
                .get("content")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let mut object = Map::new();
            object.insert("kind".to_string(), Value::String("file".to_string()));
            object.insert("path".to_string(), Value::String(path));
            object.insert("content".to_string(), Value::String(content));
            optional_string(
                &mut object,
                "language",
                display
                    .get("language")
                    .and_then(Value::as_str)
                    .map(str::to_string),
            );
            Value::Object(object)
        }
        "file_op" | "fileop" => {
            let op = display
                .get("operation")
                .and_then(Value::as_str)
                .or_else(|| display.get("op").and_then(Value::as_str))
                .map(str::to_string)
                .unwrap_or_else(|| kind.clone());
            let path = display
                .get("path")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let mut object = Map::new();
            object.insert("kind".to_string(), Value::String("fileop".to_string()));
            object.insert("op".to_string(), Value::String(op));
            object.insert("path".to_string(), Value::String(path));
            optional_string(
                &mut object,
                "detail",
                display
                    .get("detail")
                    .and_then(Value::as_str)
                    .map(str::to_string),
            );
            if !approval.toolName.is_empty() {
                object.insert(
                    "tool".to_string(),
                    Value::String(approval.toolName.clone()),
                );
            }
            Value::Object(object)
        }
        "url_fetch" | "url" => {
            let url = display
                .get("url")
                .and_then(Value::as_str)
                .map(str::to_string)
                .unwrap_or_else(|| approval.action.clone());
            let mut object = Map::new();
            object.insert("kind".to_string(), Value::String("url".to_string()));
            optional_string(
                &mut object,
                "method",
                display
                    .get("method")
                    .and_then(Value::as_str)
                    .map(str::to_string),
            );
            object.insert("url".to_string(), Value::String(url));
            Value::Object(object)
        }
        "search" => {
            let query = display
                .get("query")
                .and_then(Value::as_str)
                .map(str::to_string)
                .unwrap_or_else(|| approval.action.clone());
            let mut object = Map::new();
            object.insert("kind".to_string(), Value::String("search".to_string()));
            object.insert("query".to_string(), Value::String(query));
            optional_string(
                &mut object,
                "scope",
                display
                    .get("scope")
                    .and_then(Value::as_str)
                    .map(str::to_string),
            );
            Value::Object(object)
        }
        "invocation" | "agent_call" | "skill_call" => {
            let kind2 = display
                .get("kind")
                .and_then(Value::as_str)
                .unwrap_or(&kind)
                .to_string();
            let name = display
                .get("name")
                .and_then(Value::as_str)
                .map(str::to_string)
                .unwrap_or_else(|| approval.toolName.clone());
            let mut object = Map::new();
            object.insert("kind".to_string(), Value::String("invocation".to_string()));
            object.insert("kind2".to_string(), Value::String(kind2));
            object.insert("name".to_string(), Value::String(name));
            optional_string(
                &mut object,
                "description",
                display
                    .get("description")
                    .and_then(Value::as_str)
                    .map(str::to_string),
            );
            Value::Object(object)
        }
        "todo" | "todo_list" => {
            let raw_items = display
                .get("items")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let items: Vec<Value> = raw_items
                .iter()
                .map(|item| {
                    let object = item.as_object();
                    let title = object
                        .and_then(|object| object.get("title"))
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    let status = object
                        .and_then(|object| object.get("status"))
                        .and_then(Value::as_str)
                        .unwrap_or("pending");
                    json!({ "title": title, "status": status })
                })
                .collect();
            json!({ "kind": "todo", "items": items })
        }
        "plan_review" => {
            let plan = display
                .get("plan")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let path = display
                .get("path")
                .and_then(Value::as_str)
                .map(str::to_string);
            let raw_options = display
                .get("options")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let options: Vec<Value> = raw_options
                .iter()
                .filter_map(|item| {
                    let object = item.as_object();
                    let label = object
                        .and_then(|object| object.get("label"))
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    if label.is_empty() {
                        return None;
                    }
                    let description = object
                        .and_then(|object| object.get("description"))
                        .and_then(Value::as_str);
                    let mut next = Map::new();
                    next.insert("label".to_string(), Value::String(label.to_string()));
                    optional_string(&mut next, "description", description.map(str::to_string));
                    Some(Value::Object(next))
                })
                .collect();
            let mut object = Map::new();
            object.insert("kind".to_string(), Value::String("plan_review".to_string()));
            object.insert("plan".to_string(), Value::String(plan));
            optional_string(&mut object, "path", path);
            if !options.is_empty() {
                object.insert("options".to_string(), Value::Array(options));
            }
            Value::Object(object)
        }
        _ => json!({ "kind": "generic", "summary": approval.action }),
    }
}

pub fn parse_plan_saved_path(output: Option<&[String]>) -> Option<String> {
    let output = output?;
    if output.is_empty() {
        return None;
    }
    let marker = "Plan saved to: ";
    for line in output {
        if let Some(rest) = line.strip_prefix(marker) {
            return Some(rest.trim().to_string());
        }
    }
    None
}

pub fn normalizeToolMedia(
    tool_name: &str,
    output: &Value,
    session_id: Option<&str>,
    get_session_media_url: Option<&dyn Fn(&str, &str) -> String>,
) -> Option<ToolMedia> {
    normalize_tool_media(tool_name, output, session_id, get_session_media_url)
}

pub fn withReadMediaDetails(
    tool_name: &str,
    media: Option<ToolMedia>,
    output: &str,
    note: Option<&str>,
) -> Option<ToolMedia> {
    with_read_media_details(tool_name, media, output, note)
}

pub fn toolResultText(output: &Value) -> Option<String> {
    tool_result_text(output)
}

pub fn normalizeToolOutput(output: &Value) -> Option<Vec<String>> {
    normalize_tool_output(output)
}

pub fn agentIdFromOutput(tool_name: &str, output: Option<&[String]>) -> Option<String> {
    agent_id_from_output(tool_name, output)
}

pub fn toAgentMember(task: &AppTask, recovered_command: Option<&str>) -> AgentMember {
    to_agent_member(task, recovered_command)
}

pub fn buildApprovalBlock(approval: &AppApprovalRequest) -> Value {
    build_approval_block(approval)
}

pub fn parsePlanSavedPath(output: Option<&[String]>) -> Option<String> {
    parse_plan_saved_path(output)
}

fn build_approval_block_body(approval: &AppApprovalRequest) -> Value {
    build_approval_block(approval)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn normalizes_read_media_from_text_and_session_parts() {
        let output = json!([
            { "type": "text", "text": "<image path=\"/cache/f_aaaaaaaaaaaaaaaaaaaaaaaaaa.png\">\nMime type: image/png\nSize: 12 bytes\nOriginal dimensions: 100x50 pixels" },
            { "type": "image", "source": { "kind": "session_media", "file_id": "f_123" } }
        ]);
        let media = normalize_tool_media(
            "read-media",
            &output,
            Some("s1"),
            Some(&|_, file_id| format!("ms://{file_id}")),
        )
        .unwrap();
        assert_eq!(media.kind, "image");
        assert_eq!(media.url, "ms://f_123");
        // MEDIA_PATH_TAG_RE is anchored at `$`, so a text part with more after
        // the tag does not contribute a path (TS leaves it undefined).
        assert_eq!(media.path, "");
        assert_eq!(media.mimeType, "image/png");
        assert_eq!(media.bytes, 12.0);
        assert_eq!(media.dimensions, "100x50");
        assert_eq!(media.fileId, "f_123");
        assert_eq!(media.sessionId, "s1");

        let data = normalize_tool_media(
            "ReadMediaFile",
            &json!([{ "type": "image_url", "imageUrl": { "url": "data:image/png;base64,AAAA" } }]),
            None,
            None,
        )
        .unwrap();
        assert_eq!(data.mimeType, "image/png");
        assert_eq!(data.bytes, 3.0);
    }

    #[core::prelude::v1::test]
    fn browser_media_prefers_saved_mcp_file_and_inline_fallback() {
        let saved = json!([{ "type": "text", "text": "done\nOriginal attachment saved at: \"/tmp/a.png\"\nAttachment reference: \"kimi-file://f_mcp_abc\"\nSession-relative attachment: \"x.png\"\nMIME: \"image/png\"; size: 7 bytes\n" }]);
        let media = normalize_tool_media(
            crate::packages::app_core::src::lib::browser_tool_name::BROWSER_TOOL_NAME,
            &saved,
            Some("s1"),
            Some(&|sid, id| format!("get://{sid}/{id}")),
        )
        .unwrap();
        assert_eq!(media.fileId, "f_mcp_abc");
        assert_eq!(media.url, "get://s1/f_mcp_abc");
        assert_eq!(media.path, "/tmp/a.png");
        assert_eq!(media.bytes, 7.0);

        let inline = normalize_tool_media(
            crate::packages::app_core::src::lib::browser_tool_name::BROWSER_TOOL_NAME,
            &json!([{ "type": "image_url", "imageUrl": { "url": "data:image/jpeg;base64,AAAA" } }]),
            None,
            None,
        )
        .unwrap();
        assert_eq!(inline.url, "data:image/jpeg;base64,AAAA");
        assert_eq!(inline.mimeType, "image/jpeg");
    }

    #[core::prelude::v1::test]
    fn strips_caption_and_attachment_notices_from_tool_text() {
        let text = "hello\n<system>Image compressed to fit model limits: details</system>";
        assert_eq!(tool_result_text(&json!(text)).unwrap(), "hello");
        let wrapper =
            "<image path=\"a.png\">\n<system>Image compressed to fit model limits: x</system>";
        assert_eq!(tool_result_text(&json!(wrapper)).unwrap(), "");
        let with_notice = "body\nAttachment reference: \"kimi-file://f_mcp_abc\"\nSession-relative attachment: \"x.png\"\nMIME: \"image/png\"; size: 3 bytes extra";
        assert_eq!(tool_result_text(&json!(with_notice)).unwrap(), "body");
        assert_eq!(
            tool_result_text(&json!([{ "type": "text", "text": "a" }])).unwrap(),
            "a"
        );
        assert_eq!(tool_result_text(&json!(12)), None);
    }

    #[core::prelude::v1::test]
    fn reads_media_details_from_note_and_output() {
        let media = ToolMedia {
            kind: "image".into(),
            url: "u".into(),
            path: "old".into(),
            bytes: 1.0,
            ..Default::default()
        };
        let updated = with_read_media_details(
            "read_media",
            Some(media),
            "see <video path=\"/v.mp4\">",
            Some("Size: 9 bytes\nOriginal dimensions: 4x2 pixels"),
        )
        .unwrap();
        assert_eq!(updated.path, "/v.mp4");
        assert_eq!(updated.bytes, 9.0);
        assert_eq!(updated.dimensions, "4x2");
        assert!(with_read_media_details("bash", Some(ToolMedia::default()), "", None).is_some());
        assert!(with_read_media_details("read_media", None, "", None).is_none());
    }

    #[core::prelude::v1::test]
    fn normalizes_outputs_and_extracts_agent_ids() {
        assert_eq!(normalize_tool_output(&Value::Null), None);
        assert_eq!(
            normalize_tool_output(&json!("a\nb")).unwrap(),
            vec!["a", "b"]
        );
        assert_eq!(
            normalize_tool_output(&json!([
                "x",
                { "type": "text", "text": "y" },
                { "type": "think", "think": "z" },
                { "type": "image" },
                { "type": "foo" },
                { "no": "type" }
            ]))
            .unwrap(),
            vec!["x", "y", "z", "[image]", "[foo]", "{\"no\":\"type\"}"]
        );
        assert_eq!(normalize_tool_output(&json!([1, null])), None);
        assert_eq!(normalize_tool_output(&json!(3)).unwrap(), vec!["3"]);

        assert_eq!(
            agent_id_from_output("task", Some(&["agent_id:   abc  ".to_string()])),
            Some("abc".to_string())
        );
        assert_eq!(
            agent_id_from_output("task", Some(&[" agent_id: abc".to_string()])),
            None
        );
        assert_eq!(agent_id_from_output("bash", None), None);
    }

    #[core::prelude::v1::test]
    fn builds_approval_blocks_for_shell_file_and_browser() {
        let shell = build_approval_block(&AppApprovalRequest {
            toolName: "bash".into(),
            action: "run".into(),
            display: json!({
                "kind": "shell",
                "command": "sudo rm -rf /",
                "summary": { "action": "delete_recursive", "risk": "high", "commandCount": 1 }
            }),
            ..Default::default()
        });
        assert_eq!(shell["kind"], "shell");
        assert_eq!(shell["danger"], "rm -rf");
        assert_eq!(shell["summary"]["action"], "delete_recursive");

        let browser = build_approval_block(&AppApprovalRequest {
            toolName: crate::packages::app_core::src::lib::browser_tool_name::BROWSER_TOOL_NAME.into(),
            display: json!({ "kind": "browser", "detail": { "a": 1 } }),
            ..Default::default()
        });
        assert_eq!(browser["kind"], "browser");
        assert_eq!(browser["input"]["a"], 1);

        let edit = build_approval_block(&AppApprovalRequest {
            toolName: "edit".into(),
            display: json!({ "kind": "file_io", "path": "a.rs", "operation": "edit", "before": "a", "after": "b" }),
            ..Default::default()
        });
        assert_eq!(edit["kind"], "diff");
        assert_eq!(edit["diff"][0]["type"], "del");
        assert_eq!(edit["diff"][1]["type"], "add");
    }

    #[core::prelude::v1::test]
    fn maps_task_to_agent_member_and_finds_plan_path() {
        let task = AppTask {
            id: "t1".into(),
            agentId: "a1".into(),
            kind: "task".into(),
            description: "desc".into(),
            status: "running".into(),
            command: "".into(),
            subagentPhase: "suspended".into(),
            ..Default::default()
        };
        let member = to_agent_member(&task, Some("recovered"));
        assert_eq!(member.id, "a1");
        assert_eq!(member.phase, "suspended");
        assert_eq!(member.prompt, "recovered");

        let lines = vec![
            "no".to_string(),
            "Plan saved to:  /tmp/plan.md ".to_string(),
        ];
        assert_eq!(
            parse_plan_saved_path(Some(&lines)),
            Some("/tmp/plan.md".to_string())
        );
        assert_eq!(parse_plan_saved_path(None), None);
    }
}