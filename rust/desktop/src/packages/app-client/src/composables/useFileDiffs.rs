//! Port of `packages/app-client/src/composables/useFileDiffs.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use crate::packages::app_client::src::stores::files::{DiffFullTexts, FileDiffState, FileDiffSignal};
use crate::packages::app_core::src::client::types::DiffViewLine;

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useFileDiffs.ts";
pub const TS_LINES: usize = 110;

pub const TS_FUNCTIONS: &[&str] = &["useFileDiffs"];

pub const TS_EXPORTS: &[(&str, &str)] = &[("useFileDiffs", "function")];

pub const FS_PATH_NOT_FOUND_CODE: i64 = 40409;
pub const FS_TOO_LARGE_CODE: i64 = 41302;
pub const WORKSPACE_READ_MAX_BYTES: u64 = 10_485_760;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FileReadResult {
    pub path: String,
    pub content: String,
    pub encoding: String,
    pub mime: String,
    pub languageId: Option<String>,
    pub isBinary: bool,
    pub size: u64,
    pub lineCount: Option<u64>,
    pub truncated: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FileContent {
    pub path: String,
    pub content: String,
    pub encoding: String,
    pub mime: String,
    pub languageId: Option<String>,
    pub isBinary: bool,
    pub size: u64,
    pub lineCount: Option<u64>,
    pub truncated: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FileDiffRead {
    pub path: String,
    pub length: u64,
    pub allow_external_symlinks: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FileDiffResult {
    pub diff: String,
    pub truncated: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DiffError {
    pub code: i64,
    pub message: String,
}

#[derive(Clone, Debug, Default)]
pub struct FileDiffLoadOptions {
    pub preserveCurrent: bool,
    pub root: Option<String>,
}

pub trait FileDiffsHost {
    fn active_session_id(&self) -> Option<String>;
    fn read_file(&mut self, session_id: &str, request: &FileDiffRead) -> Result<FileReadResult, DiffError>;
    fn get_file_diff(&mut self, session_id: &str, path: &str, root: Option<&str>, signal: &FileDiffSignal) -> Result<FileDiffResult, DiffError>;
    fn parse_diff(&mut self, diff: &str) -> Vec<DiffViewLine>;
    fn build_full_diff_texts(
        &mut self,
        rows: &[DiffViewLine],
        truncated: bool,
        read_new_text: &mut dyn FnMut(&mut dyn FileDiffsHost) -> Option<String>,
    ) -> Option<DiffFullTexts>;
    fn resolve_local_path(&mut self, root: &str, path: &str) -> String;
    fn log_warn(&mut self, message: &str);
}

#[derive(Clone, Debug, Default)]
pub struct DesktopFileDiffsHost {
    pub active_session: Option<String>,
}

fn diff_api_error(message: String) -> DiffError {
    let code = message.strip_prefix("api code ").and_then(|rest| rest.split_once(':')).and_then(|(code, _)| code.parse().ok()).unwrap_or(0);
    DiffError { code, message }
}

impl FileDiffsHost for DesktopFileDiffsHost {
    fn active_session_id(&self) -> Option<String> { self.active_session.clone() }
    fn read_file(&mut self, session_id: &str, request: &FileDiffRead) -> Result<FileReadResult, DiffError> {
        use serde_json::Value;
        let data = crate::packages::app_client::src::client::deps::get_kimi_web_api().and_then(|api| api.call("readFile", &serde_json::json!([session_id,
            { "path": request.path, "length": request.length, "allowExternalSymlinks": request.allow_external_symlinks }]))).map_err(diff_api_error)?;
        Ok(FileReadResult { path: data.get("path").and_then(Value::as_str).unwrap_or(&request.path).into(),
            content: data.get("content").and_then(Value::as_str).ok_or_else(|| diff_api_error("readFile: missing content".into()))?.into(),
            encoding: data.get("encoding").and_then(Value::as_str).unwrap_or("utf-8").into(), mime: data.get("mime").and_then(Value::as_str).unwrap_or("").into(),
            languageId: data.get("languageId").and_then(Value::as_str).map(str::to_string), isBinary: data.get("isBinary").and_then(Value::as_bool).unwrap_or(false),
            size: data.get("size").and_then(Value::as_u64).unwrap_or(0), lineCount: data.get("lineCount").and_then(Value::as_u64),
            truncated: data.get("truncated").and_then(Value::as_bool).unwrap_or(false) })
    }
    fn get_file_diff(&mut self, session_id: &str, path: &str, root: Option<&str>, signal: &FileDiffSignal) -> Result<FileDiffResult, DiffError> {
        if signal.is_aborted() { return Err(diff_api_error("aborted".into())); }
        let mut options = serde_json::json!({});
        if let Some(root) = root { options["root"] = serde_json::json!(root); }
        let data = crate::packages::app_client::src::client::deps::get_kimi_web_api().and_then(|api| api.call("getFileDiff", &serde_json::json!([session_id, path, options]))).map_err(diff_api_error)?;
        if signal.is_aborted() { return Err(diff_api_error("aborted".into())); }
        Ok(FileDiffResult { diff: data.get("diff").and_then(serde_json::Value::as_str).ok_or_else(|| diff_api_error("getFileDiff: missing diff".into()))?.into(),
            truncated: data.get("truncated").and_then(serde_json::Value::as_bool).unwrap_or(false) })
    }
    fn parse_diff(&mut self, diff: &str) -> Vec<DiffViewLine> { crate::packages::app_core::src::client::parse_diff::parse_diff(diff) }
    fn build_full_diff_texts(
        &mut self,
        rows: &[DiffViewLine],
        truncated: bool,
        read_new_text: &mut dyn FnMut(&mut dyn FileDiffsHost) -> Option<String>,
    ) -> Option<DiffFullTexts> {
        let value = crate::packages::app_core::src::client::diff_full_texts::build_full_diff_texts(rows, truncated, || read_new_text(self))?;
        Some(DiffFullTexts { before: value.before, after: value.after })
    }
    fn resolve_local_path(&mut self, root: &str, path: &str) -> String {
        std::path::Path::new(root).join(path).to_string_lossy().to_string()
    }
    fn log_warn(&mut self, message: &str) {
        crate::apps::desktop::src::main::diagnostics::log::warn(message);
    }
}

pub struct UseFileDiffs<'a> {
    pub store: &'a mut FileDiffState,
    pub host: &'a mut dyn FileDiffsHost,
}

impl<'a> UseFileDiffs<'a> {
    pub fn new(store: &'a mut FileDiffState, host: &'a mut dyn FileDiffsHost) -> Self {
        Self { store, host }
    }

    pub fn read_file_content(&mut self, path: &str) -> Result<Option<FileContent>, DiffError> {
        let Some(sid) = self.host.active_session_id() else {
            return Ok(None);
        };
        let request = FileDiffRead {
            path: path.to_string(),
            length: WORKSPACE_READ_MAX_BYTES,
            allow_external_symlinks: true,
        };
        match self.host.read_file(&sid, &request) {
            Ok(result) => Ok(Some(FileContent {
                path: result.path,
                content: result.content,
                encoding: result.encoding,
                mime: result.mime,
                languageId: result.languageId,
                isBinary: result.isBinary,
                size: result.size,
                lineCount: result.lineCount,
                truncated: result.truncated,
            })),
            Err(error) => {
                self.host.log_warn(&format!(
                    "[kimi-code] readFileContent failed for {path} {}",
                    error.message
                ));
                if error.code == FS_PATH_NOT_FOUND_CODE || error.code == FS_TOO_LARGE_CODE {
                    return Err(error);
                }
                Ok(None)
            }
        }
    }

    pub fn load_file_diff(&mut self, path: &str, opts: &FileDiffLoadOptions) {
        let Some(sid) = self.host.active_session_id() else {
            return;
        };
        let root = opts.root.as_deref();
        let begin = self.store.begin_load(&sid, path, root, opts.preserveCurrent);
        let read_path = match root {
            None => path.to_string(),
            Some(root) => self.host.resolve_local_path(root, path),
        };
        let current = |store: &FileDiffState, host: &dyn FileDiffsHost| -> bool {
            store.is_request_current(begin.requestSeq, path, root)
                && host.active_session_id().as_deref() == Some(sid.as_str())
        };
        match self.host.get_file_diff(&sid, path, root, &begin.signal) {
            Ok(result) => {
                if !current(self.store, self.host) {
                    self.store.finish_load(begin.requestSeq);
                    return;
                }
                let rows = self.host.parse_diff(&result.diff);
                if rows.is_empty() {
                    let file = self.read_file_content(&read_path).ok().flatten();
                    if !current(self.store, self.host) {
                        self.store.finish_load(begin.requestSeq);
                        return;
                    }
                    let empty = file.as_ref().map(|f| f.size == 0).unwrap_or(false);
                    self.store.commit_empty(begin.requestSeq, &begin.cacheKey, rows, empty);
                    self.store.finish_load(begin.requestSeq);
                    return;
                }
                if !begin.preserve {
                    self.store.set_lines(rows.clone());
                }
                let session = self.host.active_session_id();
                let request = FileDiffRead {
                    path: read_path.clone(),
                    length: WORKSPACE_READ_MAX_BYTES,
                    allow_external_symlinks: true,
                };
                let mut read_new_text = |host: &mut dyn FileDiffsHost| -> Option<String> {
                    let sid = session.clone()?;
                    let file = host.read_file(&sid, &request).ok()?;
                    if file.isBinary || file.encoding != "utf-8" {
                        return None;
                    }
                    Some(file.content)
                };
                let texts = self.host.build_full_diff_texts(&rows, result.truncated, &mut read_new_text);
                if !current(self.store, self.host) {
                    self.store.finish_load(begin.requestSeq);
                    return;
                }
                self.store.commit(begin.requestSeq, &begin.cacheKey, rows, texts);
                self.store.finish_load(begin.requestSeq);
            }
            Err(_) => {
                self.store.fail_load(begin.requestSeq, path, begin.preserve);
                self.host.log_warn(&format!("[loadFileDiff] diff unavailable for {path}"));
                self.store.finish_load(begin.requestSeq);
            }
        }
    }
}

fn read_file_content_inner(host: &mut dyn FileDiffsHost, path: &str) -> Option<FileReadResult> {
    let sid = host.active_session_id()?;
    let request = FileDiffRead {
        path: path.to_string(),
        length: WORKSPACE_READ_MAX_BYTES,
        allow_external_symlinks: true,
    };
    host.read_file(&sid, &request).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::app_client::src::stores::files::FileDiffState;

    struct Host {
        session: Option<String>,
        diff: Result<FileDiffResult, DiffError>,
        file: Option<FileReadResult>,
        warnings: Vec<String>,
        read_requests: Vec<String>,
    }

    impl Default for Host {
        fn default() -> Self {
            Self {
                session: None,
                diff: Err(DiffError { code: 0, message: String::new() }),
                file: None,
                warnings: Vec::new(),
                read_requests: Vec::new(),
            }
        }
    }

    impl FileDiffsHost for Host {
        fn active_session_id(&self) -> Option<String> { self.session.clone() }
        fn read_file(&mut self, _: &str, request: &FileDiffRead) -> Result<FileReadResult, DiffError> {
            self.read_requests.push(request.path.clone());
            self.file.clone().ok_or(DiffError { code: FS_PATH_NOT_FOUND_CODE, message: "missing".into() })
        }
        fn get_file_diff(&mut self, _: &str, _: &str, _: Option<&str>, _: &FileDiffSignal) -> Result<FileDiffResult, DiffError> {
            self.diff.clone()
        }
        fn parse_diff(&mut self, diff: &str) -> Vec<DiffViewLine> {
            diff.lines()
                .filter(|line| !line.is_empty())
                .map(|line| DiffViewLine { r#type: "context".into(), text: line.into(), ..Default::default() })
                .collect()
        }
        fn build_full_diff_texts(&mut self, rows: &[DiffViewLine], _: bool, read_new_text: &mut dyn FnMut(&mut dyn FileDiffsHost) -> Option<String>) -> Option<DiffFullTexts> {
            let after = read_new_text(self).unwrap_or_default();
            Some(DiffFullTexts { before: rows.iter().map(|r| r.text.clone()).collect::<Vec<_>>().join("\n"), after })
        }
        fn resolve_local_path(&mut self, root: &str, path: &str) -> String { format!("{root}/{path}") }
        fn log_warn(&mut self, message: &str) { self.warnings.push(message.to_string()); }
    }

    fn host_with_diff(diff: &str) -> Host {
        Host {
            session: Some("s1".into()),
            diff: Ok(FileDiffResult { diff: diff.into(), truncated: false }),
            file: Some(FileReadResult { path: "a.rs".into(), content: "new text".into(), encoding: "utf-8".into(), size: 8, ..Default::default() }),
            ..Default::default()
        }
    }

    #[core::prelude::v1::test]
    fn loads_diff_rows_and_builds_full_texts() {
        let mut store = FileDiffState::new();
        let mut host = host_with_diff("one\ntwo");
        let mut diffs = UseFileDiffs::new(&mut store, &mut host);
        diffs.load_file_diff("a.rs", &FileDiffLoadOptions { preserveCurrent: false, root: Some("/w".into()) });
        assert_eq!(store.lines().len(), 2);
        let texts = store.texts().unwrap();
        assert_eq!(texts.before, "one\ntwo");
        assert_eq!(texts.after, "new text");
        assert_eq!(host.read_requests, vec!["/w/a.rs".to_string()]);
        assert!(!store.is_loading());
    }

    #[core::prelude::v1::test]
    fn empty_diff_reads_file_for_emptiness() {
        let mut store = FileDiffState::new();
        let mut host = host_with_diff("");
        host.file = Some(FileReadResult { size: 0, ..Default::default() });
        let mut diffs = UseFileDiffs::new(&mut store, &mut host);
        diffs.load_file_diff("a.rs", &FileDiffLoadOptions::default());
        assert!(store.empty_file());
        assert_eq!(store.lines().len(), 0);

        let mut store = FileDiffState::new();
        let mut host = host_with_diff("");
        host.file = None;
        let mut diffs = UseFileDiffs::new(&mut store, &mut host);
        diffs.load_file_diff("a.rs", &FileDiffLoadOptions::default());
        assert!(!store.empty_file());
    }

    #[core::prelude::v1::test]
    fn no_session_does_nothing_and_failures_clear_lines() {
        let mut store = FileDiffState::new();
        let mut host = Host::default();
        let mut diffs = UseFileDiffs::new(&mut store, &mut host);
        diffs.load_file_diff("a.rs", &FileDiffLoadOptions::default());
        assert_eq!(store.selected_path(), None);

        let mut store = FileDiffState::new();
        let mut host = host_with_diff("x");
        host.diff = Err(DiffError { code: 500, message: "boom".into() });
        let mut diffs = UseFileDiffs::new(&mut store, &mut host);
        diffs.load_file_diff("a.rs", &FileDiffLoadOptions::default());
        assert!(store.lines().is_empty());
        assert!(host.warnings[0].starts_with("[loadFileDiff] diff unavailable for a.rs"));
        assert!(!store.is_loading());
    }

    #[core::prelude::v1::test]
    fn binary_or_non_utf8_files_do_not_supply_new_text() {
        let mut store = FileDiffState::new();
        let mut host = host_with_diff("row");
        host.file = Some(FileReadResult { content: "bin".into(), isBinary: true, encoding: "base64".into(), ..Default::default() });
        let mut diffs = UseFileDiffs::new(&mut store, &mut host);
        diffs.load_file_diff("a.rs", &FileDiffLoadOptions::default());
        assert_eq!(store.texts().unwrap().after, "");
    }
}
