//! Port of `packages/product/src/session-rating/node/survey-popup-config-feed.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use serde_json::{Map, Value};

use crate::packages::product::src::session_rating::common::survey_popup_config::{with_defaults, SurveyPopupPayload};

pub const TS_SOURCE: &str = "packages/product/src/session-rating/node/survey-popup-config-feed.ts";
pub const TS_LINES: usize = 124;
pub const CONFIG_NAME: &str = "survey_popup";
pub const SURVEY_POPUP_CONFIG_REFRESH_INTERVAL_MS: f64 = 3_600_000.0;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ClientConfigFetchOptions {
    pub access_token: Option<String>,
}

pub trait SurveyPopupConfigClient {
    fn get(&mut self, name: &str, options: &ClientConfigFetchOptions) -> Result<Option<Map<String, Value>>, String>;
    fn peek(&self, name: &str, now: Option<f64>) -> Option<Map<String, Value>>;
    fn region(&self) -> String;
    fn reset(&mut self, name: &str);
}

pub fn get_survey_popup_config(
    client: &mut dyn SurveyPopupConfigClient,
    options: Option<&ClientConfigFetchOptions>,
) -> Result<SurveyPopupPayload, String> {
    let default_options = ClientConfigFetchOptions::default();
    let raw = client.get(CONFIG_NAME, options.unwrap_or(&default_options))?;
    Ok(with_defaults(raw.as_ref()))
}

pub fn peek_survey_popup_config(client: &dyn SurveyPopupConfigClient, now: Option<f64>) -> SurveyPopupPayload {
    with_defaults(client.peek(CONFIG_NAME, now).as_ref())
}

pub fn is_survey_popup_config_fresh(client: &dyn SurveyPopupConfigClient, now: Option<f64>) -> bool {
    client.peek(CONFIG_NAME, now).is_some()
}

pub fn reset_survey_popup_config_cache(client: &mut dyn SurveyPopupConfigClient) {
    client.reset(CONFIG_NAME);
}

pub struct SurveyPopupConfigFeedDeps {
    pub peek: Box<dyn FnMut() -> SurveyPopupPayload>,
    pub is_fresh: Box<dyn FnMut() -> bool>,
    pub region: Box<dyn FnMut() -> String>,
    pub refresh: Option<Box<dyn FnMut() -> Result<(), String>>>,
    pub now: Option<Box<dyn FnMut() -> f64>>,
}

impl std::fmt::Debug for SurveyPopupConfigFeedDeps {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.write_str("SurveyPopupConfigFeedDeps") }
}

pub struct SurveyPopupConfigFeed {
    deps: SurveyPopupConfigFeedDeps,
    ready: bool,
    refreshed_at: f64,
    cold_refresh_attempted_at: f64,
    refreshed_region: Option<String>,
}

impl std::fmt::Debug for SurveyPopupConfigFeed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SurveyPopupConfigFeed")
            .field("ready", &self.ready)
            .field("refreshed_at", &self.refreshed_at)
            .field("cold_refresh_attempted_at", &self.cold_refresh_attempted_at)
            .field("refreshed_region", &self.refreshed_region)
            .finish()
    }
}

impl SurveyPopupConfigFeed {
    pub fn new(mut deps: SurveyPopupConfigFeedDeps) -> Self {
        let mut feed = Self { deps: SurveyPopupConfigFeedDeps { peek: Box::new(|| crate::packages::product::src::session_rating::common::survey_popup_config::default_survey_popup_payload()), is_fresh: Box::new(|| false), region: Box::new(String::new), refresh: None, now: None }, ready: false, refreshed_at: 0.0, cold_refresh_attempted_at: 0.0, refreshed_region: None };
        feed.refresh(&mut deps);
        feed.deps = deps;
        feed.cold_refresh_attempted_at = feed.now();
        feed
    }

    pub fn payload(&mut self) -> SurveyPopupPayload {
        (self.deps.peek)()
    }

    pub fn ready_for_evaluation(&mut self) -> bool {
        if !self.ready { return false; }
        let now = self.now();
        if !(self.deps.is_fresh)() && now - self.cold_refresh_attempted_at >= SURVEY_POPUP_CONFIG_REFRESH_INTERVAL_MS {
            self.cold_refresh_attempted_at = now;
            let started = self.refresh_current();
            return !started;
        }
        let region = (self.deps.region)();
        if self.refreshed_region.as_deref() != Some(region.as_str())
            || now - self.refreshed_at >= SURVEY_POPUP_CONFIG_REFRESH_INTERVAL_MS
        {
            let started = self.refresh_current();
            return !started;
        }
        true
    }

