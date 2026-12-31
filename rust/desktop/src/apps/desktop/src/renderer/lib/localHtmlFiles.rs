//! Port of `apps/desktop/src/renderer/lib/localHtmlFiles.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/lib/localHtmlFiles.ts";
pub const TS_LINES: usize = 154;

use crate::prelude::*;
use crate::apps::desktop::src::main::browser::native_local_pages::{prepare_local_page, PreparedLocalPage};

fn is_html_path(path: &str) -> bool {
    if path.len() < 5 { return false; }
    let lower = path.to_lowercase();
    lower.ends_with(".html") || lower.ends_with(".htm")
}

fn starts_url_scheme(path: &str) -> bool {
    let bytes = path.as_bytes();
    if bytes.is_empty() || !bytes[0].is_ascii_alphabetic() { return false; }
    let mut i = 1;
    while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || matches!(bytes[i], b'+' | b'.' | b'-')) { i += 1; }
    bytes.get(i) == Some(&b':')
}

fn absolute_path(path: &str) -> bool {
    path.starts_with('/') || path.starts_with("\\\\")
        || (path.len() >= 3 && path.as_bytes()[0].is_ascii_alphabetic() && path.as_bytes()[1] == b':' && matches!(path.as_bytes()[2], b'\\' | b'/'))
}

fn drive_from_cwd(cwd: &str) -> Option<String> {
    let b = cwd.as_bytes();
    if b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && matches!(b[2], b'\\' | b'/') { return Some(cwd[..2].to_string()); }
    if cwd.starts_with("\\\\") || cwd.starts_with("//") {
        let rest = &cwd[2..];
        let mut parts = rest.split(['\\', '/']).filter(|p| !p.is_empty());
        if let (Some(server), Some(share)) = (parts.next(), parts.next()) {
            return Some(format!("{}{}{}{}", &cwd[..2], server, if cwd.starts_with("\\\\") { "\\" } else { "/" }, share));
        }
    }
    None
}

