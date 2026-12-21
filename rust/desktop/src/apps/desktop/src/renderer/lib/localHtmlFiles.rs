//! Port of `apps/desktop/src/renderer/lib/localHtmlFiles.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/lib/localHtmlFiles.ts";
pub const TS_LINES: usize = 154;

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