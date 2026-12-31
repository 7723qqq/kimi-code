use std::borrow::Cow;
use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use wry::http::{header, HeaderValue, Method, Request, Response, StatusCode};

const SCHEME: &str = "kimi-local";
const MAX_BODY: u64 = 128 * 1024 * 1024;
const POLICY: &str = "default-src 'self' data: blob: https: http:; script-src 'self' 'unsafe-inline' 'unsafe-eval' blob: https: http:; style-src 'self' 'unsafe-inline' https: http:; connect-src 'none'; worker-src 'none'; frame-src 'none'; object-src 'none'; base-uri 'self'; form-action 'none'";

#[derive(Clone)]
pub struct PreparedLocalPage {
    root: PathBuf,
    file: PathBuf,
    token: String,
    pub file_url: String,
}

impl PreparedLocalPage {
    pub fn title(&self) -> String { self.file.file_name().map(|name| name.to_string_lossy().to_string()).unwrap_or_default() }
}

struct PageGrant {
    page: PreparedLocalPage,
    scheme: String,
    native_url: String,
    active: AtomicBool,
}

struct PageSlot {
    scheme: String,
    view_id: OnceLock<String>,
    grant: Mutex<Option<Arc<PageGrant>>>,
}
impl Drop for PageSlot {
    fn drop(&mut self) {
        if let Some(grant) = self.grant.get_mut().unwrap_or_else(|error| error.into_inner()).take() { grant.active.store(false, Ordering::Release); }
    }
}
fn slots() -> &'static Mutex<HashMap<String, Weak<PageSlot>>> {
    static SLOTS: OnceLock<Mutex<HashMap<String, Weak<PageSlot>>>> = OnceLock::new();
    SLOTS.get_or_init(Default::default)
}

pub fn is_native_local_url(value: &str) -> bool {
    fn scheme(value: &str) -> bool { value.strip_prefix("kimi-local-").is_some_and(|suffix| suffix.len() == 24 && suffix.bytes().all(|byte| byte.is_ascii_hexdigit())) }
    url::Url::parse(value).is_ok_and(|url| scheme(url.scheme()) || matches!(url.scheme(), "http" | "https") && url.host_str().and_then(|host| host.split_once('.')).is_some_and(|(prefix, _)| scheme(prefix)))
}

fn page_matches(grant: &PageGrant, url: &url::Url) -> bool {
    let host = url.host_str().unwrap_or("");
    (url.scheme() == grant.scheme && host == grant.page.token) ||
        cfg!(target_os = "windows") && url.scheme() == "http" && host == format!("{}.{}", grant.scheme, grant.page.token)
}

pub fn local_pages_allowed() -> bool {
    super::browser_view::browser_local_pages_allowed() || std::env::var(super::local_pages_policy::UNSAFE_LOCAL_PAGES_ENV).ok().as_deref() == Some("1")
}

pub fn prepare_local_page(target: &str, suffix: &str) -> Result<PreparedLocalPage, String> {
    if !local_pages_allowed() { return Err("browser-open-local-file: local pages are disabled by the current policy".into()); }
    let file_url = super::browser_local_file::resolve_local_html_file_url(target, suffix)?;
    let parsed = url::Url::parse(&file_url).map_err(|error| error.to_string())?;
    let file = parsed.to_file_path().map_err(|_| "Invalid local HTML file URL")?.canonicalize().map_err(|error| error.to_string())?;
    let root = file.parent().ok_or("Local HTML file has no parent directory")?.to_path_buf();
    file.file_name().and_then(|name| name.to_str()).ok_or("Invalid local HTML file name")?;
    let mut random = [0u8; 24];
    getrandom::fill(&mut random).map_err(|error| error.to_string())?;
    let token = random.iter().map(|byte| format!("{byte:02x}")).collect::<String>();
    Ok(PreparedLocalPage { root, file, token, file_url })
}