pub fn local_html_path_target(path: &str, cwd: &str) -> Option<String> {
    if !is_html_path(path) || path.starts_with('~') { return None; }
    let bytes = path.as_bytes();
    if bytes.first().is_some_and(|b| *b == b'\\' || *b == b'/') && !path.starts_with("\\\\") && !path.starts_with("//") {
        if let Some(drive) = drive_from_cwd(cwd) { return Some(format!("{drive}{path}")); }
        if path.starts_with('/') { return Some(path.to_string()); }
    } else if absolute_path(path) {
        return Some(path.to_string());
    }
    if starts_url_scheme(path) { return None; }
    if cwd.is_empty() { return None; }
    let trimmed = cwd.trim_end_matches(['\\', '/']);
    let root = trimmed.is_empty() || (trimmed.len() == 2 && trimmed.as_bytes()[0].is_ascii_alphabetic() && trimmed.as_bytes()[1] == b':');
    let separator = if root { cwd[trimmed.len()..].chars().next().map(|c| c.to_string()).unwrap_or_default() } else { "/".to_string() };
    Some(format!("{trimmed}{separator}{path}"))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalPagesCapability { pub allowed: bool }

pub fn create_local_pages_capability(read: impl FnOnce() -> Result<bool, String>) -> LocalPagesCapability {
    LocalPagesCapability { allowed: matches!(read(), Ok(true)) }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LocalHtmlOpenResult { Opened, Failed, Stale }

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LocalHtmlContext { pub session_id: Option<String>, pub workspace_id: Option<String> }

pub trait LocalHtmlBridge {
    fn open_local_file(&mut self, browser_id: &str, target: &str, url_suffix: &str) -> Result<(), ()>;
}

pub struct DesktopLocalHtmlBridge<'a, 'cx> {
    desktop: &'a mut Desktop,
    window: &'a mut Window,
    cx: &'a mut Context<'cx, Desktop>,
    prepared: Option<PreparedLocalPage>,
    origin: String,
    activate: bool,
    pub last_error: Option<String>,
}

impl LocalHtmlBridge for DesktopLocalHtmlBridge<'_, '_> {
    fn open_local_file(&mut self, browser_id: &str, target: &str, url_suffix: &str) -> Result<(), ()> {
        let result = self.prepared.take().map(Ok).unwrap_or_else(|| prepare_local_page(target, url_suffix)).and_then(|page| {
            self.desktop.install_native_local_html(browser_id, page, &self.origin, self.activate, self.window, self.cx)
        });
        result.map_err(|error| { self.last_error = Some(error); })
    }
}

pub struct LocalHtmlOpenerHost<'a> {
    pub enabled: bool,
    pub context: LocalHtmlContext,
    pub draft_promotion: Option<LocalHtmlContext>,
    pub interaction_version: u64,
    pub session_destroyed: &'a dyn Fn(&str) -> bool,
    pub on_open_tab: &'a mut dyn FnMut(&str),
    pub on_add_to_session: &'a mut dyn FnMut(&str, &str),
    pub on_discard: &'a mut dyn FnMut(&str),
}

pub fn is_local_html_context_current(origin: &LocalHtmlContext, current: &LocalHtmlContext, promotion: Option<&LocalHtmlContext>) -> bool {
    if origin.session_id.is_none() && promotion.is_some_and(|p| p.session_id == current.session_id && p.workspace_id == origin.workspace_id) { return true; }
    current.session_id == origin.session_id && (origin.session_id.is_some() || current.workspace_id == origin.workspace_id)
}

pub fn open_local_html(bridge: Option<&mut dyn LocalHtmlBridge>, browser_id: &str, target: &str, url_suffix: &str, host: &mut LocalHtmlOpenerHost<'_>) -> LocalHtmlOpenResult {
    if bridge.is_none() || !host.enabled { return LocalHtmlOpenResult::Failed; }
    let origin = host.context.clone();
    let version_at_start = host.interaction_version;
    let destroyed = origin.session_id.as_ref().is_some_and(|sid| (host.session_destroyed)(sid));
    let result = bridge.unwrap().open_local_file(browser_id, target, url_suffix);
    if result.is_err() {
        let current = is_local_html_context_current(&origin, &host.context, host.draft_promotion.as_ref());
        return if !destroyed && host.interaction_version == version_at_start && current { LocalHtmlOpenResult::Failed } else { LocalHtmlOpenResult::Stale };
    }
    if destroyed {
        (host.on_discard)(browser_id);
    } else if is_local_html_context_current(&origin, &host.context, host.draft_promotion.as_ref()) {
        if !host.enabled {
            (host.on_discard)(browser_id);
            return LocalHtmlOpenResult::Failed;
        }
        if host.interaction_version == version_at_start {
            (host.on_open_tab)(browser_id);
        } else if let Some(sid) = &origin.session_id {
            (host.on_add_to_session)(sid, browser_id);
        } else {
            (host.on_discard)(browser_id);
        }
    } else if let Some(sid) = &origin.session_id {
        (host.on_add_to_session)(sid, browser_id);
    } else {
        (host.on_discard)(browser_id);
    }
    LocalHtmlOpenResult::Opened
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LocalFilePreviewRequest { pub path: String, pub line: Option<u64>, pub content: Option<String>, pub assumed: bool, pub url_suffix: String }

pub fn file_url_path(url: &str) -> Option<String> {
    let rest = url.strip_prefix("file://")?;
    let path_part = rest.split(['?', '#']).next().unwrap_or(rest);
    let decoded = path_part.strip_prefix("localhost").unwrap_or(path_part);
    let bytes = decoded.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(value) = u8::from_str_radix(hex, 16) { out.push(value); i += 3; continue; }
            }
        }
        out.push(bytes[i]); i += 1;
    }
    let text = String::from_utf8(out).ok()?;
    if text.is_empty() { None } else { Some(text) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn resolves_targets_and_contexts() {
        assert_eq!(local_html_path_target("a.html", "/work"), Some("/work/a.html".into()));
        assert_eq!(local_html_path_target("./a.HTM", "C:\\work"), Some("C:\\work/./a.HTM".into()));
        assert_eq!(local_html_path_target("\\a.html", "C:\\work"), Some("C:\\a.html".into()));
        assert_eq!(local_html_path_target("/a.html", "\\\\srv\\share"), Some("\\\\srv\\share/a.html".into()));
        assert_eq!(local_html_path_target("https://x.test/a.html", "/w"), None);
        assert_eq!(local_html_path_target("a.txt", "/w"), None);
        assert_eq!(local_html_path_target("~a.html", "/w"), None);
        assert_eq!(local_html_path_target("/a.html", ""), Some("/a.html".into()));
        assert_eq!(local_html_path_target("a.html", ""), None);
        let ctx = LocalHtmlContext { session_id: None, workspace_id: Some("w".into()) };
        let cur = LocalHtmlContext { session_id: Some("s".into()), workspace_id: Some("w".into()) };
        let promo = LocalHtmlContext { session_id: Some("s".into()), workspace_id: Some("w".into()) };
        assert!(is_local_html_context_current(&ctx, &cur, Some(&promo)));
        assert!(!is_local_html_context_current(&ctx, &cur, None));
        assert_eq!(file_url_path("file:///C:/a%20b.html?x=1"), Some("/C:/a b.html".into()));
    }

    #[core::prelude::v1::test]
    fn opens_local_html_handling_stale_and_destroyed() {
        struct Bridge { fail: bool, calls: Vec<String> }
        impl LocalHtmlBridge for Bridge { fn open_local_file(&mut self, id: &str, target: &str, _: &str) -> Result<(), ()> { self.calls.push(format!("{id}:{target}")); if self.fail { Err(()) } else { Ok(()) } } }
        let mut bridge = Bridge { fail: false, calls: vec![] };
        let tabs = std::rc::Rc::new(std::cell::RefCell::new(Vec::<String>::new()));
        let added = std::rc::Rc::new(std::cell::RefCell::new(Vec::<String>::new()));
        let discarded = std::rc::Rc::new(std::cell::RefCell::new(Vec::<String>::new()));
        let (tabs_c, added_c, discarded_c) = (tabs.clone(), added.clone(), discarded.clone());
        let ctx = LocalHtmlContext { session_id: Some("s1".into()), workspace_id: Some("w".into()) };
        let mut host = LocalHtmlOpenerHost { enabled: true, context: ctx, draft_promotion: None, interaction_version: 3, session_destroyed: &|_| false,
            on_open_tab: &mut |id| tabs_c.borrow_mut().push(id.to_string()), on_add_to_session: &mut |sid, id| added_c.borrow_mut().push(format!("{sid}:{id}")), on_discard: &mut |id| discarded_c.borrow_mut().push(id.to_string()) };
        let result = open_local_html(Some(&mut bridge), "b1", "/a.html", "", &mut host);
        assert_eq!(result, LocalHtmlOpenResult::Opened);
        assert_eq!(*tabs.borrow(), vec!["b1"]);
        host.interaction_version = 4;
        let result = open_local_html(Some(&mut bridge), "b2", "/b.html", "", &mut host);
        assert_eq!(result, LocalHtmlOpenResult::Opened);
        assert_eq!(*tabs.borrow(), vec!["b1", "b2"]);
        bridge.fail = true;
        assert_eq!(open_local_html(Some(&mut bridge), "b3", "/c.html", "", &mut host), LocalHtmlOpenResult::Failed);
        bridge.fail = false;
        host.context = LocalHtmlContext::default();
        let result = open_local_html(Some(&mut bridge), "b4", "/d.html", "", &mut host);
        assert_eq!(result, LocalHtmlOpenResult::Opened);
        assert_eq!(tabs.borrow().last().map(String::as_str), Some("b4"));
        host.enabled = false;
        assert_eq!(open_local_html(Some(&mut bridge), "b5", "/e.html", "", &mut host), LocalHtmlOpenResult::Failed);
        assert!(discarded.borrow().is_empty());
    }
}

