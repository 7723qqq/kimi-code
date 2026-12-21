//! Port of `apps/desktop/src/renderer/composables/useCacheHint.ts` (240 lines).
//! Full controller port: config cache, resume hint evaluation, submit
//! interception, interactive settle (`onSelect` / `onClose`) and action flow.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use std::sync::{Arc, Mutex};

use serde_json::{json, Value};

use crate::packages::app_client::src::client::deps::get_kimi_web_api;
use crate::packages::app_client::src::composables::useCacheHintPreference::{
    cache_hint_enabled, set_cache_hint_enabled, KEY_CACHE_HINT,
};
use crate::packages::product::src::cache_hint::index::{
    evaluate_cache_hint, CacheHintConfig, CacheHintDecision, CacheHintInput, CacheHintModelRule,
};

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/composables/useCacheHint.ts";
pub const TS_LINES: usize = 240;

pub const TS_FUNCTIONS: &[&str] = &["useCacheHint"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("CacheHintPayload", "interface"),
    ("CacheHintDeps", "interface"),
    ("CacheHintAction", "type"),
    ("CompactResult", "type"),
    ("useCacheHint", "function"),
];

pub const CONFIG_CACHE_MS: f64 = 5.0 * 60_000.0;
pub const COARSE_IDLE_FLOOR_MS: f64 = 60_000.0;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CacheHintPayload {
    pub text: String,
    pub attachments: Vec<Value>,
    pub restore_text: Option<String>,
    pub edit_text: Option<String>,
    pub restore_entries: Option<Vec<Value>>,
    pub snapshot: Option<Value>,
    pub skills: Option<Vec<Value>>,
    pub force_queue: Option<bool>,
}

impl CacheHintPayload {
    pub fn force_queue(&self) -> bool {
        self.force_queue.unwrap_or(false)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CacheHintAction {
    Compact,
    New,
    Continue,
    Never,
    Dismiss,
}

impl CacheHintAction {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Compact => "compact",
            Self::New => "new",
            Self::Continue => "continue",
            Self::Never => "never",
            Self::Dismiss => "dismiss",
        }
    }
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "compact" => Some(Self::Compact),
            "new" => Some(Self::New),
            "continue" => Some(Self::Continue),
            "never" => Some(Self::Never),
            "dismiss" => Some(Self::Dismiss),
            _ => None,
        }
    }
}

pub type CompactResult = Option<String>;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CacheHintNotification {
    pub severity: String,
    pub title: String,
}

#[derive(Clone)]
pub struct CacheHintDeps {
    pub session_id: Arc<dyn Fn() -> Option<String> + Send + Sync>,
    pub session_loading: Arc<dyn Fn() -> bool + Send + Sync>,
    pub working: Arc<dyn Fn() -> bool + Send + Sync>,
    pub context_tokens: Arc<dyn Fn() -> Option<f64> + Send + Sync>,
    pub model_id: Arc<dyn Fn() -> Option<String> + Send + Sync>,
    pub active_workspace_id: Arc<dyn Fn() -> Option<String> + Send + Sync>,
    pub updated_at: Arc<dyn Fn() -> Option<String> + Send + Sync>,
    pub submit: Arc<dyn Fn(&CacheHintPayload) + Send + Sync>,
    pub clear_composer: Arc<dyn Fn() + Send + Sync>,
    pub compact: Arc<dyn Fn() -> Result<CompactResult, String> + Send + Sync>,
    pub start_session_and_send: Arc<dyn Fn(&str, &CacheHintPayload) -> Result<bool, String> + Send + Sync>,
    pub open_new_session_draft: Arc<dyn Fn(&str) -> bool + Send + Sync>,
    pub notify: Arc<dyn Fn(&CacheHintNotification) + Send + Sync>,
    pub now: Arc<dyn Fn() -> f64 + Send + Sync>,
    pub load_config_raw: Option<Arc<dyn Fn() -> Result<Value, String> + Send + Sync>>,
    pub translate: Option<Arc<dyn Fn(&str) -> String + Send + Sync>>,
    pub set_preference: Option<Arc<dyn Fn(bool) + Send + Sync>>,
    pub is_enabled: Option<Arc<dyn Fn() -> bool + Send + Sync>>,
}

