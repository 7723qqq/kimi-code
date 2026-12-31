use crate::prelude::*;
use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct NativeBrowserFindResult {
    pub query: String,
    pub index: i32,
    pub count: Option<i32>,
    pub pending: bool,
    pub error: Option<String>,
}

#[derive(Default)]
struct FindRequestState {
    query: String,
    sequence: u64,
    pending: bool,
    steps: VecDeque<bool>,
}

#[derive(Debug, PartialEq)]
enum FindRequest {
    Stop,
    Start(u64),
    Step(bool),
    Queued,
}

impl FindRequestState {
    fn request(&mut self, query: &str, forward: bool, next: bool) -> Result<FindRequest, String> {
        if query.is_empty() {
            self.sequence = self.sequence.wrapping_add(1);
            self.query.clear();
            self.pending = false;
            self.steps.clear();
            return Ok(FindRequest::Stop);
        }
        if next && query == self.query {
            if self.pending {
                if self.steps.len() >= 64 { return Err("Too many pending browser find steps".to_string()); }
                self.steps.push_back(forward);
                return Ok(FindRequest::Queued);
            }
            return Ok(FindRequest::Step(forward));
        }
        self.sequence = self.sequence.wrapping_add(1);
        self.query = query.to_string();
        self.pending = true;
        self.steps.clear();
        if !forward { self.steps.push_back(false); }
        Ok(FindRequest::Start(self.sequence))
    }

    fn complete(&mut self, sequence: u64) -> Option<Vec<bool>> {
        if sequence != self.sequence || !self.pending { return None; }
        self.pending = false;
        Some(self.steps.drain(..).collect())
    }
}

thread_local! {
    static FIND_RESULTS: RefCell<HashMap<String, NativeBrowserFindResult>> = RefCell::new(HashMap::new());
    static FIND_CHANGED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn publish(tab_id: &str, value: NativeBrowserFindResult) {
    FIND_RESULTS.with(|results| { results.borrow_mut().insert(tab_id.to_string(), value); });
    FIND_CHANGED.with(|changed| changed.set(true));
}

pub fn native_browser_find_result(tab_id: &str) -> Option<NativeBrowserFindResult> {
    FIND_RESULTS.with(|results| results.borrow().get(tab_id).cloned())
}

pub fn native_browser_find_changed() -> bool {
    FIND_CHANGED.with(|changed| changed.replace(false))
}

pub fn native_browser_find_forget(tab_id: &str) {
    #[cfg(target_os = "windows")]
    windows_find::forget(tab_id);
    FIND_RESULTS.with(|results| { results.borrow_mut().remove(tab_id); });
    FIND_CHANGED.with(|changed| changed.set(true));
}

pub fn native_browser_find_shutdown() {
    #[cfg(target_os = "windows")]
    windows_find::shutdown();
    FIND_RESULTS.with(|results| results.borrow_mut().clear());
}

pub fn native_browser_find(raw: &wry::WebView, tab_id: &str, query: &str, forward: bool, next: bool) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        let result = windows_find::find(raw, tab_id, query, forward, next).map_err(|error| error.to_string());
        if let Err(error) = &result {
            windows_find::forget(tab_id);
            publish(tab_id, NativeBrowserFindResult { query: query.to_string(), index: -1, count: None, pending: false, error: Some(error.clone()) });
        }
        return result;
    }
    #[cfg(not(target_os = "windows"))]
    {
        let script = browser_find_script(query, forward, next);
        raw.evaluate_script(&script).map_err(|error| error.to_string())
    }
}

fn browser_find_script(query: &str, forward: bool, next: bool) -> String {
    let query = serde_json::to_string(query).unwrap_or_default();
    format!(r#"(function(){{
var query={query},forward={forward},next={next},selection=window.getSelection();
if(!query){{if(selection)selection.removeAllRanges();delete window.__kimiFindQuery;return false;}}
if(!next||window.__kimiFindQuery!==query){{
 var root=document.body||document.documentElement;
 if(root&&selection){{var range=document.createRange();range.selectNodeContents(root);range.collapse(forward);selection.removeAllRanges();selection.addRange(range);}}
}}
window.__kimiFindQuery=query;
return window.find(query,false,!forward,true,false,true,false);
}})()"#)
}

#[cfg(target_os = "windows")]
mod windows_find {
    use super::*;
    use std::rc::Rc;
    use windows::core::{HSTRING, Interface};
    use webview2_com::{FindActiveMatchIndexChangedEventHandler, FindMatchCountChangedEventHandler, FindStartCompletedHandler};
    use webview2_com::Microsoft::Web::WebView2::Win32::*;
    use wry::WebViewExtWindows;

    struct NativeFind {
        core: ICoreWebView2,
        finder: Rc<ICoreWebView2Find>,
        state: Rc<RefCell<FindRequestState>>,
        index_token: i64,
        count_token: i64,
    }

