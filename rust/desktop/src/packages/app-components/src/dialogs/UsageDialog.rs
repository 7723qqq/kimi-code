//! Port of `packages/app-components/src/dialogs/UsageDialog.vue` (176 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_core::src::api::types::AppSession;
use crate::packages::app_core::src::lib::session_stats::{
    firstTokenAverageMs, formatStatDuration, formatTokenSpeed, sessionCacheHitRate, SessionStats,
};
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/dialogs/UsageDialog.vue";
pub const TS_LINES: usize = 176;

pub const TS_FUNCTIONS: &[&str] = &["pct", "usageMetrics", "refresh"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub fn pct(ratio: Option<f64>) -> u32 {
    match ratio {
        Some(r) if r.is_finite() => (r * 100.0).round().clamp(0.0, 100.0) as u32,
        _ => 0,
    }
}

pub fn usage_metrics(stats: &SessionStats) -> (Option<i64>, Option<String>, String, String) {
    let hit = sessionCacheHitRate(stats);
    let first = firstTokenAverageMs(stats).map(formatStatDuration);
    let llm = formatStatDuration(stats.llmTotalMs);
    let speed = stats.tokenSpeedAverage.map(formatTokenSpeed).unwrap_or_default();
    (hit, first, llm, speed)
}

pub fn usage_dialog_el(metrics: &[(String, String)], th: Theme) -> Div {
    let mut dialog = div()
        .rounded(px(18.))
        .shadow(crate::packages::app_ui::src::theme::sheet_shadow())
        .border(px(1.))
        .border_color(th.line)
        .bg(th.surface)
        .p(px(16.))
        .flex()
        .flex_col()
        .gap(px(6.));
    for (k, v) in metrics {
        dialog = dialog.child(
            div()
                .flex()
                .flex_row()
                .justify_between()
                .text_size(px(12.))
                .child(div().text_color(th.muted).child(k.clone()))
                .child(div().text_color(th.text_strong).child(v.clone())),
        );
    }
    dialog
}

pub trait UsageDialogHost {
    fn get_usage(&mut self) -> Result<Value, String>;
    fn get_session(&mut self, session_id: &str) -> Result<Option<AppSession>, String>;
    fn active_session_id(&self) -> Option<String>;
    fn session_stats(&self) -> Option<SessionStats>;
}

#[derive(Default)]
pub struct DesktopUsageDialogHost {
    pub active_session: Option<String>,
    pub stats: Option<SessionStats>,
}

impl UsageDialogHost for DesktopUsageDialogHost {
    fn get_usage(&mut self) -> Result<Value, String> { crate::packages::app_components::src::composables::desktopHost::call("getUsage", serde_json::json!([])) }
    fn get_session(&mut self, session_id: &str) -> Result<Option<AppSession>, String> {
        let value = crate::packages::app_components::src::composables::desktopHost::call("getSession", serde_json::json!([session_id]))?;
        if value.is_null() { return Ok(None); }
        if value.get("id").and_then(Value::as_str) != Some(session_id) { return Err("session response requires the requested id".into()); }
        crate::packages::app_client::src::client::usePromptPipeline::app_session_from_value(value).map(Some)
    }
    fn active_session_id(&self) -> Option<String> { self.active_session.clone() }
    fn session_stats(&self) -> Option<SessionStats> { self.stats.clone() }
}

#[derive(Clone, Debug, PartialEq)]
pub enum UsageDialogEvent {
    Close,
}

#[derive(Clone, Debug, PartialEq)]
pub struct UsageDialogState {
    pub open: bool,
    pub session_id: Option<String>,
    pub loading: bool,
    pub quota: Option<Value>,
    pub fetched_session: Option<AppSession>,
    pub events: Vec<UsageDialogEvent>,
}

impl Default for UsageDialogState {
    fn default() -> Self {
        Self {
            open: false,
            session_id: None,
            loading: false,
            quota: None,
            fetched_session: None,
            events: Vec::new(),
        }
    }
}

impl UsageDialogState {
    pub fn new(open: bool, session_id: Option<&str>) -> Self {
        Self {
            open,
            session_id: session_id.map(str::to_string),
            ..Self::default()
        }
    }

    pub fn sync_props(
        &mut self,
        host: &mut dyn UsageDialogHost,
        open: bool,
        session_id: Option<&str>,
    ) -> bool {
        let trigger = open && (!self.open || self.session_id.as_deref() != session_id);
        self.open = open;
        self.session_id = session_id.map(str::to_string);
        if trigger {
            self.refresh(host);
            return true;
        }
        false
    }

    pub fn on_mounted(&mut self, host: &mut dyn UsageDialogHost) {
        if self.open {
            self.refresh(host);
        }
    }

    pub fn refresh(&mut self, host: &mut dyn UsageDialogHost) {
        self.loading = true;
        let quota = host.get_usage().ok();
        let session = self
            .session_id
            .as_deref()
            .and_then(|id| host.get_session(id).ok().flatten());
        self.quota = quota;
        self.fetched_session = session;
        self.loading = false;
    }

    pub fn session(&self) -> Option<&AppSession> {
        self.fetched_session.as_ref()
    }

    pub fn stats(&self, host: &dyn UsageDialogHost) -> Option<SessionStats> {
        let session_id = self.session_id.as_deref()?;
        if host.active_session_id().as_deref() == Some(session_id) {
            host.session_stats()
        } else {
            None
        }
    }

    pub fn hit_rate(&self, host: &dyn UsageDialogHost) -> Option<i64> {
        self.stats(host).map(|stats| sessionCacheHitRate(&stats)).unwrap_or(None)
    }

    pub fn first_token_avg(&self, host: &dyn UsageDialogHost) -> Option<f64> {
        self.stats(host).map(|stats| firstTokenAverageMs(&stats)).unwrap_or(None)
    }

    pub fn metrics(&self, host: &dyn UsageDialogHost) -> Option<(Option<i64>, Option<String>, String, String)> {
        self.stats(host).map(|stats| usage_metrics(&stats))
    }

    pub fn close(&mut self) {
        self.events.push(UsageDialogEvent::Close);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    struct Host {
        usage: Result<Value, String>,
        session: Result<Option<AppSession>, String>,
        active: Option<String>,
        stats: Option<SessionStats>,
    }

    impl UsageDialogHost for Host {
        fn get_usage(&mut self) -> Result<Value, String> {
            self.usage.clone()
        }
        fn get_session(&mut self, _session_id: &str) -> Result<Option<AppSession>, String> {
            self.session.clone()
        }
        fn active_session_id(&self) -> Option<String> {
            self.active.clone()
        }
        fn session_stats(&self) -> Option<SessionStats> {
            self.stats.clone()
        }
    }

    fn stats() -> SessionStats {
        SessionStats {
            llmTotalMs: 1200.0,
            firstTokenTotalMs: 400.0,
            firstTokenSampleCount: 2,
            cacheReadTokens: 80.0,
            cacheMissTokens: 20.0,
            tokenSpeedAverage: Some(42.0),
            ..crate::packages::app_core::src::lib::session_stats::emptySessionStats()
        }
    }

    #[core::prelude::v1::test]
    fn clamps_ratio_percentages() {
        assert_eq!(pct(None), 0);
        assert_eq!(pct(Some(f64::NAN)), 0);
        assert_eq!(pct(Some(-0.2)), 0);
        assert_eq!(pct(Some(0.456)), 46);
        assert_eq!(pct(Some(1.8)), 100);
    }

    #[core::prelude::v1::test]
    fn refreshes_usage_and_reads_active_session_stats() {
        let mut host = Host {
            usage: Ok(json!({"plan": "pro"})),
            session: Ok(Some(AppSession { id: "s1".into(), ..Default::default() })),
            active: Some("s1".into()),
            stats: Some(stats()),
        };
        let mut state = UsageDialogState::default();
        state.on_mounted(&mut host);
        assert!(state.sync_props(&mut host, true, Some("s1")));
        assert!(!state.loading);
        assert_eq!(state.quota, Some(json!({"plan": "pro"})));
        assert_eq!(state.session().unwrap().id, "s1");
        assert_eq!(state.hit_rate(&host), Some(80));
        assert!(state.first_token_avg(&host).is_some());
        let metrics = state.metrics(&host).unwrap();
        assert_eq!(metrics.0, Some(80));
        assert!(!metrics.2.is_empty());
        assert!(!metrics.3.is_empty());

        host.active = Some("s2".into());
        assert_eq!(state.hit_rate(&host), None);
        assert!(state.metrics(&host).is_none());
        host.session = Err("missing".into());
        host.usage = Err("offline".into());
        state.refresh(&mut host);
        assert_eq!(state.quota, None);
        assert!(state.session().is_none());
        state.close();
        assert_eq!(state.events, vec![UsageDialogEvent::Close]);
    }
}