impl CacheHintDeps {
    fn now_ms(&self) -> f64 {
        (self.now)()
    }
    fn hint_enabled(&self) -> bool {
        match &self.is_enabled {
            Some(probe) => probe(),
            None => cache_hint_enabled(),
        }
    }
    fn translate_key(&self, key: &str) -> String {
        match &self.translate {
            Some(translate) => translate(key),
            None => key.to_string(),
        }
    }
}

fn parse_cache_hint_config(raw: &Value) -> Option<CacheHintConfig> {
    let record = raw.as_object()?;
    if record.get("version").and_then(Value::as_i64) != Some(1) {
        return None;
    }
    let config = record.get("config")?.as_object()?;
    let mut entries = Vec::new();
    for (model, rule) in config {
        let rule = rule.as_object()?;
        let min_tokens_to_hint = rule.get("min_tokens_to_hint")?.as_f64()?;
        let cache_duration = rule.get("cache_duration")?.as_f64()?;
        entries.push((
            model.clone(),
            CacheHintModelRule { min_tokens_to_hint, cache_duration },
        ));
    }
    Some(CacheHintConfig { version: 1, config: entries })
}

fn default_config_loader() -> Result<Value, String> {
    let api = get_kimi_web_api()?;
    api.call(
        "getClientConfig",
        &json!(["estimated_cache_duration", {"background": true}]),
    )
}

/// JavaScript `Date.parse` for ISO-like date strings. Returns epoch millis.
pub fn parse_js_date_ms(raw: &str) -> Option<f64> {
    let text = raw.trim();
    let bytes = text.as_bytes();
    if bytes.len() < 10 {
        return None;
    }
    let parse_num = |range: std::ops::Range<usize>| -> Option<i32> {
        text.get(range)?.parse::<i32>().ok()
    };
    let (year, month, day) = if bytes.get(4) == Some(&b'-') {
        (parse_num(0..4)?, parse_num(5..7)?, parse_num(8..10)?)
    } else {
        return None;
    };
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let mut hour = 0i32;
    let mut minute = 0i32;
    let mut second = 0i32;
    let mut millis = 0i32;
    let mut offset_minutes = 0i32;
    let mut index = 10usize;
    if bytes.get(index) == Some(&b'T') || bytes.get(index) == Some(&b' ') {
        index += 1;
        hour = parse_num(index..index + 2)?;
        index += 2;
        if bytes.get(index) == Some(&b':') {
            index += 1;
            minute = parse_num(index..index + 2)?;
            index += 2;
            if bytes.get(index) == Some(&b':') {
                index += 1;
                second = parse_num(index..index + 2)?;
                index += 2;
                if bytes.get(index) == Some(&b'.') {
                    index += 1;
                    let start = index;
                    while index < bytes.len() && bytes[index].is_ascii_digit() {
                        index += 1;
                    }
                    let frac = text.get(start..index)?;
                    let mut padded = frac.chars().take(3).collect::<String>();
                    while padded.len() < 3 {
                        padded.push('0');
                    }
                    millis = padded.parse::<i32>().ok()?;
                }
            }
        }
        match bytes.get(index) {
            Some(b'Z') | Some(b'z') => {
                index += 1;
            }
            Some(b'+') | Some(b'-') => {
                let sign = if bytes[index] == b'+' { 1 } else { -1 };
                index += 1;
                let offset_hour = parse_num(index..index + 2)?;
                index += 2;
                if bytes.get(index) == Some(&b':') {
                    index += 1;
                }
                let offset_minute = if index + 2 <= bytes.len() {
                    parse_num(index..index + 2).unwrap_or(0)
                } else {
                    0
                };
                offset_minutes = sign * (offset_hour * 60 + offset_minute);
            }
            _ => {}
        }
    }
    if index < bytes.len() && text[index..].trim().is_empty() {
        // trailing whitespace already trimmed
    }
    if !(0..=23).contains(&hour) || !(0..=59).contains(&minute) || !(0..=59).contains(&second) {
        return None;
    }
    // Howard Hinnant civil-from-days inverse.
    let y = year as i64 - if month <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = month as i64 + if month > 2 { -3 } else { 9 };
    let doy = (153 * mp + 2) / 5 + day as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146097 + doe - 719468;
    let total_ms = days * 86_400_000
        + (hour as i64) * 3_600_000
        + (minute as i64) * 60_000
        + (second as i64) * 1_000
        + millis as i64
        - (offset_minutes as i64) * 60_000;
    Some(total_ms as f64)
}

struct ConfigCacheEntry {
    at: f64,
    value: Option<CacheHintConfig>,
}