    fn refresh(&mut self, deps: &mut SurveyPopupConfigFeedDeps) -> bool {
        self.refreshed_at = now_of(deps);
        if deps.refresh.is_none() {
            self.refreshed_region = Some((deps.region)());
            self.ready = true;
            return false;
        }
        self.refreshed_region = Some((deps.region)());
        self.ready = false;
        if let Some(refresh) = deps.refresh.as_mut() {
            let _ = refresh();
        }
        self.refreshed_region = Some((deps.region)());
        self.ready = true;
        true
    }

    fn refresh_current(&mut self) -> bool {
        let mut deps = std::mem::replace(&mut self.deps, empty_deps());
        let started = self.refresh(&mut deps);
        self.deps = deps;
        started
    }

    fn now(&mut self) -> f64 {
        now_of(&mut self.deps)
    }

    pub fn is_ready(&self) -> bool { self.ready }
    pub fn refreshed_at(&self) -> f64 { self.refreshed_at }
    pub fn cold_refresh_attempted_at(&self) -> f64 { self.cold_refresh_attempted_at }
    pub fn refreshed_region(&self) -> Option<&str> { self.refreshed_region.as_deref() }
}

fn now_of(deps: &mut SurveyPopupConfigFeedDeps) -> f64 {
    match deps.now.as_mut() {
        Some(now) => now(),
        None => default_performance_now(),
    }
}

fn default_performance_now() -> f64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs_f64() * 1000.0).unwrap_or(0.0)
}

fn empty_deps() -> SurveyPopupConfigFeedDeps {
    SurveyPopupConfigFeedDeps {
        peek: Box::new(crate::packages::product::src::session_rating::common::survey_popup_config::default_survey_popup_payload),
        is_fresh: Box::new(|| false),
        region: Box::new(String::new),
        refresh: None,
        now: None,
    }
}

