//! Port of packages/app-client/src/lib/oauthAutoOpen.ts.

use reqwest::Url;

pub trait AutoOpenTab {
    fn is_closed(&self) -> bool;
    fn navigate(&mut self, url: &str) -> Result<(), ()>;
    fn focus(&mut self);
    fn close(&mut self);
}

pub fn default_open_tab() -> Option<Box<dyn AutoOpenTab>> {
    None
}

pub fn create_web_oauth_auto_open(
    open_tab: Box<dyn FnMut() -> Option<Box<dyn AutoOpenTab>>>,
) -> WebOAuthAutoOpen {
    WebOAuthAutoOpen::new(open_tab)
}

pub fn create_desktop_oauth_auto_open<W, O>(
    wrap_url: W,
    open_external: O,
) -> DesktopOAuthAutoOpen<W, O>
where
    W: FnMut(&str) -> String,
    O: FnMut(&str) -> bool,
{
    DesktopOAuthAutoOpen::new(wrap_url, open_external)
}

pub fn is_http_url(url: &str) -> bool {
    match Url::parse(url) {
        Ok(parsed) => matches!(parsed.scheme(), "http" | "https"),
        Err(_) => false,
    }
}

pub struct WebOAuthAutoOpen {
    open_tab: Box<dyn FnMut() -> Option<Box<dyn AutoOpenTab>>>,
    tab: Option<Box<dyn AutoOpenTab>>,
    navigated_url: Option<String>,
}

impl WebOAuthAutoOpen {
    pub fn new(open_tab: Box<dyn FnMut() -> Option<Box<dyn AutoOpenTab>>>) -> Self {
        Self { open_tab, tab: None, navigated_url: None }
    }

    fn close_tab(&mut self) {
        if let Some(mut tab) = self.tab.take() {
            tab.close();
        }
        self.navigated_url = None;
    }

    pub fn on_gesture(&mut self) {
        self.close_tab();
        self.tab = (self.open_tab)();
    }

    pub fn open_url(&mut self, url: &str, _flow_id: &str) -> bool {
        if !is_http_url(url) {
            self.close_tab();
            return false;
        }
        let usable = self
            .tab
            .as_ref()
            .map(|tab| !tab.is_closed())
            .unwrap_or(false);
        if !usable {
            self.tab = None;
            self.navigated_url = None;
            return false;
        }
        if self.navigated_url.as_deref() == Some(url) {
            if let Some(tab) = self.tab.as_mut() {
                tab.focus();
            }
            return true;
        }
        let navigated = self
            .tab
            .as_mut()
            .map(|tab| tab.navigate(url).is_ok())
            .unwrap_or(false);
        if !navigated {
            self.close_tab();
            return false;
        }
        self.navigated_url = Some(url.to_string());
        true
    }

    pub fn settle(&mut self, ok: bool, keep_navigated: bool) {
        if self.navigated_url.is_some() && (ok || keep_navigated) {
            self.tab = None;
            self.navigated_url = None;
            return;
        }
        self.close_tab();
    }
}

pub struct DesktopOAuthAutoOpen<W, O>
where
    W: FnMut(&str) -> String,
    O: FnMut(&str) -> bool,
{
    wrap_url: W,
    open_external: O,
    last_opened: Option<(String, bool)>,
}