struct State {
    open: bool,
    idle_seconds: f64,
    total_tokens: f64,
    settle_active: bool,
    pending: Option<CacheHintPayload>,
    current_payload: Option<CacheHintPayload>,
    last_activity_at: Option<f64>,
    idle_prompted: bool,
    resume_checked: Vec<String>,
    config_cache: Option<ConfigCacheEntry>,
    config_loaded: bool,
}

pub struct UseCacheHint {
    deps: CacheHintDeps,
    state: Arc<Mutex<State>>,
}

fn lock_state(state: &Mutex<State>) -> std::sync::MutexGuard<'_, State> {
    state.lock().unwrap_or_else(|error| error.into_inner())
}

impl UseCacheHint {
    pub fn new(deps: CacheHintDeps) -> Self {
        Self {
            deps,
            state: Arc::new(Mutex::new(State {
                open: false,
                idle_seconds: 0.0,
                total_tokens: 0.0,
                settle_active: false,
                pending: None,
                current_payload: None,
                last_activity_at: None,
                idle_prompted: false,
                resume_checked: Vec::new(),
                config_cache: None,
                config_loaded: false,
            })),
        }
    }

    pub fn open(&self) -> bool {
        lock_state(&self.state).open
    }
    pub fn idle_seconds(&self) -> f64 {
        lock_state(&self.state).idle_seconds
    }
    pub fn total_tokens(&self) -> f64 {
        lock_state(&self.state).total_tokens
    }
    pub fn has_pending(&self) -> bool {
        lock_state(&self.state).pending.is_some()
    }

    pub fn reset_baseline(&self, updated_at: Option<&str>) {
        let parsed = updated_at.and_then(parse_js_date_ms);
        let mut state = lock_state(&self.state);
        state.last_activity_at = parsed;
        state.idle_prompted = false;
    }

    pub fn note_activity(&self) {
        let mut state = lock_state(&self.state);
        state.last_activity_at = Some(self.deps.now_ms());
        state.idle_prompted = false;
    }

    fn load_config(&self) -> Option<CacheHintConfig> {
        let now = self.deps.now_ms();
        {
            let state = lock_state(&self.state);
            if let Some(cache) = &state.config_cache {
                if now - cache.at < CONFIG_CACHE_MS {
                    return cache.value.clone();
                }
            }
        }
        let raw = match &self.deps.load_config_raw {
            Some(loader) => loader().ok(),
            None => default_config_loader().ok(),
        };
        let value = raw.and_then(|raw| parse_cache_hint_config(&raw));
        let mut state = lock_state(&self.state);
        state.config_cache = Some(ConfigCacheEntry { at: self.deps.now_ms(), value: value.clone() });
        state.config_loaded = true;
        value
    }

    fn show_locked(
        &self,
        state: &mut State,
        idle: f64,
        tokens: f64,
        payload: Option<CacheHintPayload>,
    ) {
        state.open = true;
        state.idle_seconds = idle;
        state.total_tokens = tokens;
        state.idle_prompted = true;
        state.settle_active = true;
        state.current_payload = payload;
    }

    fn set_preference_enabled(&self, enabled: bool) {
        if let Some(setter) = &self.deps.set_preference {
            setter(enabled);
            return;
        }
        let _ = set_cache_hint_enabled(enabled, &|key: &str, value: &str| {
            let _ = (key, value, KEY_CACHE_HINT);
        });
    }

    fn run_action(&self, action: CacheHintAction, payload: Option<CacheHintPayload>) {
        {
            let mut state = lock_state(&self.state);
            if action == CacheHintAction::Dismiss {
                state.pending = None;
                return;
            }
            if action == CacheHintAction::Never {
                self.set_preference_enabled(false);
            }
            if action == CacheHintAction::Compact {
                let result = match (self.deps.compact)() {
                    Ok(result) => result,
                    Err(_) => None,
                };
                if result.is_none() {
                    state.pending = None;
                    drop(state);
                    (self.deps.notify)(&CacheHintNotification {
                        severity: "warning".into(),
                        title: self.deps.translate_key("commands.cacheHint.compactFailed"),
                    });
                    return;
                }
            }
        }
        if action == CacheHintAction::New {
            let workspace_id = (self.deps.active_workspace_id)();
            let mut sent = false;
            if let (Some(payload), Some(workspace_id)) = (&payload, &workspace_id) {
                sent = (self.deps.start_session_and_send)(workspace_id, payload).unwrap_or(false);
            }
            lock_state(&self.state).pending = None;
            if payload.is_none() {
                if let Some(workspace_id) = &workspace_id {
                    (self.deps.open_new_session_draft)(workspace_id);
                }
            } else if sent {
                (self.deps.clear_composer)();
            } else {
                (self.deps.notify)(&CacheHintNotification {
                    severity: "warning".into(),
                    title: self.deps.translate_key("commands.cacheHint.newSessionFailed"),
                });
            }
            return;
        }
        if action == CacheHintAction::Compact {
            // Compact continues to the submit branch when a payload exists.
        }
        if let Some(next) = payload {
            lock_state(&self.state).pending = None;
            (self.deps.submit)(&next);
        }
    }

