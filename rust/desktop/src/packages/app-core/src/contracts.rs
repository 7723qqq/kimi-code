//! Shared TypeScript-compatible contracts for `packages/app-core/src/contracts.ts`.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use serde_json::{Map, Value};
use std::collections::HashMap;
use std::sync::Arc;

pub const TS_SOURCE: &str = "packages/app-core/src/contracts.ts";
pub const TS_LINES: usize = 155;

pub const HISTORY_STATE_KEY: &str = "history-state";
pub const TRANSCRIPT_SCROLL_KEY: &str = "transcript-scroll";
pub const RESOLVE_IMAGE_KEY: &str = "resolveImage";
pub const OPEN_SIDEBAR_BROWSER_URL_KEY: &str = "openSidebarBrowserUrl";
pub const OPEN_LOCAL_HTML_FILE_KEY: &str = "openLocalHtmlFile";
pub const OPEN_FILE_LINK_KEY: &str = "openFileLink";
pub const OPEN_SESSION_LINK_KEY: &str = "openSessionLink";
pub const OPEN_HTML_FILE_IN_PANEL_KEY: &str = "openHtmlFileInPanel";
pub const OPEN_MARKDOWN_IMAGE_KEY: &str = "openMarkdownImage";

pub type HistoryStateMap = HashMap<String, Value>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TranscriptRefreshSource {
    Scroll,
    Model,
}

impl TranscriptRefreshSource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Scroll => "scroll",
            Self::Model => "model",
        }
    }
}