pub fn available(has_bridge: bool, enabled: bool) -> bool {
    has_bridge && enabled
}

pub fn is_current(
    origin: &LocalHtmlContext,
    current: &LocalHtmlContext,
    promotion: Option<&LocalHtmlContext>,
) -> bool {
    is_local_html_context_current(origin, current, promotion)
}

pub fn destroyed(session_id: Option<&str>, session_destroyed: impl Fn(&str) -> bool) -> bool {
    session_id.is_some_and(session_destroyed)
}

pub struct LocalHtmlOpener {
    pub has_bridge: bool,
    pub enabled: bool,
}

pub fn create_local_html_opener(has_bridge: bool, enabled: bool) -> LocalHtmlOpener {
    LocalHtmlOpener { has_bridge, enabled }
}

pub fn open_file_or_local_html(
    request: &LocalFilePreviewRequest,
    opener: &LocalHtmlOpener,
    cwd: &str,
) -> Result<String, &'static str> {
    let eligible = request.line.is_none()
        && request.content.is_none()
        && !request.assumed
        && available(opener.has_bridge, opener.enabled);
    if !eligible {
        return Err("preview");
    }
    local_html_path_target(&request.path, cwd).ok_or("preview")
}

pub fn open_local_html_file_url(
    url: &str,
    result: LocalHtmlOpenResult,
) -> Option<LocalFilePreviewRequest> {
    if result != LocalHtmlOpenResult::Failed {
        return None;
    }
    let path = file_url_path(url)?;
    Some(LocalFilePreviewRequest {
        path,
        ..Default::default()
    })
}