pub fn attach_local_page(tab_id: &str, page: PreparedLocalPage) -> Result<String, String> {
    if !local_pages_allowed() { return Err("browser-open-local-file: local pages are disabled by the current policy".into()); }
    let slot = slots().lock().unwrap_or_else(|error| error.into_inner()).get(tab_id).and_then(Weak::upgrade).ok_or("Native local page view is no longer available")?;
    if slot.view_id.get().is_none() { return Err("Native local page view is not bound".into()); }
    let mut native = url::Url::parse(&format!("{}://{}/", slot.scheme, page.token)).map_err(|error| error.to_string())?;
    {
        let mut segments = native.path_segments_mut().map_err(|_| "Invalid local HTML origin")?;
        for part in page.file.strip_prefix(&page.root).map_err(|_| "Local HTML file left its directory")?.components() {
            let Component::Normal(part) = part else { return Err("Invalid local HTML file name".into()); };
            segments.push(part.to_str().ok_or("Invalid local HTML file name")?);
        }
    }
    let source = url::Url::parse(&page.file_url).map_err(|error| error.to_string())?;
    native.set_query(source.query()); native.set_fragment(source.fragment());
    let native_url = native.to_string();
    let grant = Arc::new(PageGrant { page, scheme: slot.scheme.clone(), native_url: native_url.clone(), active: AtomicBool::new(true) });
    if let Some(previous) = slot.grant.lock().unwrap_or_else(|error| error.into_inner()).replace(grant) {
        previous.active.store(false, Ordering::Release);
    }
    Ok(native_url)
}

pub fn bind_local_page_view(tab_id: &str, view_id: &str) -> Result<(), String> {
    let slot = slots().lock().unwrap_or_else(|error| error.into_inner()).get(tab_id).and_then(Weak::upgrade).ok_or("Native local page view is not registered")?;
    slot.view_id.set(view_id.to_string()).map_err(|_| "Native local page view was already bound".to_string())
}

pub fn clone_local_page(source_id: &str, source_url: &str, target_id: &str) -> Result<Option<String>, String> {
    let page = {
        let slot = slots().lock().unwrap_or_else(|error| error.into_inner()).get(source_id).and_then(Weak::upgrade);
        let Some(slot) = slot else { return Ok(None); };
        let slot = slot.grant.lock().unwrap_or_else(|error| error.into_inner());
        let Some(grant) = slot.as_ref().filter(|grant| url::Url::parse(source_url).is_ok_and(|url| page_matches(grant, &url))) else { return Ok(None); };
        let source = url::Url::parse(source_url).map_err(|error| error.to_string())?;
        let relative = decode_path(source.path()).map_err(|_| "Invalid local HTML page path")?;
        let mut page = grant.page.clone();
        page.file = if source.path().ends_with('/') { page.root.join(relative).join("index.html") } else { page.root.join(relative) };
        let mut display = url::Url::from_file_path(&page.file).map_err(|_| "Invalid local HTML file path")?;
        display.set_query(source.query()); display.set_fragment(source.fragment());
        page.file_url = display.to_string();
        page
    };
    let mut random = [0u8; 24];
    getrandom::fill(&mut random).map_err(|error| error.to_string())?;
    let mut page = page;
    page.token = random.iter().map(|byte| format!("{byte:02x}")).collect();
    attach_local_page(target_id, page).map(Some)
}

pub fn forget_local_page(tab_id: &str) {
    if let Some(slot) = slots().lock().unwrap_or_else(|error| error.into_inner()).remove(tab_id).and_then(|slot| slot.upgrade()) {
        if let Some(grant) = slot.grant.lock().unwrap_or_else(|error| error.into_inner()).take() { grant.active.store(false, Ordering::Release); }
    }
}

pub fn local_page_navigation(tab_id: &str, value: &str) -> bool {
    let slot = slots().lock().unwrap_or_else(|error| error.into_inner()).get(tab_id).and_then(Weak::upgrade);
    let Some(slot) = slot else { return !is_native_local_url(value); };
    let grant = slot.grant.lock().unwrap_or_else(|error| error.into_inner()).clone();
    let Some(grant) = grant else { return !is_native_local_url(value); };
    url::Url::parse(value).is_ok_and(|url| page_matches(&grant, &url)) || !is_native_local_url(value)
}

pub fn local_page_navigation_accepted(tab_id: &str, value: &str) {
    let slot = slots().lock().unwrap_or_else(|error| error.into_inner()).get(tab_id).and_then(Weak::upgrade);
    if let Some(slot) = slot {
        if let Some(grant) = slot.grant.lock().unwrap_or_else(|error| error.into_inner()).as_ref() {
            let local = url::Url::parse(value).is_ok_and(|url| page_matches(grant, &url));
            grant.active.store(local, Ordering::Release);
        }
    }
}

pub fn display_local_page_url(tab_id: &str, value: &str) -> Option<String> {
    let slot = slots().lock().unwrap_or_else(|error| error.into_inner()).get(tab_id).and_then(Weak::upgrade)?;
    let slot = slot.grant.lock().unwrap_or_else(|error| error.into_inner());
    let grant = slot.as_ref()?;
    let source = url::Url::parse(value).ok().filter(|url| page_matches(grant, url))?;
    let path = grant.page.root.join(decode_path(source.path()).ok()?);
    let mut display = if source.path().ends_with('/') { url::Url::from_directory_path(path).ok()? } else { url::Url::from_file_path(path).ok()? };
    display.set_query(source.query()); display.set_fragment(source.fragment());
    Some(display.to_string())
}

