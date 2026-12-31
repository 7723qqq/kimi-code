//! Port of `packages/app-client/src/composables/useFilePreview.ts`.
//!
//! File previews resolve session/workspace ownership through the shared stores
//! and route reads and editor actions through the active daemon API.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use serde_json::Value;

use crate::packages::app_core::src::lib::is_absolute_local_path::isAbsoluteLocalPath;
use crate::packages::app_core::src::lib::normalize_relative_path::normalize_relative_path;
use crate::packages::app_core::src::lib::path_relative_to::path_relative_to;
use crate::packages::app_core::src::lib::resolve_local_path::resolve_local_path;

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useFilePreview.ts";
pub const TS_LINES: usize = 453;

pub const TS_FUNCTIONS: &[&str] = &["useFilePreview"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("FilePreviewClient", "interface"),
    ("UseFilePreviewOptions", "interface"),
    ("useFilePreview", "function"),
];

pub const FS_PATH_NOT_FOUND: i64 = 40409;
pub const FS_TOO_LARGE: i64 = 41302;
pub const MAX_BINARY_SAMPLE: usize = 4096;

pub const MEDIA_PREVIEW_MIME: &[(&str, &str)] = &[
    (".png", "image/png"),
    (".jpg", "image/jpeg"),
    (".jpeg", "image/jpeg"),
    (".gif", "image/gif"),
    (".webp", "image/webp"),
    (".bmp", "image/bmp"),
    (".ico", "image/x-icon"),
    (".avif", "image/avif"),
    (".pdf", "application/pdf"),
];

/// `mediaMimeForPath`: the MIME for a known media extension (case-insensitive).
pub fn media_mime_for_path(path: &str) -> Option<&'static str> {
    let dot = path.rfind('.')?;
    let extension = &path[dot..];
    if extension.contains('/') || extension.contains('\\') {
        return None;
    }
    MEDIA_PREVIEW_MIME
        .iter()
        .find(|(candidate, _)| candidate.eq_ignore_ascii_case(extension))
        .map(|(_, mime)| *mime)
}

/// `looksBinary`: a NUL byte in the sample.
pub fn looks_binary(sample: &[u8]) -> bool {
    sample.contains(&0)
}

/// `normalizeAbsolutePath`: collapse `.`/`..` and repeated separators; a drive
/// keeps `c:` and UNC paths are left alone.
pub fn normalize_absolute_path(path: &str) -> String {
    if path.starts_with("\\\\") {
        return path.to_string();
    }
    let bytes = path.as_bytes();
    let drive = if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        path[..2].to_string()
    } else {
        String::new()
    };
    let rest = &path[drive.len()..];
    let mut out: Vec<&str> = Vec::new();
    for part in rest.split(['\\', '/']) {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." {
            out.pop();
            continue;
        }
        out.push(part);
    }
    if drive.is_empty() {
        format!("/{}", out.join("/"))
    } else {
        format!("{drive}/{}", out.join("/"))
    }
}

/// `trimTrailingSlash`: keep a single-character path as is.
pub fn trim_trailing_slash(path: &str) -> String {
    if path.len() > 1 {
        path.trim_end_matches('/').to_string()
    } else {
        path.to_string()
    }
}

/// `toClientPath`: relative paths resolve against a non-cwd root.
pub fn to_client_path(path: &str, root: &str, cwd: &str) -> String {
    if root.is_empty() || root == cwd || isAbsoluteLocalPath(path) {
        return path.to_string();
    }
    format!("{}/{}", trim_trailing_slash(root), path)
}

/// Splits on either separator and reports whether any `..` remains.
pub fn has_parent_segment(path: &str) -> bool {
    path.split(['\\', '/']).any(|segment| segment == "..")
}

/// `workspaceRelativePath`: relative to the root, rejecting escapes.
pub fn workspace_relative_path(abs_path: &str, root: &str) -> Option<String> {
    let relative = path_relative_to(abs_path, root)?;
    if has_parent_segment(&relative) {
        return None;
    }
    let normalized = normalize_relative_path(&relative);
    if normalized.is_empty() {
        None
    } else {
        Some(normalized)
    }
}

