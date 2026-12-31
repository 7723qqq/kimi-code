//! Port of `packages/app-composer/src/runtime/editorRegistry.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

pub const TS_SOURCE: &str = "packages/app-composer/src/runtime/editorRegistry.ts";
pub const TS_LINES: usize = 88;

pub type LinkTitleResolver = Arc<dyn Fn(&str) -> Option<String> + Send + Sync>;

pub trait ComposerEditorViewOps: Send {
    fn run_history(&mut self, command: &str) -> bool;
    fn dismiss_node_selection(&mut self) -> bool;
    fn update_pasted_text_pill(&mut self, pill: u64, text: &str) -> bool { let _ = (pill, text); false }
    fn update_link_pill(&mut self, pill: u64, next: Option<serde_json::Value>, resolve_title: Option<&LinkTitleResolver>) -> bool { let _ = (pill, next, resolve_title); false }
}

struct EditorEntry {
    view: Box<dyn ComposerEditorViewOps>,
    resolve_link_title: Option<LinkTitleResolver>,
}

fn editor_by_dom() -> &'static Mutex<HashMap<u64, EditorEntry>> {
    static EDITORS: OnceLock<Mutex<HashMap<u64, EditorEntry>>> = OnceLock::new();
    EDITORS.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn register_composer_editor_view(dom: u64, view: Box<dyn ComposerEditorViewOps>, resolve_link_title: Option<LinkTitleResolver>) {
    editor_by_dom().lock().unwrap().insert(dom, EditorEntry { view, resolve_link_title });
}

pub fn unregister_composer_editor_view(dom: u64) {
    editor_by_dom().lock().unwrap().remove(&dom);
}

fn next_token() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::SeqCst)
}

struct LiveEditorEntry {
    api: Box<dyn std::any::Any + Send>,
    token: u64,
}

fn live_editors() -> &'static Mutex<HashMap<String, LiveEditorEntry>> {
    static LIVE: OnceLock<Mutex<HashMap<String, LiveEditorEntry>>> = OnceLock::new();
    LIVE.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn register_live_composer_editor<A: std::any::Any + Send + 'static>(session_id: &str, api: A) -> Box<dyn Fn()> {
    let token = next_token();
    live_editors().lock().unwrap().insert(session_id.to_string(), LiveEditorEntry { api: Box::new(api), token });
    let session = session_id.to_string();
    Box::new(move || {
        let mut guard = live_editors().lock().unwrap();
        if guard.get(&session).is_some_and(|entry| entry.token == token) {
            guard.remove(&session);
        }
    })
}

pub fn live_composer_editor_for<A: std::any::Any + Clone>(session_id: &str) -> Option<A> {
    let guard = live_editors().lock().unwrap();
    guard.get(session_id).and_then(|entry| entry.api.downcast_ref::<A>()).cloned()
}

type Watcher = Arc<dyn Fn() + Send + Sync>;
type WatcherList = Mutex<Vec<(u64, Watcher)>>;

fn attachment_entry_watchers() -> &'static WatcherList {
    static WATCHERS: OnceLock<WatcherList> = OnceLock::new();
    WATCHERS.get_or_init(|| Mutex::new(Vec::new()))
}

fn composer_selection_watchers() -> &'static WatcherList {
    static WATCHERS: OnceLock<WatcherList> = OnceLock::new();
    WATCHERS.get_or_init(|| Mutex::new(Vec::new()))
}

fn add_watcher(list: &'static WatcherList, watcher: Arc<dyn Fn() + Send + Sync>) -> Box<dyn Fn()> {
    let id = next_token();
    list.lock().unwrap().push((id, watcher));
    Box::new(move || { list.lock().unwrap().retain(|(watcher_id, _)| *watcher_id != id); })
}

fn notify_watchers(list: &WatcherList) {
    let callbacks: Vec<Watcher> = list.lock().unwrap().iter().map(|(_, callback)| callback.clone()).collect();
    for callback in callbacks { callback(); }
}

pub fn notify_attachment_entry_watchers() { notify_watchers(attachment_entry_watchers()); }
pub fn watch_attachment_entries(watcher: Arc<dyn Fn() + Send + Sync>) -> Box<dyn Fn()> { add_watcher(attachment_entry_watchers(), watcher) }
pub fn watch_composer_selections(watcher: Arc<dyn Fn() + Send + Sync>) -> Box<dyn Fn()> { add_watcher(composer_selection_watchers(), watcher) }
pub fn notify_composer_selection_watchers() { notify_watchers(composer_selection_watchers()); }

pub fn run_composer_menu_edit(dom: u64, command: &str) -> bool {
    let mut guard = editor_by_dom().lock().unwrap();
    match guard.get_mut(&dom) {
        Some(entry) => entry.view.run_history(command),
        None => false,
    }
}

pub fn with_composer_editor_view<R>(dom: u64, visit: impl FnOnce(&dyn ComposerEditorViewOps) -> R) -> Option<R> {
    let guard = editor_by_dom().lock().unwrap();
    guard.get(&dom).map(|entry| visit(entry.view.as_ref()))
}