    impl Drop for NativeFind {
        fn drop(&mut self) {
            {
                let mut state = self.state.borrow_mut();
                state.sequence = state.sequence.wrapping_add(1);
                state.pending = false;
                state.steps.clear();
            }
            unsafe {
                let _ = self.finder.remove_ActiveMatchIndexChanged(self.index_token);
                let _ = self.finder.remove_MatchCountChanged(self.count_token);
                let _ = self.finder.Stop();
            }
        }
    }

    thread_local! {
        static FINDERS: RefCell<HashMap<String, NativeFind>> = RefCell::new(HashMap::new());
    }

    fn update_result(tab_id: &str, finder: &ICoreWebView2Find, state: &Rc<RefCell<FindRequestState>>) -> windows::core::Result<()> {
        let state = state.borrow();
        if state.pending { return Ok(()); }
        let mut index = -1;
        let mut count = 0;
        unsafe { finder.ActiveMatchIndex(&mut index)?; finder.MatchCount(&mut count)?; }
        publish(tab_id, NativeBrowserFindResult { query: state.query.clone(), index, count: Some(count), pending: false, error: None });
        Ok(())
    }

    fn create(raw: &wry::WebView, tab_id: &str) -> windows::core::Result<NativeFind> {
        let core = raw.webview();
        let modern: ICoreWebView2_28 = core.cast()?;
        let finder = Rc::new(unsafe { modern.Find()? });
        let state = Rc::new(RefCell::new(FindRequestState::default()));
        let weak = Rc::downgrade(&state);
        let tab = tab_id.to_string();
        let mut index_token = 0;
        let mut count_token = 0;
        unsafe {
            finder.add_ActiveMatchIndexChanged(&FindActiveMatchIndexChangedEventHandler::create(Box::new(move |finder, _| {
                if let (Some(finder), Some(state)) = (finder, weak.upgrade()) { update_result(&tab, &finder, &state)?; }
                Ok(())
            })), &mut index_token)?;
        }
        let weak = Rc::downgrade(&state);
        let tab = tab_id.to_string();
        let installed = unsafe {
            finder.add_MatchCountChanged(&FindMatchCountChangedEventHandler::create(Box::new(move |finder, _| {
                if let (Some(finder), Some(state)) = (finder, weak.upgrade()) { update_result(&tab, &finder, &state)?; }
                Ok(())
            })), &mut count_token)
        };
        if let Err(error) = installed {
            unsafe { let _ = finder.remove_ActiveMatchIndexChanged(index_token); }
            return Err(error);
        }
        Ok(NativeFind { core, finder, state, index_token, count_token })
    }

    pub fn find(raw: &wry::WebView, tab_id: &str, query: &str, forward: bool, next: bool) -> windows::core::Result<()> {
        let (finder, state) = FINDERS.with(|finders| {
            let mut finders = finders.borrow_mut();
            let core = raw.webview();
            if finders.get(tab_id).is_some_and(|finder| finder.core != core) { finders.remove(tab_id); }
            if !finders.contains_key(tab_id) { finders.insert(tab_id.to_string(), create(raw, tab_id)?); }
            let finder = finders.get(tab_id).unwrap();
            Ok::<_, windows::core::Error>((finder.finder.clone(), finder.state.clone()))
        })?;
        let request = state.borrow_mut().request(query, forward, next).map_err(|_| windows::core::Error::from_hresult(windows::core::HRESULT(0x800700aau32 as i32)))?;
        match request {
            FindRequest::Stop => {
                unsafe { finder.Stop()?; }
                publish(tab_id, NativeBrowserFindResult { index: -1, count: Some(0), ..Default::default() });
            }
            FindRequest::Step(forward) => {
                unsafe { if forward { finder.FindNext()?; } else { finder.FindPrevious()?; } }
                update_result(tab_id, &finder, &state)?;
            }
            FindRequest::Queued => {}
            FindRequest::Start(sequence) => {
                let environment: ICoreWebView2Environment15 = raw.environment().cast()?;
                let options = unsafe { environment.CreateFindOptions()? };
                unsafe {
                    finder.Stop()?;
                    options.SetFindTerm(&HSTRING::from(query))?;
                    options.SetIsCaseSensitive(false)?;
                    options.SetShouldMatchWord(false)?;
                    options.SetShouldHighlightAllMatches(true)?;
                    options.SetSuppressDefaultFindDialog(true)?;
                }
                publish(tab_id, NativeBrowserFindResult { query: query.to_string(), index: -1, count: None, pending: true, error: None });
                let tab = tab_id.to_string();
                let weak = Rc::downgrade(&state);
                let weak_finder = Rc::downgrade(&finder);
                let handler = FindStartCompletedHandler::create(Box::new(move |result| {
                    let Some(state) = weak.upgrade() else { return Ok(()); };
                    let Some(completed_finder) = weak_finder.upgrade() else { return Ok(()); };
                    let Some(steps) = state.borrow_mut().complete(sequence) else { return Ok(()); };
                    if let Err(error) = result {
                        publish(&tab, NativeBrowserFindResult { query: state.borrow().query.clone(), index: -1, count: None, pending: false, error: Some(error.to_string()) });
                        return Ok(());
                    }
                    let result = (|| {
                        for forward in steps { unsafe { if forward { completed_finder.FindNext()?; } else { completed_finder.FindPrevious()?; } } }
                        update_result(&tab, &completed_finder, &state)
                    })();
                    if let Err(error) = &result {
                        publish(&tab, NativeBrowserFindResult { query: state.borrow().query.clone(), index: -1, count: None, pending: false, error: Some(error.to_string()) });
                    }
                    result
                }));
                if let Err(error) = unsafe { finder.Start(&options, &handler) } {
                    state.borrow_mut().pending = false;
                    publish(tab_id, NativeBrowserFindResult { query: query.to_string(), index: -1, count: None, pending: false, error: Some(error.to_string()) });
                    return Err(error);
                }
            }
        }
        Ok(())
    }

