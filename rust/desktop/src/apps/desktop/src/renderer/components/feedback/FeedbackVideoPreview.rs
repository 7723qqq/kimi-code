use crate::prelude::*;
use std::borrow::Cow;
use std::sync::Arc;
use wry::http::{header, HeaderValue, Method, Request, Response, StatusCode};

fn byte_range(value: Option<&str>, length: usize) -> Result<(usize, usize), ()> {
    let Some(value) = value else { return Ok((0, length)); };
    if length == 0 || value.contains(',') { return Err(()); }
    let (start, end) = value.strip_prefix("bytes=").ok_or(())?.split_once('-').ok_or(())?;
    if start.is_empty() {
        let count: usize = end.parse().map_err(|_| ())?;
        if count == 0 { return Err(()); }
        return Ok((length.saturating_sub(count), length));
    }
    let start: usize = start.parse().map_err(|_| ())?;
    let end = if end.is_empty() { length } else { end.parse::<usize>().map_err(|_| ())?.saturating_add(1).min(length) };
    if start >= end || start >= length { return Err(()); }
    Ok((start, end))
}

fn media_response(request: &Request<Vec<u8>>, mime: &'static str, bytes: &[u8]) -> Response<Cow<'static, [u8]>> {
    let mut response = Response::new(Cow::Owned(Vec::new()));
    if request.method() != Method::GET && request.method() != Method::HEAD {
        *response.status_mut() = StatusCode::METHOD_NOT_ALLOWED;
        return response;
    }
    if request.uri().path() != "/media" {
        *response.status_mut() = StatusCode::NOT_FOUND;
        return response;
    }
    let range = request.headers().get(header::RANGE).map(|value| value.to_str().map_err(|_| ())).transpose();
    let range = range.and_then(|range| byte_range(range, bytes.len()));
    let (start, end) = match range {
        Ok(range) => range,
        Err(()) => {
            *response.status_mut() = StatusCode::RANGE_NOT_SATISFIABLE;
            if let Ok(value) = HeaderValue::from_str(&format!("bytes */{}", bytes.len())) { response.headers_mut().insert(header::CONTENT_RANGE, value); }
            return response;
        }
    };
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(mime));
    headers.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, HeaderValue::from_static("*"));
    if let Ok(value) = HeaderValue::from_str(&(end - start).to_string()) { headers.insert(header::CONTENT_LENGTH, value); }
    if request.headers().contains_key(header::RANGE) {
        if let Ok(value) = HeaderValue::from_str(&format!("bytes {start}-{}/{}", end - 1, bytes.len())) { headers.insert(header::CONTENT_RANGE, value); }
        *response.status_mut() = StatusCode::PARTIAL_CONTENT;
    }
    if request.method() != Method::HEAD { *response.body_mut() = Cow::Owned(bytes[start..end].to_vec()); }
    response
}

pub fn build_feedback_video_preview(mime: &str, bytes: &[u8], window: &mut Window, cx: &mut App) -> Result<WebView, String> {
    let mime = match mime {
        "video/mp4" => "video/mp4", "video/quicktime" => "video/quicktime", "video/webm" => "video/webm",
        "video/x-matroska" => "video/x-matroska", "video/x-msvideo" => "video/x-msvideo", "video/ogg" => "video/ogg",
        "video/mpeg" => "video/mpeg", _ => return Err("feedback.mediaType".to_string()),
    };
    if bytes.is_empty() { return Err("feedback.emptyMedia".to_string()); }
    if bytes.len() > 100 * 1024 * 1024 { return Err("feedback.videoSize".to_string()); }
    let source = if cfg!(target_os = "windows") { "http://kimi-feedback.localhost/media" } else { "kimi-feedback://localhost/media" };
    let html = format!(r#"<!doctype html><meta name="viewport" content="width=device-width,initial-scale=1"><meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; media-src kimi-feedback: http://kimi-feedback.localhost; connect-src 'none'; frame-src 'none'; object-src 'none'"><style>html,body{{margin:0;height:100%;background:#151515}}video{{width:100%;height:100%;object-fit:contain}}</style><video src="{source}" controls playsinline preload="metadata"></video>"#);
    let bytes = Arc::new(bytes.to_vec());
    let builder = wry::WebViewBuilder::new()
        .with_custom_protocol("kimi-feedback".into(), move |_, request| media_response(&request, mime, &bytes))
        .with_html(html)
        .with_navigation_handler(|url| url == "about:blank");
    WebView::build(builder, window, cx).map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn bounds_video_ranges_and_rejects_malformed_or_multiple_ranges() {
        assert_eq!(byte_range(None, 20), Ok((0, 20)));
        assert_eq!(byte_range(Some("bytes=2-7"), 20), Ok((2, 8)));
        assert_eq!(byte_range(Some("bytes=8-"), 20), Ok((8, 20)));
        assert_eq!(byte_range(Some("bytes=-8"), 20), Ok((12, 20)));
        assert_eq!(byte_range(Some("bytes=20-"), 20), Err(()));
        assert_eq!(byte_range(Some("bytes=4-2"), 20), Err(()));
        assert_eq!(byte_range(Some("bytes=1-2,4-5"), 20), Err(()));
    }

    #[core::prelude::v1::test]
    fn serves_head_and_partial_media_without_exposing_other_paths() {
        let request = Request::builder().method("HEAD").uri("kimi-feedback://localhost/media").header("Range", "bytes=2-4").body(Vec::new()).unwrap();
        let response = media_response(&request, "video/mp4", b"abcdef");
        assert_eq!(response.status(), StatusCode::PARTIAL_CONTENT);
        assert_eq!(response.headers()[header::CONTENT_RANGE], "bytes 2-4/6");
        assert!(response.body().is_empty());
        let request = Request::builder().uri("kimi-feedback://localhost/other").body(Vec::new()).unwrap();
        assert_eq!(media_response(&request, "video/mp4", b"abcdef").status(), StatusCode::NOT_FOUND);
    }
}