pub fn get_composer_editor_view_exists(dom: u64) -> bool {
    editor_by_dom().lock().unwrap().contains_key(&dom)
}

pub fn dismiss_composer_node_selection(dom: u64) -> bool {
    let mut guard = editor_by_dom().lock().unwrap();
    match guard.get_mut(&dom) {
        Some(entry) => entry.view.dismiss_node_selection(),
        None => false,
    }
}

pub trait ProseMirrorDomHost {
    fn closest_prosemirror(&self, pill: u64) -> Option<u64>;
}

#[derive(Default)]
pub struct DesktopProseMirrorDomHost;

impl ProseMirrorDomHost for DesktopProseMirrorDomHost {
    fn closest_prosemirror(&self, _pill: u64) -> Option<u64> { None }
}

pub fn update_composer_pasted_text(host: &dyn ProseMirrorDomHost, pill: u64, text: &str) -> bool {
    let Some(dom) = host.closest_prosemirror(pill) else { return false; };
    let mut guard = editor_by_dom().lock().unwrap();
    match guard.get_mut(&dom) {
        Some(entry) => entry.view.update_pasted_text_pill(pill, text),
        None => false,
    }
}

pub fn update_composer_link(host: &dyn ProseMirrorDomHost, pill: u64, next: Option<serde_json::Value>) -> bool {
    let Some(dom) = host.closest_prosemirror(pill) else { return false; };
    let mut guard = editor_by_dom().lock().unwrap();
    match guard.get_mut(&dom) {
        Some(entry) => {
            let resolver = entry.resolve_link_title.clone();
            entry.view.update_link_pill(pill, next, resolver.as_ref())
        }
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    struct View { log: Arc<Mutex<Vec<String>>>, node_selected: bool }
    impl ComposerEditorViewOps for View {
        fn run_history(&mut self, command: &str) -> bool { self.log.lock().unwrap().push(format!("history:{command}")); true }
        fn dismiss_node_selection(&mut self) -> bool {
            if !self.node_selected { return false; }
            self.node_selected = false;
            self.log.lock().unwrap().push("dismiss".into());
            true
        }
        fn update_pasted_text_pill(&mut self, pill: u64, text: &str) -> bool { self.log.lock().unwrap().push(format!("pasted:{pill}:{text}")); true }
        fn update_link_pill(&mut self, pill: u64, next: Option<serde_json::Value>, resolve_title: Option<&LinkTitleResolver>) -> bool {
            let title = resolve_title.and_then(|r| r("https://a.test")).unwrap_or_default();
            self.log.lock().unwrap().push(format!("link:{pill}:{next:?}:{title}"));
            true
        }
    }
    struct Host;
    impl ProseMirrorDomHost for Host {
        fn closest_prosemirror(&self, pill: u64) -> Option<u64> { if pill == 7 { Some(100) } else { None } }
    }

    #[core::prelude::v1::test]
    fn registers_views_live_editors_and_notifies_watchers() {
        let log = Arc::new(Mutex::new(Vec::new()));
        register_composer_editor_view(100, Box::new(View { log: log.clone(), node_selected: true }), Some(Arc::new(|url| Some(format!("T:{url}")))));
        assert!(get_composer_editor_view_exists(100));
        assert!(run_composer_menu_edit(100, "undo"));
        assert!(!run_composer_menu_edit(999, "redo"));
        assert!(dismiss_composer_node_selection(100));
        assert!(!dismiss_composer_node_selection(100));
        let host = Host;
        assert!(update_composer_pasted_text(&host, 7, "new"));
        assert!(!update_composer_pasted_text(&host, 8, "x"));
        assert!(update_composer_link(&host, 7, Some(serde_json::json!({ "href": "https://a.test" }))));
        assert!(log.lock().unwrap().contains(&"pasted:7:new".to_string()));
        assert!(log.lock().unwrap().iter().any(|line| line.starts_with("link:7:") && line.ends_with(":T:https://a.test")));
        #[derive(Clone)]
        struct Api(u32);
        let dispose = register_live_composer_editor("s1", Api(4));
        assert_eq!(live_composer_editor_for::<Api>("s1").map(|a| a.0), Some(4));
        dispose();
        assert!(live_composer_editor_for::<Api>("s1").is_none());
        let count = Arc::new(AtomicUsize::new(0));
        let c2 = count.clone();
        let unwatch = watch_attachment_entries(Arc::new(move || { c2.fetch_add(1, Ordering::SeqCst); }));
        notify_attachment_entry_watchers();
        unwatch();
        notify_attachment_entry_watchers();
        assert_eq!(count.load(Ordering::SeqCst), 1);
        let count2 = Arc::new(AtomicUsize::new(0));
        let c3 = count2.clone();
        let unwatch2 = watch_composer_selections(Arc::new(move || { c3.fetch_add(1, Ordering::SeqCst); }));
        notify_composer_selection_watchers();
        unwatch2();
        assert_eq!(count2.load(Ordering::SeqCst), 1);
        unregister_composer_editor_view(100);
        assert!(!get_composer_editor_view_exists(100));
        drop(log);
    }
}