impl<W, O> DesktopOAuthAutoOpen<W, O>
where
    W: FnMut(&str) -> String,
    O: FnMut(&str) -> bool,
{
    pub fn new(wrap_url: W, open_external: O) -> Self {
        Self { wrap_url, open_external, last_opened: None }
    }

    pub fn open_url(&mut self, url: &str, flow_id: &str) -> bool {
        if let Some((last_flow, result)) = self.last_opened.as_ref() {
            if last_flow == flow_id {
                return *result;
            }
        }
        let wrapped = (self.wrap_url)(url);
        if !is_http_url(&wrapped) {
            return false;
        }
        let ok = (self.open_external)(&wrapped);
        self.last_opened = Some((flow_id.to_string(), ok));
        if !ok {
            if self.last_opened.as_ref().map(|(flow, _)| flow.as_str()) == Some(flow_id) {
                self.last_opened = None;
            }
        }
        ok
    }

    pub fn settle(&mut self, _ok: bool, _keep_navigated: bool) {}
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    struct FakeTab {
        closed: bool,
        navigated: Vec<String>,
        focused: usize,
        closed_calls: usize,
        fail_navigate: bool,
    }

    impl AutoOpenTab for FakeTab {
        fn is_closed(&self) -> bool {
            self.closed
        }
        fn navigate(&mut self, url: &str) -> Result<(), ()> {
            if self.fail_navigate {
                Err(())
            } else {
                self.navigated.push(url.to_string());
                Ok(())
            }
        }
        fn focus(&mut self) {
            self.focused += 1;
        }
        fn close(&mut self) {
            self.closed = true;
            self.closed_calls += 1;
        }
    }

    #[core::prelude::v1::test]
    fn validates_http_urls() {
        assert!(is_http_url("https://example.com/a"));
        assert!(is_http_url("http://localhost:3000"));
        assert!(!is_http_url("javascript:alert(1)"));
        assert!(!is_http_url("not a url"));
    }

    #[core::prelude::v1::test]
    fn navigates_once_focuses_and_settles_web_tab() {
        let log: Rc<RefCell<Vec<&'static str>>> = Rc::new(RefCell::new(Vec::new()));
        let created: Rc<RefCell<Option<Rc<RefCell<FakeTab>>>>> = Rc::new(RefCell::new(None));
        let created_clone = created.clone();
        let log_clone = log.clone();
        let mut driver = WebOAuthAutoOpen::new(Box::new(move || {
            log_clone.borrow_mut().push("open");
            let tab = Rc::new(RefCell::new(FakeTab {
                closed: false,
                navigated: Vec::new(),
                focused: 0,
                closed_calls: 0,
                fail_navigate: false,
            }));
            *created_clone.borrow_mut() = Some(tab.clone());
            Some(Box::new(SharedTab(tab)))
        }));
        assert!(!driver.open_url("https://a.com", "f1"));
        driver.on_gesture();
        assert!(driver.open_url("https://a.com/cb", "f1"));
        assert!(driver.open_url("https://a.com/cb", "f1"));
        {
            let tab = created.borrow();
            let tab = tab.as_ref().unwrap().borrow();
            assert_eq!(tab.navigated, vec!["https://a.com/cb".to_string()]);
            assert_eq!(tab.focused, 1);
        }
        assert!(!driver.open_url("javascript:alert(1)", "f1"));
        assert!(created.borrow().as_ref().unwrap().borrow().closed);
        driver.on_gesture();
        assert!(driver.open_url("https://a.com/cb", "f1"));
        driver.settle(true, false);
        assert!(!driver.open_url("https://a.com/cb", "f1"));
        assert_eq!(log.borrow().len(), 2);
    }

    struct SharedTab(Rc<RefCell<FakeTab>>);

    impl AutoOpenTab for SharedTab {
        fn is_closed(&self) -> bool {
            self.0.borrow().closed
        }
        fn navigate(&mut self, url: &str) -> Result<(), ()> {
            self.0.borrow_mut().navigate(url)
        }
        fn focus(&mut self) {
            self.0.borrow_mut().focus()
        }
        fn close(&mut self) {
            self.0.borrow_mut().close()
        }
    }

    #[core::prelude::v1::test]
    fn dedupes_desktop_flow_and_clears_failed_attempts() {
        let opened = Rc::new(RefCell::new(Vec::new()));
        let outcomes = Rc::new(RefCell::new(vec![true, false, false]));
        let opened_clone = opened.clone();
        let mut driver = DesktopOAuthAutoOpen::new(
            |url: &str| format!("{url}?wrapped=1"),
            move |url: &str| {
                opened_clone.borrow_mut().push(url.to_string());
                outcomes.borrow_mut().remove(0)
            },
        );
        assert!(driver.open_url("https://a.com", "f1"));
        assert!(driver.open_url("https://a.com", "f1"));
        assert_eq!(opened.borrow().len(), 1);
        assert_eq!(opened.borrow()[0], "https://a.com?wrapped=1");
        assert!(!driver.open_url("https://b.com", "f2"));
        assert!(!driver.open_url("https://b.com", "f2"));
        assert_eq!(opened.borrow().len(), 3);
        let mut blocked = DesktopOAuthAutoOpen::new(
            |url: &str| url.to_string(),
            |_| true,
        );
        assert!(!blocked.open_url("ftp://a.com", "f1"));
        assert!(blocked.open_url("http://a.com", "f1"));
    }
}