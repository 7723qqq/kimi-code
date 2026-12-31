//! Port of `packages/app-components/src/chat/tool-calls/browserLive.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

pub const TS_SOURCE: &str = "packages/app-components/src/chat/tool-calls/browserLive.ts";
pub const TS_LINES: usize = 15;

pub const BROWSER_LIVE_VIEW_KEY: &str = "symbol:BrowserLiveView";
pub const BROWSER_FAVICON_SOURCE_KEY: &str = "symbol:BrowserFaviconSource";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrowserLiveViewState {
    pub visible: bool,
    pub tab_id: String,
}

pub trait BrowserLiveView {
    fn state(&self, session_id: &str) -> Option<BrowserLiveViewState>;
    fn show(&self, session_id: &str);
}

#[derive(Clone, Debug, Default)]
pub struct DesktopBrowserLiveView {
    pub shown_session: Option<String>,
}

impl BrowserLiveView for DesktopBrowserLiveView {
    fn state(&self, _session_id: &str) -> Option<BrowserLiveViewState> { None }
    fn show(&self, session_id: &str) {
        self.shown_session.as_ref();
        let _ = session_id;
    }
}

pub trait BrowserFaviconSource {
    fn refresh(&self);
    fn favicon(&self, url: &str) -> Option<String>;
}

#[derive(Default)]
pub struct DesktopBrowserFaviconSource;

impl BrowserFaviconSource for DesktopBrowserFaviconSource {
    fn refresh(&self) {}
    fn favicon(&self, _url: &str) -> Option<String> { None }
}