    pub fn on_select(&self, action: CacheHintAction) {
        let (was_active, payload) = {
            let mut state = lock_state(&self.state);
            if !state.settle_active {
                return;
            }
            state.open = false;
            state.settle_active = false;
            let payload = state.current_payload.take();
            (true, payload)
        };
        if was_active {
            self.run_action(action, payload);
        }
    }

    pub fn on_close(&self) {
        self.on_select(CacheHintAction::Dismiss);
    }

    pub fn unmount(&self) {
        let active = {
            let mut state = lock_state(&self.state);
            let active = state.settle_active;
            state.open = false;
            state.settle_active = false;
            state.current_payload = None;
            active
        };
        if active {
            self.run_action(CacheHintAction::Dismiss, None);
        }
    }

    pub fn maybe_show_on_resume(&self) -> bool {
        let session_id = match (self.deps.session_id)() {
            Some(id) => id,
            None => return false,
        };
        if (self.deps.session_loading)() || (self.deps.working)() {
            return false;
        }
        if lock_state(&self.state).resume_checked.iter().any(|id| id == &session_id) {
            return false;
        }
        let enabled = self.deps.hint_enabled();
        if !enabled {
            lock_state(&self.state).resume_checked.push(session_id);
            return false;
        }
        let updated_at = (self.deps.updated_at)();
        let parsed = match updated_at.as_deref().and_then(parse_js_date_ms) {
            Some(parsed) => parsed,
            None => return false,
        };
        let total_tokens = match (self.deps.context_tokens)() {
            Some(tokens) => tokens,
            None => return false,
        };
        let model_id = match (self.deps.model_id)() {
            Some(model) => model,
            None => return false,
        };
        {
            let mut state = lock_state(&self.state);
            state.resume_checked.push(session_id.clone());
            state.last_activity_at = Some(state.last_activity_at.unwrap_or(0.0).max(parsed));
        }
        let config = self.load_config();
        if (self.deps.session_id)().as_deref() != Some(session_id.as_str())
            || (self.deps.session_loading)()
            || (self.deps.working)()
        {
            return false;
        }
        let last_activity = {
            let state = lock_state(&self.state);
            parsed.max(state.last_activity_at.unwrap_or(0.0))
        };
        let decision = evaluate_cache_hint(&CacheHintInput {
            now: self.deps.now_ms(),
            last_active_at: Some(last_activity),
            total_tokens: Some(total_tokens),
            model_id: Some(model_id),
            config,
            dismissed: !self.deps.hint_enabled(),
        });
        if let CacheHintDecision::Hint { idle_seconds, total_tokens } = decision {
            let mut state = lock_state(&self.state);
            self.show_locked(&mut state, idle_seconds, total_tokens, None);
            return true;
        }
        false
    }

    pub fn maybe_intercept_submit(&self, payload: &CacheHintPayload) -> bool {
        {
            let mut state = lock_state(&self.state);
            if state.pending.is_some() {
                return true;
            }
            if state.open {
                state.pending = Some(payload.clone());
                return true;
            }
        }
        if payload.force_queue() || !self.deps.hint_enabled() || lock_state(&self.state).idle_prompted {
            return false;
        }
        if (self.deps.session_loading)() || (self.deps.working)() {
            return false;
        }
        let last_activity_at = match lock_state(&self.state).last_activity_at {
            Some(value) => value,
            None => return false,
        };
        if self.deps.now_ms() - last_activity_at < COARSE_IDLE_FLOOR_MS {
            return false;
        }
        let session_id = (self.deps.session_id)();
        let config = self.load_config();
        if session_id.is_none() || (self.deps.session_id)() != session_id {
            return false;
        }
        let decision = evaluate_cache_hint(&CacheHintInput {
            now: self.deps.now_ms(),
            last_active_at: Some(last_activity_at),
            total_tokens: (self.deps.context_tokens)(),
            model_id: (self.deps.model_id)(),
            config,
            dismissed: !self.deps.hint_enabled(),
        });
        if let CacheHintDecision::Hint { idle_seconds, total_tokens } = decision {
            let mut state = lock_state(&self.state);
            state.pending = Some(payload.clone());
            self.show_locked(&mut state, idle_seconds, total_tokens, Some(payload.clone()));
            return true;
        }
        false
    }

