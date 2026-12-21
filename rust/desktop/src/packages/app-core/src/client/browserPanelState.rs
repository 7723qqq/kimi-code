//! Port of packages/app-core/src/client/browserPanelState.ts.

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrowserPanelTab {
    pub browser_id: String,
    pub title: Option<String>,
    pub custom_title: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrowserPanelSession {
    pub session_id: String,
    pub tabs: Vec<BrowserPanelTab>,
    pub active_browser_id: Option<String>,
    pub visible: bool,
}