/// `previewAbsolutePath`: the normalized path resolved against the root.
pub fn preview_absolute_path(target_path: &str, normalized: Option<&str>, root: &str) -> String {
    match normalized {
        None => target_path.to_string(),
        Some(normalized) => {
            if root.is_empty() {
                normalized.to_string()
            } else {
                resolve_local_path(root, normalized)
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NormalizedPreviewPath {
    Path(String),
    Error(&'static str),
}

pub const ERROR_EMPTY_PATH: &str = "filePreview.errors.emptyPath";
pub const ERROR_UNSUPPORTED_PATH: &str = "filePreview.errors.unsupportedPath";
pub const ERROR_OUTSIDE_WORKSPACE: &str = "filePreview.errors.outsideWorkspace";
pub const ERROR_IS_DIRECTORY: &str = "filePreview.errors.isDirectory";

/// `normalizePreviewPath`: trims, rejects URLs/`~`/escapes, requires absolute
/// paths to stay under the root, and rejects empty results.
pub fn normalize_preview_path(input_path: &str, root: &str) -> NormalizedPreviewPath {
    let raw = input_path.trim();
    if raw.is_empty() {
        return NormalizedPreviewPath::Error(ERROR_EMPTY_PATH);
    }
    if is_scheme_url(raw) {
        return NormalizedPreviewPath::Error(ERROR_UNSUPPORTED_PATH);
    }
    if raw.starts_with('~') {
        return NormalizedPreviewPath::Error(ERROR_OUTSIDE_WORKSPACE);
    }
    let cwd = trim_trailing_slash(root);
    if raw.starts_with('/') {
        if cwd.is_empty() || (raw != cwd && !raw.starts_with(&format!("{cwd}/"))) {
            return NormalizedPreviewPath::Error(ERROR_OUTSIDE_WORKSPACE);
        }
        let relative = if raw == cwd { "" } else { &raw[cwd.len() + 1..] };
        if has_parent_segment(relative) {
            return NormalizedPreviewPath::Error(ERROR_OUTSIDE_WORKSPACE);
        }
        let path = normalize_relative_path(relative);
        return if path.is_empty() {
            NormalizedPreviewPath::Error(ERROR_IS_DIRECTORY)
        } else {
            NormalizedPreviewPath::Path(path)
        };
    }
    if has_parent_segment(raw) {
        return NormalizedPreviewPath::Error(ERROR_OUTSIDE_WORKSPACE);
    }
    let path = normalize_relative_path(raw);
    if path.is_empty() {
        NormalizedPreviewPath::Error(ERROR_EMPTY_PATH)
    } else {
        NormalizedPreviewPath::Path(path)
    }
}

/// `^[a-z][a-z0-9+.-]*://` (case-insensitive).
fn is_scheme_url(raw: &str) -> bool {
    let Some((scheme, rest)) = raw.split_once("://") else {
        return false;
    };
    !scheme.is_empty()
        && scheme.starts_with(|ch: char| ch.is_ascii_alphabetic())
        && scheme.chars().all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '+' | '.' | '-'))
        && rest.len() < raw.len()
}

/// `fsTooLargeTotalSize`: the `(<n> bytes >` prefix of the daemon message when
/// it is a safe integer.
pub fn fs_too_large_total_size(message: &str) -> Option<u64> {
    let start = message.find('(')?;
    let rest = &message[start + 1..];
    let end = rest.find(" bytes >")?;
    let digits = &rest[..end];
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    digits.parse::<u64>().ok().filter(|value| *value <= 9_007_199_254_740_991)
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FileReadError {
    pub api_code: Option<i64>,
    pub file_too_large: bool,
    pub message: String,
}

pub fn is_not_found_error(error: &FileReadError) -> bool {
    error.api_code == Some(FS_PATH_NOT_FOUND)
}

pub fn is_fs_too_large_error(error: &FileReadError) -> bool {
    error.api_code == Some(FS_TOO_LARGE) || error.file_too_large
}

/// `settleLoadingState`: a preserved load ends "refreshing", otherwise "loading".
pub fn settle_loading_state(preserve: bool) -> &'static str {
    if preserve {
        "refreshing"
    } else {
        "loading"
    }
}

/// `refreshFilePreview` guard: only with a target and no refresh in flight.
pub fn can_refresh_preview(has_target: bool, refreshing: bool) -> bool {
    has_target && !refreshing
}

/// `previewExternalActions`: a target and a normalized path are both needed.
pub fn preview_external_actions(has_target: bool, has_normalized_path: bool) -> bool {
    has_target && has_normalized_path
}

/// `previewDownloadUrl` is only non-null for a normalized path.
pub fn preview_download_path(normalized: Option<&str>, root: &str, cwd: &str) -> Option<String> {
    let path = normalized?;
    Some(to_client_path(path, root, cwd))
}

pub const FILE_PREVIEW_MAX_BYTES: usize = 10_485_760;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FilePreviewTarget {
    pub path: String,
    pub content: Option<String>,
    pub line: Option<usize>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FilePreviewData {
    pub path: String,
    pub content: String,
    pub encoding: String,
    pub mime: String,
    pub is_binary: bool,
    pub size: u64,
    pub truncated: bool,
}

pub trait FilePreviewClient {
    fn cwd(&self) -> String;
    fn configured_root(&self) -> Option<String> {
        None
    }
    fn get_file_download_url(&self, path: &str) -> Option<String>;
    fn get_fs_home(&self) -> Option<String>;
    fn read_host_file_content(&self, path: &str) -> Result<FilePreviewData, FileReadError>;
    fn read_file_content(&self, path: &str) -> Result<Option<FilePreviewData>, FileReadError>;
    fn read_workspace_file_blob(
        &self,
        path: &str,
        prefix_bytes: Option<usize>,
    ) -> Result<Option<(Vec<u8>, String)>, FileReadError>;
    fn open_workspace_file(&mut self, path: &str, line: Option<usize>) -> bool;
    fn reveal_workspace_file(&mut self, path: &str) -> bool;
    fn translate(&self, key: &str, path: Option<&str>) -> String {
        match path {
            Some(p) => format!("{key}:{p}"),
            None => key.to_string(),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct DesktopFilePreviewClient {
    pub working_dir: String,
}

fn preview_read_error(message: String) -> FileReadError {
    let error = super::useWorkspaceFiles::workspace_files_error(message);
    FileReadError { api_code: error.code, file_too_large: error.is_file_too_large, message: error.message }
}

impl DesktopFilePreviewClient {
    fn workspace_host_id(&self) -> Option<String> {
        use super::useWorkspaceFiles::{DesktopWorkspaceFilesHost, WorkspaceFilesHost};
        let host = DesktopWorkspaceFilesHost::default();
        let session = host.active_session_id().and_then(|id| host.session(&id));
        super::useWorkspaceFiles::use_workspace_files().session_host_id(&host, session.as_ref())
    }

    fn device_call(&self, method: &str, params: Value) -> Result<Value, FileReadError> {
        crate::packages::app_client::src::client::deps::get_device_api(self.workspace_host_id().as_deref()).and_then(|api| api.call(method, &params)).map_err(preview_read_error)
    }
}

impl FilePreviewClient for DesktopFilePreviewClient {
    fn cwd(&self) -> String {
        if !self.working_dir.is_empty() { return self.working_dir.clone(); }
        let sessions = crate::packages::app_client::src::stores::sessions::sessions_store_snapshot();
        sessions.active_session_id.as_ref().and_then(|id| sessions.sessions.iter().find(|session| &session.id == id)).map(|session| session.cwd.clone())
            .unwrap_or_else(|| crate::packages::app_client::src::stores::workspaces::workspacesStore().activePanelRoot())
    }
    fn configured_root(&self) -> Option<String> {
        let root = crate::packages::app_client::src::stores::workspaces::workspacesStore().activePanelRoot();
        (!root.is_empty()).then_some(root)
    }
    fn get_file_download_url(&self, path: &str) -> Option<String> {
        super::useWorkspaceFiles::use_workspace_files().get_file_download_url(&super::useWorkspaceFiles::DesktopWorkspaceFilesHost::default(), path)
    }
    fn get_fs_home(&self) -> Option<String> { self.device_call("getFsHome", serde_json::json!([])).ok()?.get("home").and_then(Value::as_str).map(str::to_string) }
    fn read_host_file_content(&self, path: &str) -> Result<FilePreviewData, FileReadError> {
        let value = self.device_call("readHostFileContent", serde_json::json!([path]))?;
        let file = super::useWorkspaceFiles::workspace_read_result(&value).map_err(|error| preview_read_error(error.message))?;
        Ok(FilePreviewData { path: path.into(), content: file.content, encoding: file.encoding, mime: file.mime,
            is_binary: file.is_binary, size: value.get("size").and_then(Value::as_u64).unwrap_or(0), truncated: file.truncated })
    }
    fn read_file_content(&self, path: &str) -> Result<Option<FilePreviewData>, FileReadError> {
        let mut state = crate::packages::app_client::src::stores::files::FileDiffState::default();
        let mut host = super::useFileDiffs::DesktopFileDiffsHost { active_session: crate::packages::app_client::src::stores::sessions::active_session_id() };
        super::useFileDiffs::UseFileDiffs::new(&mut state, &mut host).read_file_content(path)
            .map(|file| file.map(|file| FilePreviewData { path: file.path, content: file.content, encoding: file.encoding, mime: file.mime,
                is_binary: file.isBinary, size: file.size, truncated: file.truncated }))
            .map_err(|error| FileReadError { api_code: Some(error.code), file_too_large: error.code == FS_TOO_LARGE, message: error.message })
    }
    fn read_workspace_file_blob(&self, path: &str, prefix_bytes: Option<usize>) -> Result<Option<(Vec<u8>, String)>, FileReadError> {
        super::useWorkspaceFiles::use_workspace_files().read_workspace_file_blob(&super::useWorkspaceFiles::DesktopWorkspaceFilesHost::default(), path, prefix_bytes)
            .map(|blob| blob.map(|blob| (blob.bytes, blob.mime))).map_err(|error| preview_read_error(error.message))
    }
    fn open_workspace_file(&mut self, path: &str, line: Option<usize>) -> bool {
        super::useWorkspaceFiles::use_workspace_files().open_workspace_file(&mut super::useWorkspaceFiles::DesktopWorkspaceFilesHost::default(), path, line)
    }
    fn reveal_workspace_file(&mut self, path: &str) -> bool {
        super::useWorkspaceFiles::use_workspace_files().reveal_workspace_file(&mut super::useWorkspaceFiles::DesktopWorkspaceFilesHost::default(), path)
    }
    fn translate(&self, key: &str, path: Option<&str>) -> String {
        crate::packages::app_client::src::client::deps::t(key, path.map(|path| serde_json::json!({ "path": path })).as_ref())
    }
}

fn expand_preview_tilde(path: &str, home: &str) -> String {
    if path == "~" {
        return home.to_string();
    }
    if let Some(rest) = path.strip_prefix("~/") {
        return format!("{}/{}", home.trim_end_matches(['/', '\\']), rest);
    }
    path.to_string()
}

#[derive(Clone, Debug, Default)]
pub struct FilePreviewController {
    pub preview_target: Option<FilePreviewTarget>,
    pub preview_file: Option<FilePreviewData>,
    pub preview_loading: bool,
    pub preview_error: Option<String>,
    pub preview_normalized_path: Option<String>,
    pub preview_loaded_seq: u64,
    pub preview_load_started_seq: u64,
    pub preview_refreshing: bool,
    pub preview_root: String,
    pub preview_request_seq: u64,
    pub preview_media_url: Option<String>,
    pub preview_media_bytes: Option<Vec<u8>>,
}

impl FilePreviewController {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn current_root(&self, client: &dyn FilePreviewClient) -> String {
        if !self.preview_root.is_empty() {
            self.preview_root.clone()
        } else {
            client.cwd()
        }
    }

    pub fn set_media_blob(&mut self, blob: Option<(Vec<u8>, String)>) -> bool {
        if blob.as_ref().is_some_and(|(bytes, _)| bytes.len() > super::useWorkspaceFiles::IMAGE_STREAM_MAX_BYTES) { return false; }
        self.preview_media_bytes = None;
        self.preview_media_url = None;
        if let Some((bytes, mime)) = blob {
            self.preview_media_url = Some(format!("data:{mime};base64,{}", crate::packages::app_core::src::api::daemon::client::blob_to_base64(&bytes)));
            self.preview_media_bytes = Some(bytes);
        }
        true
    }

    pub fn preview_download_url(&self, client: &dyn FilePreviewClient) -> Option<String> {
        let path = preview_download_path(
            self.preview_normalized_path.as_deref(),
            &self.current_root(client),
            &client.cwd(),
        )?;
        client.get_file_download_url(&path)
    }

    pub fn preview_external_actions(&self) -> bool {
        preview_external_actions(self.preview_target.is_some(), self.preview_normalized_path.is_some())
    }

    pub fn preview_absolute_path(&self, client: &dyn FilePreviewClient) -> Option<String> {
        let target = self.preview_target.as_ref()?;
        Some(preview_absolute_path(
            &target.path,
            self.preview_normalized_path.as_deref(),
            &self.current_root(client),
        ))
    }

    pub fn workspace_not_found_message(&self, client: &dyn FilePreviewClient, path: &str) -> String {
        let cwd = trim_trailing_slash(&self.current_root(client));
        if cwd.is_empty() {
            client.translate("filePreview.errors.notFound", None)
        } else {
            client.translate("filePreview.errors.notFoundInWorkspace", Some(&format!("{cwd}/{path}")))
        }
    }

    pub fn settle_loading_state(&mut self, preserve: bool) {
        if preserve {
            self.preview_refreshing = false;
        } else {
            self.preview_loading = false;
        }
    }

    pub fn open_streamed_media_preview(
        &mut self,
        client: &dyn FilePreviewClient,
        path: &str,
        mime: &str,
        request_seq: u64,
        preserve: bool,
    ) {
        let client_path = to_client_path(path, &self.current_root(client), &client.cwd());
        match client.read_workspace_file_blob(&client_path, None) {
            Ok(Some((bytes, actual_mime))) => {
                if request_seq != self.preview_request_seq {
                    return;
                }
                let mime = if actual_mime.is_empty() { mime.to_string() } else { actual_mime };
                let size = bytes.len() as u64;
                if !self.set_media_blob(Some((bytes, mime.clone()))) {
                    if !preserve { self.preview_error = Some(client.translate("filePreview.errors.tooLarge", None)); }
                    self.settle_loading_state(preserve); return;
                }
                self.preview_file = Some(FilePreviewData {
                    path: path.to_string(),
                    content: String::new(),
                    encoding: "base64".to_string(),
                    mime: mime.to_string(),
                    is_binary: true,
                    size,
                    truncated: false,
                });
                self.preview_loaded_seq += 1;
            }
            Ok(None) => {
                if request_seq == self.preview_request_seq && !preserve {
                    self.preview_error = Some(client.translate("filePreview.errors.loadFailed", None));
                }
            }
            Err(err) => {
                if request_seq == self.preview_request_seq && !preserve {
                    self.preview_error = Some(if is_not_found_error(&err) {
                        self.workspace_not_found_message(client, path)
                    } else {
                        client.translate("filePreview.errors.loadFailed", None)
                    });
                }
            }
        }
        if request_seq == self.preview_request_seq {
            self.settle_loading_state(preserve);
        }
    }

    pub fn open_truncated_text_preview(
        &mut self,
        client: &dyn FilePreviewClient,
        path: &str,
        request_seq: u64,
        preserve: bool,
        total_size: Option<u64>,
    ) {
        let client_path = to_client_path(path, &self.current_root(client), &client.cwd());
        match client.read_workspace_file_blob(&client_path, Some(FILE_PREVIEW_MAX_BYTES)) {
            Ok(Some((bytes, mime))) => {
                if request_seq != self.preview_request_seq {
                    return;
                }
                let sample_len = bytes.len().min(MAX_BINARY_SAMPLE);
                if mime == "application/octet-stream" || looks_binary(&bytes[..sample_len]) {
                    if !preserve {
                        self.preview_error = Some(client.translate("filePreview.errors.tooLarge", None));
                    }
                    return;
                }
                let head_len = bytes.len().min(FILE_PREVIEW_MAX_BYTES);
                let head = String::from_utf8_lossy(&bytes[..head_len]).into_owned();
                self.preview_file = Some(FilePreviewData {
                    path: path.to_string(),
                    content: head,
                    encoding: "utf-8".to_string(),
                    mime: "text/plain".to_string(),
                    is_binary: false,
                    size: total_size.unwrap_or(bytes.len() as u64),
                    truncated: true,
                });
                self.preview_loaded_seq += 1;
            }
            Ok(None) => {
                if request_seq == self.preview_request_seq && !preserve {
                    self.preview_error = Some(client.translate("filePreview.errors.tooLarge", None));
                }
            }
            Err(err) => {
                if request_seq == self.preview_request_seq && !preserve {
                    self.preview_error = Some(if is_not_found_error(&err) {
                        self.workspace_not_found_message(client, path)
                    } else {
                        client.translate("filePreview.errors.tooLarge", None)
                    });
                }
            }
        }
    }

    pub fn open_file_preview(
        &mut self,
        client: &dyn FilePreviewClient,
        mut target: FilePreviewTarget,
        preserve_current: bool,
    ) {
        self.preview_request_seq += 1;
        let request_seq = self.preview_request_seq;
        let preserve = preserve_current && self.preview_file.is_some();
        if !preserve {
            self.preview_root = client.configured_root().unwrap_or_else(|| client.cwd());
            self.preview_file = None;
            self.preview_error = None;
            self.preview_loading = true;
            self.preview_refreshing = false;
            self.set_media_blob(None);
            self.preview_normalized_path = None;
        } else {
            self.preview_refreshing = true;
        }
        self.preview_target = Some(target.clone());

        if let Some(content) = target.content.clone() {
            self.preview_loading = false;
            self.preview_refreshing = false;
            self.preview_file = Some(FilePreviewData {
                path: target.path,
                size: content.len() as u64,
                content,
                encoding: "utf-8".to_string(),
                mime: "text/markdown".to_string(),
                is_binary: false,
                truncated: false,
            });
            return;
        }

        self.preview_load_started_seq += 1;

        if target.path == "~" || target.path.starts_with("~/") {
            if let Some(home) = client.get_fs_home() {
                if request_seq != self.preview_request_seq {
                    return;
                }
                if !home.is_empty() {
                    target.path = expand_preview_tilde(&target.path, &home);
                }
            }
        }

        if !isAbsoluteLocalPath(&target.path) && has_parent_segment(&target.path) {
            let cwd = trim_trailing_slash(&self.current_root(client));
            if !cwd.is_empty() {
                target.path = normalize_absolute_path(&format!("{cwd}/{}", target.path));
            }
        }

        if isAbsoluteLocalPath(&target.path) {
            target.path = normalize_absolute_path(&target.path);
            self.preview_target = Some(target.clone());
            if let Some(rel) = workspace_relative_path(&target.path, &self.current_root(client)) {
                target.path = rel;
            } else {
                match client.read_host_file_content(&target.path) {
                    Ok(data) => {
                        if request_seq != self.preview_request_seq {
                            return;
                        }
                        self.preview_normalized_path = None;
                        self.preview_file = Some(FilePreviewData {
                            path: target.path,
                            ..data
                        });
                        self.preview_loaded_seq += 1;
                    }
                    Err(err) => {
                        if request_seq != self.preview_request_seq {
                            return;
                        }
                        if !preserve {
                            self.preview_error = Some(if is_not_found_error(&err) {
                                client.translate("filePreview.errors.notFound", None)
                            } else if err.file_too_large {
                                client.translate("filePreview.errors.tooLarge", None)
                            } else if !err.message.is_empty() {
                                err.message
                            } else {
                                client.translate("filePreview.errors.loadFailed", None)
                            });
                        }
                    }
                }
                if request_seq == self.preview_request_seq {
                    self.settle_loading_state(preserve);
                }
                return;
            }
        }

        let normalized = match normalize_preview_path(&target.path, &self.current_root(client)) {
            NormalizedPreviewPath::Path(p) => p,
            NormalizedPreviewPath::Error(err_key) => {
                self.preview_loading = false;
                self.preview_refreshing = false;
                self.preview_error = Some(client.translate(err_key, None));
                return;
            }
        };
        self.preview_normalized_path = Some(normalized.clone());

        if let Some(mime) = media_mime_for_path(&normalized) {
            self.open_streamed_media_preview(client, &normalized, mime, request_seq, preserve);
            return;
        }

        let client_path = to_client_path(&normalized, &self.current_root(client), &client.cwd());
        match client.read_file_content(&client_path) {
            Ok(Some(mut data)) => {
                if request_seq != self.preview_request_seq {
                    return;
                }
                if data.path.is_empty() {
                    data.path = normalized;
                }
                self.preview_file = Some(data);
                self.preview_loaded_seq += 1;
            }
            Ok(None) => {
                if request_seq == self.preview_request_seq && !preserve {
                    self.preview_error = Some(client.translate("filePreview.errors.loadFailed", None));
                }
            }
            Err(err) => {
                if request_seq != self.preview_request_seq {
                    return;
                }
                if is_fs_too_large_error(&err) {
                    let total = fs_too_large_total_size(&err.message);
                    self.open_truncated_text_preview(client, &normalized, request_seq, preserve, total);
                } else if !preserve {
                    self.preview_error = Some(if is_not_found_error(&err) {
                        self.workspace_not_found_message(client, &normalized)
                    } else if !err.message.is_empty() {
                        err.message
                    } else {
                        client.translate("filePreview.errors.loadFailed", None)
                    });
                }
            }
        }
        if request_seq == self.preview_request_seq {
            self.settle_loading_state(preserve);
        }
    }

    pub fn reset_file_preview(&mut self) {
        self.preview_request_seq += 1;
        self.preview_target = None;
        self.preview_normalized_path = None;
        self.preview_file = None;
        self.preview_error = None;
        self.preview_loading = false;
        self.preview_refreshing = false;
        self.set_media_blob(None);
    }

    pub fn close_file_preview(&mut self) {
        self.reset_file_preview();
    }

    pub fn refresh_file_preview(&mut self, client: &dyn FilePreviewClient) {
        let Some(target) = self.preview_target.clone() else {
            return;
        };
        if !can_refresh_preview(true, self.preview_refreshing) {
            return;
        }
        self.open_file_preview(client, target, true);
    }

    pub fn open_preview_in_editor(&self, client: &mut dyn FilePreviewClient) {
        let path = self
            .preview_file
            .as_ref()
            .map(|f| f.path.clone())
            .or_else(|| self.preview_target.as_ref().map(|t| t.path.clone()));
        let Some(path) = path else {
            return;
        };
        let line = self.preview_target.as_ref().and_then(|t| t.line);
        let client_path = to_client_path(&path, &self.current_root(client), &client.cwd());
        let _ = client.open_workspace_file(&client_path, line);
    }

    pub fn reveal_preview_file(&self, client: &mut dyn FilePreviewClient) {
        let path = self
            .preview_file
            .as_ref()
            .map(|f| f.path.clone())
            .or_else(|| self.preview_target.as_ref().map(|t| t.path.clone()));
        let Some(path) = path else {
            return;
        };
        let client_path = to_client_path(&path, &self.current_root(client), &client.cwd());
        let _ = client.reveal_workspace_file(&client_path);
    }
}

pub fn use_file_preview() -> FilePreviewController {
    FilePreviewController::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn maps_media_mimes() {
        assert_eq!(media_mime_for_path("a/b/shot.PNG"), Some("image/png"));
        assert_eq!(media_mime_for_path("doc.pdf"), Some("application/pdf"));
        assert_eq!(media_mime_for_path("notes.txt"), None);
        assert_eq!(media_mime_for_path("no-extension"), None);
        assert_eq!(media_mime_for_path("dir.png/file"), None);
    }

    #[core::prelude::v1::test]
    fn normalizes_paths() {
        assert_eq!(normalize_absolute_path("/a/./b/../c//d"), "/a/c/d");
        assert_eq!(normalize_absolute_path("C:\\repo\\a\\..\\b"), "C:/repo/b");
        assert_eq!(normalize_absolute_path("\\\\server\\share"), "\\\\server\\share");
        assert_eq!(normalize_absolute_path("rel"), "/rel");
        assert_eq!(trim_trailing_slash("/a/b/"), "/a/b");
        assert_eq!(trim_trailing_slash("/"), "/");
        assert_eq!(trim_trailing_slash("x"), "x");
        assert!(looks_binary(&[1, 0, 2]));
        assert!(!looks_binary(&[1, 2, 3]));
    }

    #[core::prelude::v1::test]
    fn computes_client_and_relative_paths() {
        assert_eq!(to_client_path("a.rs", "", "/repo"), "a.rs");
        assert_eq!(to_client_path("a.rs", "/repo", "/repo"), "a.rs");
        assert_eq!(to_client_path("a.rs", "/other/", "/repo"), "/other/a.rs");
        assert_eq!(to_client_path("/abs/a.rs", "/other", "/repo"), "/abs/a.rs");
        assert!(has_parent_segment("a/../b"));
        assert!(has_parent_segment("a\\..\\b"));
        assert!(!has_parent_segment("a/b"));
        assert_eq!(workspace_relative_path("/repo/src/a.rs", "/repo"), Some("src/a.rs".to_string()));
        assert_eq!(workspace_relative_path("/repo/../escape.rs", "/repo"), None);
        assert_eq!(workspace_relative_path("/repo", "/repo"), None);
        assert_eq!(preview_absolute_path("x", None, "/repo"), "x");
        assert_eq!(preview_absolute_path("x", Some("a/b"), ""), "a/b");
        assert_eq!(preview_absolute_path("x", Some("a/b"), "/repo"), resolve_local_path("/repo", "a/b"));
    }

    #[core::prelude::v1::test]
    fn validates_preview_paths() {
        assert_eq!(normalize_preview_path("  ", "/repo"), NormalizedPreviewPath::Error(ERROR_EMPTY_PATH));
        assert_eq!(normalize_preview_path("https://x/y", "/repo"), NormalizedPreviewPath::Error(ERROR_UNSUPPORTED_PATH));
        assert_eq!(normalize_preview_path("~/x", "/repo"), NormalizedPreviewPath::Error(ERROR_OUTSIDE_WORKSPACE));
        assert_eq!(normalize_preview_path("/elsewhere/x", "/repo"), NormalizedPreviewPath::Error(ERROR_OUTSIDE_WORKSPACE));
        assert_eq!(normalize_preview_path("/repo/../x", "/repo"), NormalizedPreviewPath::Error(ERROR_OUTSIDE_WORKSPACE));
        assert_eq!(normalize_preview_path("/repo", "/repo"), NormalizedPreviewPath::Error(ERROR_IS_DIRECTORY));
        assert_eq!(normalize_preview_path("/repo/src/a.rs", "/repo/"), NormalizedPreviewPath::Path("src/a.rs".to_string()));
        assert_eq!(normalize_preview_path("../x", "/repo"), NormalizedPreviewPath::Error(ERROR_OUTSIDE_WORKSPACE));
        assert_eq!(normalize_preview_path("src/a.rs", "/repo"), NormalizedPreviewPath::Path("src/a.rs".to_string()));
        assert_eq!(normalize_preview_path("./", "/repo"), NormalizedPreviewPath::Error(ERROR_EMPTY_PATH));
    }

    #[core::prelude::v1::test]
    fn reads_too_large_sizes_and_settles() {
        assert_eq!(fs_too_large_total_size("Error (12345 bytes > 1000)"), Some(12345));
        assert_eq!(fs_too_large_total_size("no size here"), None);
        assert_eq!(fs_too_large_total_size("(abc bytes > 1)"), None);
        let not_found = FileReadError { api_code: Some(FS_PATH_NOT_FOUND), ..Default::default() };
        assert!(is_not_found_error(&not_found));
        assert!(!is_fs_too_large_error(&not_found));
        assert!(is_fs_too_large_error(&FileReadError { api_code: Some(FS_TOO_LARGE), ..Default::default() }));
        assert!(is_fs_too_large_error(&FileReadError { file_too_large: true, ..Default::default() }));
        assert_eq!(settle_loading_state(true), "refreshing");
        assert_eq!(settle_loading_state(false), "loading");
        assert!(can_refresh_preview(true, false));
        assert!(!can_refresh_preview(true, true));
        assert!(preview_external_actions(true, true));
        assert!(!preview_external_actions(true, false));
        assert_eq!(preview_download_path(None, "/repo", "/repo"), None);
        assert_eq!(preview_download_path(Some("a.rs"), "/repo", "/repo"), Some("a.rs".to_string()));
    }
}