    pub fn forget(tab_id: &str) { FINDERS.with(|finders| { finders.borrow_mut().remove(tab_id); }); }
    pub fn shutdown() { FINDERS.with(|finders| finders.borrow_mut().clear()); }
}

#[cfg(test)]
mod native_find_tests {
    use super::*;

    #[core::prelude::v1::test]
    fn first_query_restarts_and_next_reverse_wait_for_native_start() {
        let mut state = FindRequestState::default();
        assert_eq!(state.request("needle", true, false).unwrap(), FindRequest::Start(1));
        assert_eq!(state.request("needle", true, true).unwrap(), FindRequest::Queued);
        assert_eq!(state.request("needle", false, true).unwrap(), FindRequest::Queued);
        assert_eq!(state.complete(1), Some(vec![true, false]));
        assert_eq!(state.request("needle", false, true).unwrap(), FindRequest::Step(false));
        assert_eq!(state.request("needle", true, false).unwrap(), FindRequest::Start(2));
    }

    #[core::prelude::v1::test]
    fn reverse_first_query_wraps_from_first_and_clear_invalidates_late_completions() {
        let mut state = FindRequestState::default();
        assert_eq!(state.request("needle", false, false).unwrap(), FindRequest::Start(1));
        assert_eq!(state.complete(1), Some(vec![false]));
        assert_eq!(state.request("other", true, true).unwrap(), FindRequest::Start(2));
        assert_eq!(state.request("", true, false).unwrap(), FindRequest::Stop);
        assert_eq!(state.complete(2), None);
        assert!(state.query.is_empty());
        assert!(state.steps.is_empty());
    }

    #[core::prelude::v1::test]
    fn stale_queries_cannot_drain_new_query_and_pending_steps_are_bounded() {
        let mut state = FindRequestState::default();
        state.request("old", true, false).unwrap();
        state.request("new", true, false).unwrap();
        assert_eq!(state.complete(1), None);
        for _ in 0..64 { assert_eq!(state.request("new", true, true).unwrap(), FindRequest::Queued); }
        assert!(state.request("new", true, true).is_err());
        assert_eq!(state.complete(2).unwrap().len(), 64);
    }

    #[core::prelude::v1::test]
    fn closing_and_reopening_a_retained_query_starts_at_the_first_match() {
        let mut state = FindRequestState::default();
        assert_eq!(state.request("needle", true, false).unwrap(), FindRequest::Start(1));
        state.complete(1);
        assert_eq!(state.request("", true, false).unwrap(), FindRequest::Stop);
        assert_eq!(state.request("needle", true, false).unwrap(), FindRequest::Start(3));
        let keyboard = include_str!("../../renderer/components/browser/PanelBrowserTab.rs");
        let toolbar = include_str!("../../renderer/components/browser-overlay/BrowserOverlayMenu.rs");
        assert!(keyboard.contains("this.browser_find_open = true;\n                    this.browser_run_find_query(true, false, cx);"));
        assert!(toolbar.contains("self.browser_run_find_query(true, false, cx);"));
    }

    #[core::prelude::v1::test]
    fn portable_find_escapes_query_and_distinguishes_first_next_and_clear() {
        let first = browser_find_script("a\"b\n", false, false);
        assert!(first.contains("query=\"a\\\"b\\n\",forward=false,next=false"));
        assert!(first.contains("range.collapse(forward)"));
        assert!(browser_find_script("a", true, true).contains("forward=true,next=true"));
        assert!(browser_find_script("", true, false).contains("delete window.__kimiFindQuery"));
    }
}