pub fn report_local_html_open_failure(result: LocalHtmlOpenResult, notify: impl FnOnce()) {
    if result == LocalHtmlOpenResult::Failed {
        notify();
    }
}

pub fn local_html_link_handler(
    url: &str,
    result: LocalHtmlOpenResult,
    before_open: impl FnOnce(),
) -> Option<LocalFilePreviewRequest> {
    before_open();
    open_local_html_file_url(url, result)
}
impl Desktop {
    pub(crate) fn browser_navigate_native_url(&mut self, browser_id: &str, raw: &str, cx: &mut Context<Self>) -> Result<(), String> {
        use crate::apps::desktop::src::main::browser::native_local_pages;
        let index = self.browser_tabs.iter().position(|tab| tab.id == browser_id).ok_or("Browser tab was closed")?;
        let view = self.browser_tabs[index].view.clone().ok_or("Browser view is unavailable")?;
        let raw = raw.trim();
        if raw.is_empty() { return Ok(()); }
        if raw.len() > 4096 || raw.chars().any(char::is_control) { return Err(t(self.locale(), "browser.invalidAddress").into()); }
        let existing = native_local_pages::existing_local_page_url(browser_id, raw);
        let new_local = raw.get(..5).is_some_and(|prefix| prefix.eq_ignore_ascii_case("file:")) && existing.is_none();
        if new_local {
            if !native_local_pages::local_pages_allowed() { return Err(t(self.locale(), "browser.invalidAddress").into()); }
            let tab = &mut self.browser_tabs[index];
            tab.generation = tab.generation.wrapping_add(1);
            let generation = tab.generation;
            let browser_id = browser_id.to_string();
            let target = raw.to_string();
            let work = cx.background_executor().spawn(async move { prepare_local_page(&target, "") });
            cx.spawn(async move |owner, cx| {
                let result = work.await;
                let _ = owner.update(cx, |desktop, cx| {
                    let Some(index) = desktop.browser_tabs.iter().position(|tab| tab.id == browser_id && tab.generation == generation) else { return; };
                    let result = result.and_then(|page| native_local_pages::attach_local_page(&browser_id, page)).and_then(|url| {
                        view.update(cx, |view, _| view.raw().load_url(&url)).map_err(|error| error.to_string())?;
                        let tab = &mut desktop.browser_tabs[index];
                        tab.url = url;
                        tab.loading = true;
                        if let Ok(mut live) = browser_live_state().lock() { live.remove(&browser_id); }
                        Ok(())
                    });
                    if let Err(error) = result { desktop.browser_error = Some(error); }
                    if index == desktop.browser_active_tab {
                        desktop.browser_sync_active();
                        desktop.browser_input_pending_value = Some(desktop.browser_display_address());
                    }
                    cx.notify();
                });
            }).detach();
        } else {
            let url = existing.map(Ok).unwrap_or_else(|| normalize_browser_address(raw))?;
            if native_local_pages::is_native_local_url(&url) && (!native_local_pages::local_pages_allowed() || !native_local_pages::local_page_navigation(browser_id, &url)) {
                return Err(t(self.locale(), "browser.invalidAddress").into());
            }
            view.update(cx, |view, _| view.raw().load_url(&url)).map_err(|error| error.to_string())?;
            let tab = &mut self.browser_tabs[index];
            tab.generation = tab.generation.wrapping_add(1);
            tab.url = url;
            tab.loading = true;
            if let Ok(mut live) = browser_live_state().lock() { live.remove(browser_id); }
            if index == self.browser_active_tab {
                self.browser_sync_active();
                self.browser_input_pending_value = Some(self.browser_display_address());
            }
        }
        native_download_attribute_user(browser_id);
        self.browser_error = None;
        cx.notify();
        Ok(())
    }