pub fn existing_local_page_url(tab_id: &str, value: &str) -> Option<String> {
    let slot = slots().lock().unwrap_or_else(|error| error.into_inner()).get(tab_id).and_then(Weak::upgrade)?;
    let slot = slot.grant.lock().unwrap_or_else(|error| error.into_inner());
    let grant = slot.as_ref()?;
    if value == grant.page.file_url { return Some(grant.native_url.clone()); }
    url::Url::parse(value).ok().filter(|url| page_matches(grant, url)).map(|_| value.to_string())
}

fn decode_path(value: &str) -> Result<PathBuf, StatusCode> {
    let mut decoded = Vec::with_capacity(value.len());
    let bytes = value.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let hex = bytes.get(index + 1..index + 3).ok_or(StatusCode::BAD_REQUEST)?;
            let hex = std::str::from_utf8(hex).map_err(|_| StatusCode::BAD_REQUEST)?;
            decoded.push(u8::from_str_radix(hex, 16).map_err(|_| StatusCode::BAD_REQUEST)?);
            index += 3;
        } else { decoded.push(bytes[index]); index += 1; }
    }
    let path = String::from_utf8(decoded).map_err(|_| StatusCode::BAD_REQUEST)?;
    if path.contains(['\0', '\\', ':']) || path.chars().any(char::is_control) { return Err(StatusCode::FORBIDDEN); }
    let path = PathBuf::from(path.trim_start_matches('/'));
    if path.components().any(|part| !matches!(part, Component::Normal(_))) { return Err(StatusCode::FORBIDDEN); }
    if path.components().any(|part| part.as_os_str().to_string_lossy().starts_with('.')) { return Err(StatusCode::FORBIDDEN); }
    Ok(path)
}

fn media_type(path: &Path) -> &'static str {
    match path.extension().and_then(|extension| extension.to_str()).unwrap_or("").to_ascii_lowercase().as_str() {
        "html" | "htm" => "text/html; charset=utf-8", "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8", "json" | "map" => "application/json", "wasm" => "application/wasm",
        "svg" => "image/svg+xml", "png" => "image/png", "jpg" | "jpeg" => "image/jpeg", "webp" => "image/webp",
        "gif" => "image/gif", "avif" => "image/avif", "ico" => "image/x-icon", "woff" => "font/woff", "woff2" => "font/woff2", "ttf" => "font/ttf",
        "mp4" => "video/mp4", "webm" => "video/webm", "mp3" => "audio/mpeg", "ogg" => "audio/ogg", "wav" => "audio/wav",
        "txt" | "md" => "text/plain; charset=utf-8", _ => "application/octet-stream",
    }
}

fn range(value: Option<&str>, size: u64) -> Result<(u64, u64), StatusCode> {
    let Some(value) = value else { return Ok((0, size)); };
    let (start, end) = value.strip_prefix("bytes=").filter(|value| !value.contains(',')).and_then(|value| value.split_once('-')).ok_or(StatusCode::RANGE_NOT_SATISFIABLE)?;
    if size == 0 { return Err(StatusCode::RANGE_NOT_SATISFIABLE); }
    if start.is_empty() {
        let count = end.parse::<u64>().map_err(|_| StatusCode::RANGE_NOT_SATISFIABLE)?;
        if count == 0 { return Err(StatusCode::RANGE_NOT_SATISFIABLE); }
        return Ok((size.saturating_sub(count), size));
    }
    let start = start.parse::<u64>().map_err(|_| StatusCode::RANGE_NOT_SATISFIABLE)?;
    let end = if end.is_empty() { size } else { end.parse::<u64>().map_err(|_| StatusCode::RANGE_NOT_SATISFIABLE)?.saturating_add(1).min(size) };
    if start >= end { return Err(StatusCode::RANGE_NOT_SATISFIABLE); }
    Ok((start, end))
}

fn response(status: StatusCode) -> Response<Cow<'static, [u8]>> {
    let mut response = Response::new(Cow::Owned(Vec::new()));
    *response.status_mut() = status;
    response.headers_mut().insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, HeaderValue::from_static("*"));
    response.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response.headers_mut().insert(header::REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
    response.headers_mut().insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    response.headers_mut().insert(header::CONTENT_SECURITY_POLICY, HeaderValue::from_static(POLICY));
    response
}