    pub fn config_loaded(&self) -> bool {
        lock_state(&self.state).config_loaded
    }
}

pub fn useCacheHint(deps: CacheHintDeps) -> UseCacheHint {
    UseCacheHint::new(deps)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex as StdMutex;

    struct Fixture {
        events: Arc<StdMutex<Vec<String>>>,
        now: Arc<StdMutex<f64>>,
        payloads: Arc<StdMutex<Vec<CacheHintPayload>>>,
        api_calls: Arc<StdMutex<usize>>,
        config_raw: Arc<StdMutex<Value>>,
        enabled: Arc<StdMutex<bool>>,
        controller: UseCacheHint,
    }

    fn fixture() -> Fixture {
        let events = Arc::new(StdMutex::new(Vec::new()));
        let now = Arc::new(StdMutex::new(1_700_000_000_000.0f64 + 400_000.0));
        let payloads = Arc::new(StdMutex::new(Vec::new()));
        let api_calls = Arc::new(StdMutex::new(0usize));
        let config_raw = Arc::new(StdMutex::new(json!({
            "version": 1,
            "config": { "kimi-k2": { "min_tokens_to_hint": 1000, "cache_duration": 100 } }
        })));
        let enabled = Arc::new(StdMutex::new(true));
        let updated_at = Arc::new(StdMutex::new(Some("2023-11-14T22:13:20.000Z".to_string())));
        let deps = CacheHintDeps {
            session_id: Arc::new(|| Some("s1".into())),
            session_loading: Arc::new(|| false),
            working: Arc::new(|| false),
            context_tokens: Arc::new(|| Some(5000.0)),
            model_id: Arc::new(|| Some("kimi-k2".into())),
            active_workspace_id: Arc::new(|| Some("w1".into())),
            updated_at: {
                let updated_at = updated_at.clone();
                Arc::new(move || updated_at.lock().unwrap().clone())
            },
            submit: {
                let payloads = payloads.clone();
                let events = events.clone();
                Arc::new(move |payload: &CacheHintPayload| {
                    payloads.lock().unwrap().push(payload.clone());
                    events.lock().unwrap().push("submit".into());
                })
            },
            clear_composer: {
                let events = events.clone();
                Arc::new(move || events.lock().unwrap().push("clear".into()))
            },
            compact: {
                let events = events.clone();
                Arc::new(move || {
                    events.lock().unwrap().push("compact".into());
                    Ok(Some("sent".into()))
                })
            },
            start_session_and_send: {
                let events = events.clone();
                Arc::new(move |workspace: &str, _payload: &CacheHintPayload| {
                    events.lock().unwrap().push(format!("start:{workspace}"));
                    Ok(true)
                })
            },
            open_new_session_draft: {
                let events = events.clone();
                Arc::new(move |workspace: &str| {
                    events.lock().unwrap().push(format!("draft:{workspace}"));
                    true
                })
            },
            notify: {
                let events = events.clone();
                Arc::new(move |notification: &CacheHintNotification| {
                    events.lock().unwrap().push(format!("notify:{}:{}", notification.severity, notification.title));
                })
            },
            now: {
                let now = now.clone();
                Arc::new(move || *now.lock().unwrap())
            },
            load_config_raw: {
                let config_raw = config_raw.clone();
                let api_calls = api_calls.clone();
                Some(Arc::new(move || {
                    *api_calls.lock().unwrap() += 1;
                    Ok(config_raw.lock().unwrap().clone())
                }))
            },
            translate: None,
            set_preference: Some(Arc::new(|_| {})),
            is_enabled: {
                let enabled = enabled.clone();
                Some(Arc::new(move || *enabled.lock().unwrap()))
            },
        };
        Fixture {
            events,
            now,
            payloads,
            api_calls,
            config_raw,
            enabled,
            controller: useCacheHint(deps),
        }
    }

    #[core::prelude::v1::test]
    fn parse_iso_dates_like_js() {
        assert_eq!(parse_js_date_ms("1970-01-01T00:00:00.000Z"), Some(0.0));
        assert_eq!(parse_js_date_ms("2023-11-14T22:13:20.000Z"), Some(1_700_000_000_000.0));
        assert_eq!(parse_js_date_ms("2023-11-15T06:13:20+08:00"), Some(1_700_000_000_000.0));
        assert_eq!(parse_js_date_ms("not a date"), None);
        assert_eq!(parse_js_date_ms("2023-13-01T00:00:00Z"), None);
    }

    #[core::prelude::v1::test]
    fn resume_hint_shows_and_actions_run_once() {
                let f = fixture();
        assert!(f.controller.maybe_show_on_resume());
        assert!(f.controller.open());
        assert_eq!(f.controller.idle_seconds(), 400.0);
        assert_eq!(f.controller.total_tokens(), 5000.0);
        // Already checked on resume.
        assert!(!f.controller.maybe_show_on_resume());
        // While open, submits are intercepted and queued as pending.
        let queued = CacheHintPayload { text: "queued".into(), ..Default::default() };
        assert!(f.controller.maybe_intercept_submit(&queued));
        assert!(f.controller.has_pending());
        // Selecting continue submits the original resume payload (none) and leaves open false.
        f.controller.on_select(CacheHintAction::Continue);
        assert!(!f.controller.open());
        // Pending remains from interception; next intercept returns true immediately.
        assert!(f.controller.maybe_intercept_submit(&queued));
    }

    #[core::prelude::v1::test]
    fn intercept_compact_new_dismiss_and_config_cache() {
                let f = fixture();
        f.controller.reset_baseline(Some("2023-11-14T22:13:20.000Z"));
        *f.now.lock().unwrap() = 1_700_000_000_000.0 + 200_000.0;
        let payload = CacheHintPayload {
            text: "hello".into(),
            attachments: vec![],
            restore_text: Some("restore".into()),
            ..Default::default()
        };
        assert!(f.controller.maybe_intercept_submit(&payload));
        assert!(f.controller.open());
        assert_eq!(*f.api_calls.lock().unwrap(), 1);
        f.controller.on_select(CacheHintAction::Compact);
        assert_eq!(*f.events.lock().unwrap(), vec!["compact", "submit"]);
        assert_eq!(f.payloads.lock().unwrap()[0].text, "hello");

        // Force queue bypasses interception.
        let forced = CacheHintPayload { text: "forced".into(), force_queue: Some(true), ..Default::default() };
        f.controller.note_activity();
        *f.now.lock().unwrap() += 200_000.0;
        assert!(!f.controller.maybe_intercept_submit(&forced));

        // Config cached across evaluations.
        f.controller.reset_baseline(Some("2023-11-14T22:13:20.000Z"));
        *f.now.lock().unwrap() += 1000.0;
        assert!(f.controller.maybe_intercept_submit(&payload));
        assert_eq!(*f.api_calls.lock().unwrap(), 1);
        f.controller.on_select(CacheHintAction::New);
        assert_eq!(*f.events.lock().unwrap(), vec!["compact", "submit", "start:w1", "clear"]);
    }

    #[core::prelude::v1::test]
    fn never_dismiss_and_unmount_paths() {
                let f = fixture();
        f.controller.reset_baseline(Some("2023-11-14T22:13:20.000Z"));
        *f.now.lock().unwrap() = 1_700_000_000_000.0 + 200_000.0;
        let payload = CacheHintPayload { text: "x".into(), ..Default::default() };
        assert!(f.controller.maybe_intercept_submit(&payload));
        f.controller.on_close();
        assert!(!f.controller.open());
        assert_eq!(*f.events.lock().unwrap(), Vec::<String>::new());

        // Disable preference, then resume is marked checked without loading config.
        let f2 = fixture();
        *f2.enabled.lock().unwrap() = false;
        assert!(!f2.controller.maybe_show_on_resume());
        assert!(!f2.controller.config_loaded());

        let f3 = fixture();
        f3.controller.reset_baseline(Some("2023-11-14T22:13:20.000Z"));
        *f3.now.lock().unwrap() = 1_700_000_000_000.0 + 200_000.0;
        assert!(f3.controller.maybe_intercept_submit(&payload));
        f3.controller.unmount();
        assert!(!f3.controller.open());
            }
}