pub fn cloud_survey_popup_config_feed(
    client: Box<dyn SurveyPopupConfigClient>,
    access_token: Option<Box<dyn FnMut() -> Option<String>>>,
) -> SurveyPopupConfigFeed {
    struct Probe { client: std::rc::Rc<std::cell::RefCell<Box<dyn SurveyPopupConfigClient>>> }
    let shared = std::rc::Rc::new(std::cell::RefCell::new(client));
    let p1 = Probe { client: shared.clone() };
    let p2 = Probe { client: shared.clone() };
    let p3 = Probe { client: shared.clone() };
    let refresh_client = shared.clone();
    let refresh: Option<Box<dyn FnMut() -> Result<(), String>>> = access_token.map(move |mut token_fn| {
        let mut token_fn = token_fn;
        Box::new(move || {
            let token = token_fn();
            let options = ClientConfigFetchOptions { access_token: token };
            get_survey_popup_config(refresh_client.borrow_mut().as_mut(), Some(&options)).map(|_| ())
        }) as Box<dyn FnMut() -> Result<(), String>>
    });
    SurveyPopupConfigFeed::new(SurveyPopupConfigFeedDeps {
        peek: Box::new(move || peek_survey_popup_config(p1.client.borrow().as_ref(), None)),
        is_fresh: Box::new(move || is_survey_popup_config_fresh(p2.client.borrow().as_ref(), None)),
        region: Box::new(move || p3.client.borrow().region()),
        refresh,
        now: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct FakeClient {
        stored: Option<Map<String, Value>>,
        fetched: Option<Map<String, Value>>,
        region: String,
        resets: Vec<String>,
        gets: usize,
        last_token: Option<String>,
        fail: bool,
    }
    impl SurveyPopupConfigClient for FakeClient {
        fn get(&mut self, name: &str, options: &ClientConfigFetchOptions) -> Result<Option<Map<String, Value>>, String> {
            assert_eq!(name, CONFIG_NAME);
            self.gets += 1;
            self.last_token = options.access_token.clone();
            if self.fail { return Err("no network".into()); }
            self.stored = self.fetched.clone();
            Ok(self.fetched.clone())
        }
        fn peek(&self, name: &str, _now: Option<f64>) -> Option<Map<String, Value>> {
            assert_eq!(name, CONFIG_NAME);
            self.stored.clone()
        }
        fn region(&self) -> String { self.region.clone() }
        fn reset(&mut self, name: &str) { self.resets.push(name.to_string()); self.stored = None; }
    }

    fn partial() -> Map<String, Value> {
        let mut map = Map::new();
        map.insert("probability".into(), Value::from(0.25));
        map
    }

    #[core::prelude::v1::test]
    fn client_helpers_peek_fetch_and_reset() {
        let mut client = FakeClient { fetched: Some(partial()), region: "us".into(), ..Default::default() };
        assert!(!is_survey_popup_config_fresh(&client, None));
        let payload = peek_survey_popup_config(&client, None);
        assert_eq!(payload.config.probability, 0.005);
        let options = ClientConfigFetchOptions { access_token: Some("tok".into()) };
        let payload = get_survey_popup_config(&mut client, Some(&options)).unwrap();
        assert_eq!(payload.config.probability, 0.25);
        assert_eq!(client.last_token.as_deref(), Some("tok"));
        assert!(is_survey_popup_config_fresh(&client, Some(1.0)));
        reset_survey_popup_config_cache(&mut client);
        assert_eq!(client.resets, vec![CONFIG_NAME]);
        assert!(!is_survey_popup_config_fresh(&client, None));
    }

    #[core::prelude::v1::test]
    fn feed_without_refresh_is_ready_and_refreshes_when_stale_or_region_changes() {
        let clock = std::rc::Rc::new(std::cell::Cell::new(1000.0));
        let region = std::rc::Rc::new(std::cell::RefCell::new("us".to_string()));
        let calls = std::rc::Rc::new(std::cell::Cell::new(0usize));
        let c = clock.clone();
        let r = region.clone();
        let r2 = region.clone();
        let c2 = clock.clone();
        let feed = SurveyPopupConfigFeed::new(SurveyPopupConfigFeedDeps {
            peek: Box::new(crate::packages::product::src::session_rating::common::survey_popup_config::default_survey_popup_payload),
            is_fresh: Box::new(|| true),
            region: Box::new(move || { calls.set(calls.get() + 1); r.borrow().clone() }),
            refresh: None,
            now: Some(Box::new(move || c2.get())),
        });
        assert!(feed.is_ready());
        assert_eq!(feed.refreshed_at(), 1000.0);
        assert_eq!(feed.refreshed_region(), Some("us"));
        let mut feed = feed;
        let _ = &r2;
        clock.set(1000.0 + 10.0);
        assert!(feed.ready_for_evaluation());
        *region.borrow_mut() = "cn".to_string();
        assert!(feed.ready_for_evaluation());
        assert_eq!(feed.refreshed_at(), 1010.0);
        clock.set(1010.0 + SURVEY_POPUP_CONFIG_REFRESH_INTERVAL_MS);
        assert!(feed.ready_for_evaluation());
        assert_eq!(feed.refreshed_at(), 1010.0 + SURVEY_POPUP_CONFIG_REFRESH_INTERVAL_MS);
    }

    #[core::prelude::v1::test]
    fn feed_with_refresh_and_cloud_feed() {
        let clock = std::rc::Rc::new(std::cell::Cell::new(0.0));
        let refreshed = std::rc::Rc::new(std::cell::Cell::new(0usize));
        let c = clock.clone();
        let rf = refreshed.clone();
        let mut feed = SurveyPopupConfigFeed::new(SurveyPopupConfigFeedDeps {
            peek: Box::new(crate::packages::product::src::session_rating::common::survey_popup_config::default_survey_popup_payload),
            is_fresh: Box::new(|| false),
            region: Box::new(|| "us".into()),
            refresh: Some(Box::new(move || { rf.set(rf.get() + 1); Ok(()) })),
            now: Some(Box::new(move || c.get())),
        });
        assert_eq!(refreshed.get(), 1);
        assert!(feed.is_ready());
        let clock2 = clock.clone();
        let mut client = FakeClient { fetched: Some(partial()), region: "us".into(), ..Default::default() };
        // cloud feed uses real performance.now; use simple ready/cold path.
        let mut cloud = cloud_survey_popup_config_feed(Box::new(std::mem::take(&mut client)), Some(Box::new(|| Some("abc".into()))));
        assert!(cloud.is_ready());
        let payload = cloud.payload();
        assert_eq!(payload.config.probability, 0.25);
        let mut cloud_none = cloud_survey_popup_config_feed(Box::new(std::mem::take(&mut client)), None);
        assert!(cloud_none.is_ready());
        let _ = (clock2, feed.refreshed_at());
    }
}