fn opened_file_path(file: &std::fs::File) -> std::io::Result<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::{ffi::OsStringExt, io::AsRawHandle};
        #[link(name = "kernel32")]
        extern "system" { fn GetFinalPathNameByHandleW(file: *mut std::ffi::c_void, path: *mut u16, size: u32, flags: u32) -> u32; }
        let mut path = vec![0u16; 512];
        loop {
            let length = unsafe { GetFinalPathNameByHandleW(file.as_raw_handle(), path.as_mut_ptr(), path.len() as u32, 0) } as usize;
            if length == 0 { return Err(std::io::Error::last_os_error()); }
            if length < path.len() { return Ok(PathBuf::from(std::ffi::OsString::from_wide(&path[..length]))); }
            if length >= 32768 { return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "Local file path exceeds the platform limit")); }
            path.resize(length + 1, 0);
        }
    }
    #[cfg(target_os = "linux")]
    {
        use std::os::fd::AsRawFd;
        std::fs::read_link(format!("/proc/self/fd/{}", file.as_raw_fd()))
    }
    #[cfg(target_os = "macos")]
    {
        use std::os::{fd::AsRawFd, unix::ffi::OsStrExt};
        extern "C" { fn fcntl(fd: i32, command: i32, ...) -> i32; }
        let mut path = [0u8; 1024];
        if unsafe { fcntl(file.as_raw_fd(), 50, path.as_mut_ptr()) } < 0 { return Err(std::io::Error::last_os_error()); }
        let end = path.iter().position(|byte| *byte == 0).ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidData, "Unterminated local file path"))?;
        Ok(PathBuf::from(std::ffi::OsStr::from_bytes(&path[..end])))
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
    { Err(std::io::Error::new(std::io::ErrorKind::Unsupported, "Local file handle validation requires a desktop platform")) }
}

fn open_page_resource(root: &Path, path: &Path) -> Result<std::fs::File, StatusCode> {
    let path = path.canonicalize().map_err(|_| StatusCode::NOT_FOUND)?;
    if !path.starts_with(root) { return Err(StatusCode::FORBIDDEN); }
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        options.custom_flags(OPEN_REPARSE_POINT);
    }
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(target_os = "macos")]
    {
        use std::os::unix::fs::OpenOptionsExt;
        const NOFOLLOW: i32 = 0x100;
        const NONBLOCK: i32 = 0x4;
        options.custom_flags(NOFOLLOW | NONBLOCK);
    }
    let file = options.open(path).map_err(|_| StatusCode::NOT_FOUND)?;
    if !file.metadata().map_err(|_| StatusCode::NOT_FOUND)?.is_file() { return Err(StatusCode::NOT_FOUND); }
    let actual = opened_file_path(&file).map_err(|_| StatusCode::FORBIDDEN)?;
    if !actual.starts_with(root) { return Err(StatusCode::FORBIDDEN); }
    Ok(file)
}

fn serve(grant: &PageGrant, request: &Request<Vec<u8>>) -> Result<Response<Cow<'static, [u8]>>, StatusCode> {
    if !local_pages_allowed() || !grant.active.load(Ordering::Acquire) { return Err(StatusCode::FORBIDDEN); }
    let url = url::Url::parse(&request.uri().to_string()).map_err(|_| StatusCode::BAD_REQUEST)?;
    if !page_matches(&grant, &url) { return Err(StatusCode::FORBIDDEN); }
    if request.method() == Method::OPTIONS { return Ok(response(StatusCode::NO_CONTENT)); }
    if request.method() != Method::GET && request.method() != Method::HEAD { return Err(StatusCode::METHOD_NOT_ALLOWED); }
    let relative = decode_path(url.path())?;
    let mut path = grant.page.root.join(relative);
    if path.is_dir() { path = path.join("index.html"); }
    let mut file = open_page_resource(&grant.page.root, &path)?;
    let metadata = file.metadata().map_err(|_| StatusCode::NOT_FOUND)?;
    if !metadata.is_file() { return Err(StatusCode::NOT_FOUND); }
    let size = metadata.len();
    let selected = request.headers().get(header::RANGE).map(|value| value.to_str().map_err(|_| StatusCode::RANGE_NOT_SATISFIABLE)).transpose()?;
    let (start, end) = match range(selected, size) {
        Ok(range) => range,
        Err(error) => { let mut response = response(error); if let Ok(value) = HeaderValue::from_str(&format!("bytes */{size}")) { response.headers_mut().insert(header::CONTENT_RANGE, value); } return Ok(response); }
    };
    if end - start > MAX_BODY { return Err(StatusCode::PAYLOAD_TOO_LARGE); }
    let mut response = response(if selected.is_some() { StatusCode::PARTIAL_CONTENT } else { StatusCode::OK });
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(media_type(&path)));
    headers.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    if let Ok(value) = HeaderValue::from_str(&(end - start).to_string()) { headers.insert(header::CONTENT_LENGTH, value); }
    if selected.is_some() { if let Ok(value) = HeaderValue::from_str(&format!("bytes {start}-{}/{size}", end - 1)) { headers.insert(header::CONTENT_RANGE, value); } }
    if request.method() == Method::GET {
        let mut body = Vec::with_capacity((end - start) as usize);
        file.seek(SeekFrom::Start(start)).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        file.take(end - start).read_to_end(&mut body).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        if body.len() as u64 != end - start || !grant.active.load(Ordering::Acquire) { return Err(StatusCode::CONFLICT); }
        *response.body_mut() = Cow::Owned(body);
    }
    Ok(response)
}