    pub(crate) fn restore_native_browser_tabs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use crate::apps::desktop::src::main::browser::build_hidden_browser_webview;
        let missing = self.panel_tabs.iter().filter(|tab| tab.page == PanelPage::Browser && !tab.browser_id.is_empty() && !self.browser_tabs.iter().any(|browser| browser.id == tab.browser_id))
            .map(|tab| tab.browser_id.clone()).collect::<Vec<_>>();
        if !missing.is_empty() {
            let prefs = read_local_json_for_init();
            let entries = prefs.get("kimi-web.panel-tabs.v1").and_then(|sessions| sessions.get(self.panel_context_key())).and_then(|session| session.get("tabs")).and_then(Value::as_array);
            for id in missing {
                if id.len() > 128 || !id.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_')) { continue; }
                let saved = entries.and_then(|entries| entries.iter().filter_map(|entry| entry.get("payload")).find(|entry| entry["browserId"].as_str() == Some(&id)));
                let url = saved.and_then(|saved| saved["url"].as_str()).unwrap_or("").to_string();
                let view = match build_hidden_browser_webview(&id, window, cx) {
                    Ok(view) => Some(cx.new(|_| view)),
                    Err(error) => { self.browser_error = Some(error); None }
                };
                if let Some(sequence) = id.strip_prefix("tab-").and_then(|value| value.parse::<u64>().ok()) { self.browser_next_tab_seq = self.browser_next_tab_seq.max(sequence.saturating_add(1)); }
                self.browser_tabs.push(BrowserTabState {
                    id: id.clone(), view, url: String::new(), generation: 0,
                    title_cache: saved.and_then(|saved| saved["title"].as_str()).unwrap_or("").into(),
                    custom_title: saved.and_then(|saved| saved["customTitle"].as_str()).unwrap_or("").into(),
                    favicon: None, loading: false, muted: false, zoom_factor: 1.0, device: None, emulate_focus: false, controlled: None,
                });
                if !url.is_empty() {
                    if let Err(error) = self.browser_navigate_native_url(&id, &url, cx) { self.browser_error = Some(error); }
                }
            }
        }
        let selected = self.panel_active_tab.and_then(|index| self.panel_tabs.get(index)).filter(|tab| tab.page == PanelPage::Browser).map(|tab| tab.browser_id.as_str());
        if let Some(index) = selected.and_then(|id| self.browser_tabs.iter().position(|browser| browser.id == id)) {
            self.browser_active_tab = index;
            self.browser_sync_active();
        }
    }

    fn install_native_local_html(&mut self, browser_id: &str, page: PreparedLocalPage, origin: &str, activate: bool, window: &mut Window, cx: &mut Context<Self>) -> Result<(), String> {
        use crate::apps::desktop::src::main::browser::{build_hidden_browser_webview, native_local_pages};
        if browser_id.is_empty() || !browser_id.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_')) { return Err("Invalid native browser id".into()); }
        if !activate && origin != self.panel_context_key() && !self.panel_snapshots.contains_key(origin) { return Err("Local HTML opening context was closed".into()); }
        let title = page.title();
        let display = page.file_url.clone();
        let view = build_hidden_browser_webview(browser_id, window, cx)?;
        let url = native_local_pages::attach_local_page(browser_id, page)?;
        if let Err(error) = view.raw().load_url(&url) { browser_live_forget(browser_id); return Err(error.to_string()); }
        let view = cx.new(|_| view);
        let index = self.browser_tabs.len();
        self.browser_tabs.push(BrowserTabState {
            view: Some(view), url, id: browser_id.to_string(), generation: 0, title_cache: title, custom_title: String::new(),
            favicon: None, loading: true, muted: false, zoom_factor: 1.0, device: None, emulate_focus: false, controlled: None,
        });
        let tab = PanelTab { page: PanelPage::Browser, key: browser_id.to_string(), browser_id: browser_id.to_string(), seq: 0, agent_id: String::new(), parent_id: String::new() };
        if activate {
            self.open_panel_keyed(PanelPage::Browser, browser_id.to_string(), cx);
            self.browser_active_tab = index;
            self.browser_sync_active();
            self.browser_error = None;
            self.browser_input.update(cx, |input, cx| input.set_value(display, window, cx));
        } else if origin == self.panel_context_key() {
            self.panel_tabs.push(tab);
        } else if let Some(snapshot) = self.panel_snapshots.get_mut(origin) {
            snapshot.tabs.push(tab);
            self.panel_snapshot_persist_store(origin);
        }
        cx.notify();
        Ok(())
    }

    pub(crate) fn open_file_or_native_local_html(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        if !crate::apps::desktop::src::main::browser::native_local_pages::local_pages_allowed() { self.select_preview(path); return; }
        let cwd = self.session_workspace_root();
        let remote = self.selected.as_deref().is_some_and(|session| {
            crate::apps::desktop::src::renderer::lib::daemonConnection::desktop_daemon_http().map(|http| http.host_router.ownerOf(session).is_some()).unwrap_or(true)
        });
        let Some(target) = local_html_path_target(&path.to_string_lossy(), &cwd).filter(|_| !remote) else { self.select_preview(path); return; };
        let origin_session = self.selected.clone();
        let origin = self.panel_context_key();
        let version = super::sideChatFocus::native_interaction_version(cx.entity_id());
        let owner = cx.entity_id();
        let handle = window.window_handle();
        let prepared_target = target.clone();
        let work = cx.background_executor().spawn(async move { prepare_local_page(&prepared_target, "") });
        cx.spawn(async move |weak, cx| {
            let result = work.await;
            let _ = handle.update(cx, |_, window, cx| {
                let _ = weak.update(cx, |desktop, cx| {
                    let same_version = super::sideChatFocus::native_interaction_version(owner) == version;
                    let current = desktop.panel_context_key() == origin || origin_session.is_none() && same_version && desktop.session_workspace_root() == cwd;
                    let activate = current && same_version && window.is_window_active();
                    if !activate && origin_session.is_none() { return; }
                    if !current && !desktop.panel_snapshots.contains_key(&origin) { return; }
                    let page = match result {
                        Ok(page) => page,
                        Err(error) => { if current && same_version { desktop.status = error; desktop.select_preview(path); cx.notify(); } return; }
                    };
                    let browser_id = crate::apps::desktop::src::shared::browser::create_browser_id();
                    let destination = if current { desktop.panel_context_key() } else { origin };
                    let mut bridge = DesktopLocalHtmlBridge { desktop, window, cx, prepared: Some(page), origin: destination, activate, last_error: None };
                    if bridge.open_local_file(&browser_id, &target, "").is_err() && current && same_version {
                        bridge.desktop.status = bridge.last_error.take().unwrap_or_else(|| "Local HTML could not be opened".to_string());
                        bridge.desktop.select_preview(path);
                        bridge.cx.notify();
                    }
                });
            });
        }).detach();
    }
}