pub trait TranscriptListHandle {
    fn root_id(&self) -> &str;
    fn apply_layout(&mut self);
    fn refresh(&mut self, source: TranscriptRefreshSource, defer: bool);
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AnchorPath {
    pub turn_id: String,
    pub item_id: Option<String>,
    pub block_index: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuxKind {
    Header,
    Footer,
    Banner,
    Indicator,
    Custom,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NavigateOptions {
    pub smooth: bool,
    pub align: Option<String>,
    pub offset: Option<i32>,
}

pub trait TranscriptScrollHost {
    fn touch(&mut self) -> bool;
    fn attach_list(&mut self, handle_id: String);
    fn detach_list(&mut self, handle_id: &str);
    fn observe_row(&mut self, key: &str, present: bool);
    fn observe_aux(&mut self, kind: AuxKind, present: bool, id: Option<&str>);
    fn resolve_anchor(&self, path: &AnchorPath) -> Option<String>;
    fn navigate(&mut self, path: &AnchorPath, options: Option<&NavigateOptions>) -> Result<(), String>;
    fn sync(&mut self);
}

#[derive(Clone, Debug, Default)]
pub struct DesktopTranscriptScrollHost {
    pub attached_lists: std::collections::BTreeSet<String>,
    pub observed_rows: std::collections::BTreeSet<String>,
    pub sync_count: u64,
}

impl TranscriptScrollHost for DesktopTranscriptScrollHost {
    fn touch(&mut self) -> bool { true }
    fn attach_list(&mut self, handle_id: String) {
        self.attached_lists.insert(handle_id);
    }
    fn detach_list(&mut self, handle_id: &str) {
        self.attached_lists.remove(handle_id);
    }
    fn observe_row(&mut self, key: &str, present: bool) {
        if present {
            self.observed_rows.insert(key.to_string());
        } else {
            self.observed_rows.remove(key);
        }
    }
    fn observe_aux(&mut self, _kind: AuxKind, _present: bool, _id: Option<&str>) {}
    fn resolve_anchor(&self, path: &AnchorPath) -> Option<String> {
        Some(path.turn_id.clone())
    }
    fn navigate(&mut self, _path: &AnchorPath, _options: Option<&NavigateOptions>) -> Result<(), String> {
        Ok(())
    }
    fn sync(&mut self) {
        self.sync_count += 1;
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClientIdentity {
    pub clientId: String,
    pub clientName: String,
    pub clientVersion: String,
    pub clientUiMode: String,
}

impl ClientIdentity {
    pub fn to_headers(&self) -> Map<String, Value> {
        let mut map = Map::new();
        map.insert("x-kimi-client-id".into(), Value::String(self.clientId.clone()));
        map.insert("x-kimi-client-name".into(), Value::String(self.clientName.clone()));
        map.insert("x-kimi-client-version".into(), Value::String(self.clientVersion.clone()));
        map.insert("x-kimi-client-ui-mode".into(), Value::String(self.clientUiMode.clone()));
        map
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct RestRequestInfo {
    pub method: String,
    pub path: String,
    pub url: String,
    pub requestId: String,
    pub headers: Option<HashMap<String, String>>,
    pub body: Option<Value>,
    pub queueMs: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RestResponseInfo {
    pub method: String,
    pub path: String,
    pub requestId: String,
    pub status: u16,
    pub statusText: Option<String>,
    pub headers: Option<HashMap<String, String>>,
    pub durationMs: f64,
    pub queueMs: Option<f64>,
    pub code: i64,
    pub msg: String,
    pub envelopeRequestId: Option<String>,
    pub details: Option<Value>,
    pub data: Option<Value>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RestAbortInfo {
    pub method: String,
    pub path: String,
    pub requestId: String,
    pub durationMs: f64,
    pub queueMs: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RestFailurePhase {
    Fetch,
    Parse,
}

impl RestFailurePhase {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Fetch => "fetch",
            Self::Parse => "parse",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct RestFailureInfo {
    pub method: String,
    pub path: String,
    pub requestId: String,
    pub phase: RestFailurePhase,
    pub durationMs: f64,
    pub queueMs: Option<f64>,
    pub status: Option<u16>,
    pub statusText: Option<String>,
    pub headers: Option<HashMap<String, String>>,
    pub bodyPreview: Option<String>,
    pub error: Value,
}

#[derive(Clone, Debug, PartialEq)]
pub enum WsTraceEvent {
    Lifecycle { event: String, detail: Option<Value> },
    In { frame: Value },
    Out { frame: Value },
}

pub trait Tracer {
    fn rest_request(&self, _info: &RestRequestInfo) {}
    fn rest_response(&self, _info: &RestResponseInfo) {}
    fn rest_failure(&self, _info: &RestFailureInfo) {}
    fn rest_abort(&self, _info: &RestAbortInfo) {}
    fn ws_event(&self, _info: &WsTraceEvent) {}
    fn trace_key_event(&self, _event: &str, _info: Option<&Map<String, Value>>) {}
}

#[derive(Clone, Copy, Debug, Default)]
pub struct NoopTracer;

impl Tracer for NoopTracer {}

pub static noopTracer: NoopTracer = NoopTracer;

pub type Translator<'a> = dyn Fn(&str, Option<&Map<String, Value>>) -> String + 'a;

pub fn translate<'a>(t: &Translator<'a>, key: &str, params: &[(&str, Value)]) -> String {
    if params.is_empty() {
        return t(key, None);
    }
    let mut map = Map::new();
    for (k, v) in params {
        map.insert((*k).to_string(), v.clone());
    }
    t(key, Some(&map))
}

pub fn noop_translator(key: &str, _params: Option<&Map<String, Value>>) -> String {
    key.to_string()
}

pub trait CredentialStore {
    fn get_token(&self) -> Option<String>;
    fn mark_auth_required(&self) {}
}

#[derive(Clone, Debug, Default)]
pub struct MemoryCredentialStore {
    pub token: std::sync::Arc<std::sync::Mutex<Option<String>>>,
    pub auth_required: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl CredentialStore for MemoryCredentialStore {
    fn get_token(&self) -> Option<String> {
        self.token.lock().ok().and_then(|g| g.clone())
    }
    fn mark_auth_required(&self) {
        self.auth_required.store(true, std::sync::atomic::Ordering::SeqCst);
    }
}

pub type ResolveImage = Arc<dyn Fn(&str) -> Result<String, String> + Send + Sync>;
pub type OpenSidebarBrowserUrl = Arc<dyn Fn(&str) + Send + Sync>;
pub type ResolveOpenSidebarBrowserUrl = Arc<dyn Fn() -> Option<OpenSidebarBrowserUrl> + Send + Sync>;
pub type OpenLocalHtmlFile = Arc<dyn Fn(&str) + Send + Sync>;
pub type ResolveOpenLocalHtmlFile = Arc<dyn Fn() -> Option<OpenLocalHtmlFile> + Send + Sync>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileLinkTarget {
    pub path: String,
    pub line: Option<u32>,
    pub urlSuffix: Option<String>,
}

pub type OpenFileLink = Arc<dyn Fn(&FileLinkTarget, &dyn Fn(&FileLinkTarget)) + Send + Sync>;
pub type OpenSessionLink = Arc<dyn Fn(&str) + Send + Sync>;
pub type ResolveOpenSessionLink = Arc<dyn Fn() -> Option<OpenSessionLink> + Send + Sync>;
pub type OpenHtmlFileInPanel = Arc<dyn Fn(&FileLinkTarget) + Send + Sync>;
pub type ResolveOpenHtmlFileInPanel = Arc<dyn Fn() -> Option<OpenHtmlFileInPanel> + Send + Sync>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenMarkdownImagePayload {
    pub src: String,
    pub alt: Option<String>,
    pub path: Option<String>,
}

pub type OpenMarkdownImage = Arc<dyn Fn(&OpenMarkdownImagePayload) + Send + Sync>;

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[core::prelude::v1::test]
    fn translate_and_noop_translator_work() {
        assert_eq!(noop_translator("hello", None), "hello");
        assert_eq!(translate(&noop_translator, "k", &[]), "k");
        let formatter = |key: &str, params: Option<&Map<String, Value>>| match params {
            Some(p) => format!("{}:{}", key, p.get("n").and_then(Value::as_i64).unwrap_or(0)),
            None => key.to_string(),
        };
        assert_eq!(translate(&formatter, "count", &[("n", json!(3))]), "count:3");
    }

    #[core::prelude::v1::test]
    fn client_identity_builds_headers_and_noop_tracer_accepts_events() {
        let id = ClientIdentity {
            clientId: "cid".into(),
            clientName: "kimi-desktop".into(),
            clientVersion: "1.0.0".into(),
            clientUiMode: "desktop".into(),
        };
        let headers = id.to_headers();
        assert_eq!(headers.get("x-kimi-client-id"), Some(&json!("cid")));
        assert_eq!(headers.get("x-kimi-client-ui-mode"), Some(&json!("desktop")));

        let req = RestRequestInfo {
            method: "GET".into(),
            path: "/api/v1/sessions".into(),
            url: "/api/v1/sessions".into(),
            requestId: "r1".into(),
            headers: None,
            body: None,
            queueMs: Some(1.5),
        };
        noopTracer.rest_request(&req);
        noopTracer.ws_event(&WsTraceEvent::Lifecycle {
            event: "open".into(),
            detail: None,
        });
        assert_eq!(RestFailurePhase::Parse.as_str(), "parse");
        assert_eq!(TranscriptRefreshSource::Model.as_str(), "model");
    }
}