pub fn configure_local_pages<'a>(builder: wry::WebViewBuilder<'a>, tab_id: &str) -> wry::WebViewBuilder<'a> {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let scheme = format!("{SCHEME}-{:024x}", NEXT.fetch_add(1, Ordering::Relaxed));
    let slot = Arc::new(PageSlot { scheme: scheme.clone(), view_id: OnceLock::new(), grant: Mutex::new(None) });
    {
        let mut slots = slots().lock().unwrap_or_else(|error| error.into_inner());
        slots.retain(|_, slot| slot.strong_count() > 0);
        slots.insert(tab_id.to_string(), Arc::downgrade(&slot));
    }
    static INFLIGHT: AtomicUsize = AtomicUsize::new(0);
    struct Permit(&'static AtomicUsize);
    impl Drop for Permit { fn drop(&mut self) { self.0.fetch_sub(1, Ordering::AcqRel); } }
    builder.with_asynchronous_custom_protocol(scheme, move |view_id, request, responder| {
        if slot.view_id.get().is_none_or(|expected| expected != view_id) { responder.respond(response(StatusCode::FORBIDDEN)); return; }
        let grant = slot.grant.lock().unwrap_or_else(|error| error.into_inner()).clone();
        let Some(grant) = grant else { responder.respond(response(StatusCode::FORBIDDEN)); return; };
        if INFLIGHT.fetch_add(1, Ordering::AcqRel) >= 16 { INFLIGHT.fetch_sub(1, Ordering::AcqRel); responder.respond(response(StatusCode::SERVICE_UNAVAILABLE)); return; }
        let permit = Permit(&INFLIGHT);
        let responder = Arc::new(Mutex::new(Some(responder)));
        let worker_responder = responder.clone();
        if let Err(error) = std::thread::Builder::new().name("local-page-resource".into()).spawn(move || {
            let _permit = permit;
            let result = serve(&grant, &request).unwrap_or_else(response);
            if let Some(responder) = worker_responder.lock().unwrap_or_else(|error| error.into_inner()).take() { responder.respond(result); }
        }) {
            crate::diagnostics::log::warn(&format!("Local page resource worker failed to start: {error}"));
            if let Some(responder) = responder.lock().unwrap_or_else(|error| error.into_inner()).take() { responder.respond(response(StatusCode::SERVICE_UNAVAILABLE)); }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_parent_paths_encoded_separators_and_sensitive_components() {
        assert!(decode_path("/assets/main.js").is_ok());
        for path in ["/../private", "/%2e%2e/private", "/a/%2e%2e/private", "/%5c..%5cprivate", "/.env", "/.ssh/id_rsa", "/C%3a/secret", "/a%00.html"] { assert!(decode_path(path).is_err(), "{path}"); }
    }

    #[test]
    fn local_origin_and_ranges_are_explicit() {
        assert!(is_native_local_url("kimi-local-000000000000000000000001://page/index.html"));
        assert!(is_native_local_url("http://kimi-local-000000000000000000000001.page/index.html"));
        assert!(!is_native_local_url("https://example.test/kimi-local"));
        assert_eq!(range(Some("bytes=3-5"), 9), Ok((3, 6)));
        assert_eq!(range(Some("bytes=-4"), 9), Ok((5, 9)));
        assert!(range(Some("bytes=10-"), 9).is_err());
    }
}
