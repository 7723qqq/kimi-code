//! Port of `packages/app-client/src/stores/sessionViews.ts`.
//!
//! The TS store binds Vue refs, timers and Pinia stores. Rust keeps the pure
//! state: workspace grouping, pinned entries, unread merging, the session time
//! clock lifecycle and per-session view rows.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use std::collections::{BTreeMap, HashMap};

pub const TS_SOURCE: &str = "packages/app-client/src/stores/sessionViews.ts";
pub const TS_LINES: usize = 525;

pub const TS_FUNCTIONS: &[&str] = &[
    "buildWorkspaceGroups",
    "clearAutomaticUnread",
    "clearSessionTimeClockTimer",
    "clearUnread",
    "ensureSessionTimeClock",
    "isMainTurnActive",
    "markManualUnread",
    "markUnread",
    "onSessionTimeClockVisibilityChange",
    "recentSessionsForWorkspace",
    "reloadUnread",
    "resumeSessionTimeClock",
    "setFlatSessionsFrontier",
    "startSessionTimeClockTimer",
    "stopSessionTimeClock",
    "tickSessionTimeClock",
    "toSessionBase",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("WorkspaceGroup", "interface"),
    ("Session", "interface"),
    ("PinnedEntry", "interface"),
    ("sessionViewsStore", "function"),
    ("formatTime", "function"),
];

pub const SESSION_TIME_CLOCK_INTERVAL_MS: f64 = 30_000.0;
pub const JS_MAX_SAFE_INTEGER: f64 = 9_007_199_254_740_991.0;

/// The session fields the views read.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ViewSession {
    pub id: String,
    pub title: String,
    pub updatedAt: String,
    pub parentSessionId: Option<String>,
    pub archived: bool,
    pub pendingInteraction: String,
    pub lastTurnReason: String,
    pub mainTurnActive: bool,
    pub workspaceId: Option<String>,
    pub cwd: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Session {
    pub id: String,
    pub title: String,
    pub time: String,
    pub busy: bool,
    pub pendingInteraction: String,
    pub lastTurnReason: String,
    pub updatedAt: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WorkspaceView {
    pub id: String,
    pub hostId: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WorkspaceGroup {
    pub workspace: WorkspaceView,
    pub sessions: Vec<Session>,
    pub pinnedCount: usize,
    pub hasMore: bool,
    pub loadingMore: bool,
    pub initialCount: f64,
}

/// `isMainTurnActive`: an in-flight prompt or the listed turn flag.
pub fn is_main_turn_active(in_flight: bool, listed: Option<bool>, session_main_turn_active: Option<bool>) -> bool {
    in_flight || listed.unwrap_or(session_main_turn_active.unwrap_or(false))
}

/// `toSessionBase`: the row fields shown in the sidebar.
pub fn to_session_base(session: &ViewSession, formatted_time: impl Fn(&str) -> String, in_flight: bool) -> Session {
    Session {
        id: session.id.clone(),
        title: session.title.clone(),
        time: formatted_time(&session.updatedAt),
        busy: is_main_turn_active(in_flight, Some(session.mainTurnActive), None),
        pendingInteraction: session.pendingInteraction.clone(),
        lastTurnReason: session.lastTurnReason.clone(),
        updatedAt: session.updatedAt.clone(),
    }
}

fn updated_ms(value: &str) -> i64 {
    // Same ISO parser as the desktop list logic (installed submodules may differ).
    let bytes = value.as_bytes();
    if bytes.len() < 19 || bytes[4] != b'-' || bytes[7] != b'-' || bytes[10] != b'T' {
        return i64::MIN;
    }
    let parse = |range: std::ops::Range<usize>| value[range].parse::<i64>().ok();
    let (Some(y), Some(m), Some(d)) = (parse(0..4), parse(5..7), parse(8..10)) else {
        return i64::MIN;
    };
    let (Some(h), Some(min), Some(sec)) = (parse(11..13), parse(14..16), parse(17..19)) else {
        return i64::MIN;
    };
    let y2 = if m <= 2 { y - 1 } else { y };
    let era = if y2 >= 0 { y2 } else { y2 - 399 } / 400;
    let yoe = y2 - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    ((days * 24 + h) * 60 + min) * 60_000 + sec * 1000
}

/// Session accessors the grouping needs from the workspaces and hosts stores.
pub struct GroupsEnv<'a> {
    pub workspace_of: &'a dyn Fn(&ViewSession) -> String,
    pub workspaces_view: &'a [WorkspaceView],
    pub pinned_session_ids: &'a [String],
    pub host_unavailable: &'a dyn Fn(Option<&str>) -> bool,
    pub sessions_has_more: &'a HashMap<String, bool>,
    pub sessions_loading_more: &'a HashMap<String, bool>,
    pub sessions_initial_count: &'a HashMap<String, f64>,
    pub initial_page_size: f64,
    pub format_time: &'a dyn Fn(&str) -> String,
    pub in_flight: &'a dyn Fn(&str) -> bool,
}

/// `buildWorkspaceGroups`: top-level unarchived sessions grouped by workspace,
/// newest first; pinned sessions are excluded (and counted) when asked, and
/// unavailable hosts show empty groups.
pub fn build_workspace_groups(listed: &[ViewSession], exclude_pinned: bool, env: &GroupsEnv<'_>) -> Vec<WorkspaceGroup> {
    let pinned: std::collections::HashSet<&str> = env.pinned_session_ids.iter().map(String::as_str).collect();
    let mut by_workspace: BTreeMap<String, Vec<Session>> = BTreeMap::new();
    let mut pinned_counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut sorted: Vec<&ViewSession> = listed.iter().collect();
    sorted.sort_by_key(|session| std::cmp::Reverse(updated_ms(&session.updatedAt)));
    for session in sorted {
        if session.parentSessionId.is_some() || session.archived {
            continue;
        }
        let workspace = (env.workspace_of)(session);
        if exclude_pinned && pinned.contains(session.id.as_str()) {
            *pinned_counts.entry(workspace).or_default() += 1;
            continue;
        }
        by_workspace.entry(workspace).or_default().push(to_session_base(session, |updated| (env.format_time)(updated), (env.in_flight)(&session.id)));
    }
    env.workspaces_view
        .iter()
        .map(|workspace| {
            let unavailable = (env.host_unavailable)(workspace.hostId.as_deref());
            WorkspaceGroup {
                workspace: workspace.clone(),
                sessions: if unavailable { Vec::new() } else { by_workspace.get(&workspace.id).cloned().unwrap_or_default() },
                pinnedCount: if unavailable { 0 } else { pinned_counts.get(&workspace.id).copied().unwrap_or(0) },
                hasMore: !unavailable && *env.sessions_has_more.get(&workspace.id).unwrap_or(&false),
                loadingMore: !unavailable && *env.sessions_loading_more.get(&workspace.id).unwrap_or(&false),
                initialCount: *env.sessions_initial_count.get(&workspace.id).unwrap_or(&env.initial_page_size),
            }
        })
        .collect()
}

/// Unread flags: automatic and manual marks merge into one record.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct UnreadState {
    pub automatic: BTreeMap<String, bool>,
    pub manual: BTreeMap<String, bool>,
}

impl UnreadState {
    pub fn mark_unread(&mut self, session_id: &str) {
        self.automatic.insert(session_id.to_string(), true);
    }

    pub fn mark_manual_unread(&mut self, session_id: &str) {
        self.manual.insert(session_id.to_string(), true);
    }

    pub fn clear_automatic_unread(&mut self, session_id: &str) {
        self.automatic.insert(session_id.to_string(), false);
    }

    pub fn clear_unread(&mut self, session_id: &str) {
        self.clear_automatic_unread(session_id);
        self.manual.insert(session_id.to_string(), false);
    }

    /// `unreadBySession`: only truthy entries, manual marks winning.
    pub fn unread_by_session(&self) -> BTreeMap<String, bool> {
        let mut out = BTreeMap::new();
        for (id, unread) in &self.automatic {
            if *unread {
                out.insert(id.clone(), true);
            }
        }
        for (id, unread) in &self.manual {
            if *unread {
                out.insert(id.clone(), true);
            }
        }
        out
    }
}

/// The session time clock: a counter bumped every `SESSION_TIME_CLOCK_INTERVAL_MS`
/// while the document is visible, with a resume timer when it was hidden.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SessionTimeClock {
    pub value: f64,
    pub last_tick_at: f64,
    pub interval_running: bool,
    pub resume_due_at: Option<f64>,
    pub visibility_listening: bool,
    pub document_hidden: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClockTransition {
    None,
    StartInterval,
    ScheduleResume { after_ms: u64 },
    ClearTimers,
}

impl SessionTimeClock {
    pub fn new() -> Self {
        Self::default()
    }

    /// `tickSessionTimeClock`: the value wraps at MAX_SAFE_INTEGER.
    pub fn tick(&mut self, now: f64) {
        self.last_tick_at = now;
        self.value = (self.value + 1.0) % JS_MAX_SAFE_INTEGER;
    }

    pub fn start_interval(&mut self) {
        if self.interval_running {
            return;
        }
        self.interval_running = true;
    }

    pub fn clear_timers(&mut self) {
        self.resume_due_at = None;
        self.interval_running = false;
    }

    /// `resumeSessionTimeClock`: tick immediately when the interval already
    /// elapsed, otherwise schedule the remainder.
    pub fn resume(&mut self, now: f64) -> ClockTransition {
        if self.interval_running || self.resume_due_at.is_some() {
            return ClockTransition::None;
        }
        let remaining = SESSION_TIME_CLOCK_INTERVAL_MS - (now - self.last_tick_at);
        if remaining <= 0.0 {
            self.tick(now);
            self.start_interval();
            return ClockTransition::StartInterval;
        }
        self.resume_due_at = Some(now + remaining);
        ClockTransition::ScheduleResume { after_ms: remaining as u64 }
    }

    /// The resume timer fired.
    pub fn on_resume_timer(&mut self, now: f64) {
        self.resume_due_at = None;
        self.tick(now);
        self.start_interval();
    }

    /// `onSessionTimeClockVisibilityChange`: hidden clears timers, visible resumes.
    pub fn on_visibility_change(&mut self, hidden: bool, now: f64) -> ClockTransition {
        self.document_hidden = hidden;
        if hidden {
            self.clear_timers();
            return ClockTransition::ClearTimers;
        }
        self.resume(now)
    }

    /// `ensureSessionTimeClock`: wire the listener once and start when visible.
    pub fn ensure(&mut self, now: f64) -> ClockTransition {
        if self.interval_running || self.visibility_listening {
            return ClockTransition::None;
        }
        self.last_tick_at = now;
        self.visibility_listening = true;
        if !self.document_hidden {
            self.start_interval();
            return ClockTransition::StartInterval;
        }
        ClockTransition::None
    }

    pub fn stop(&mut self) {
        self.clear_timers();
        self.visibility_listening = false;
    }

    pub fn clear_session_time_clock_timer(&mut self) {
        self.clear_timers();
    }

    pub fn start_session_time_clock_timer(&mut self) {
        self.start_interval();
    }

    pub fn stop_session_time_clock(&mut self) {
        self.stop();
    }
}

/// `reloadUnread`: replaces automatic/manual unread sets from persisted storage.
pub fn reload_unread(
    state: &mut UnreadState,
    automatic: impl IntoIterator<Item = String>,
    manual: impl IntoIterator<Item = String>,
) {
    state.automatic.clear();
    state.manual.clear();
    for id in automatic {
        state.automatic.insert(id, true);
    }
    for id in manual {
        state.manual.insert(id, true);
    }
}

/// `recentSessionsForWorkspace`: open then recently-done sessions of one
/// workspace, newest first, capped.
pub fn recent_sessions_for_workspace(
    open: &[ViewSession],
    done: &[ViewSession],
    workspace_id: &str,
    workspace_of: impl Fn(&ViewSession) -> String,
    limit: usize,
    format_time: impl Fn(&str) -> String,
) -> Vec<Session> {
    let mut rows: Vec<(String, Session)> = Vec::new();
    for session in open.iter().filter(|session| !session.archived && workspace_of(session) == workspace_id) {
        rows.push((session.updatedAt.clone(), to_session_base(session, |updated| format_time(updated), false)));
    }
    for session in done.iter().filter(|session| workspace_of(session) == workspace_id) {
        rows.push((session.updatedAt.clone(), to_session_base(session, |updated| format_time(updated), false)));
    }
    rows.sort_by_key(|(updated, _)| std::cmp::Reverse(updated_ms(updated)));
    rows.into_iter().take(limit).map(|(_, row)| row).collect()
}

/// `setFlatSessionsFrontier` holds the oldest visible timestamp.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FlatSessionsFrontier {
    pub value: Option<i64>,
}

impl FlatSessionsFrontier {
    pub fn set(&mut self, value: Option<i64>) {
        self.value = value;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(id: &str, updated: &str) -> ViewSession {
        ViewSession { id: id.to_string(), title: id.to_string(), updatedAt: updated.to_string(), ..Default::default() }
    }

    fn env<'a>(
        workspace_of: &'a dyn Fn(&ViewSession) -> String,
        workspaces: &'a [WorkspaceView],
        pinned: &'a [String],
        unavailable: &'a dyn Fn(Option<&str>) -> bool,
        has_more: &'a HashMap<String, bool>,
    ) -> GroupsEnv<'a> {
        env_with(workspace_of, workspaces, pinned, unavailable, has_more, &|_: &str| String::new())
    }

    fn env_with<'a>(
        workspace_of: &'a dyn Fn(&ViewSession) -> String,
        workspaces: &'a [WorkspaceView],
        pinned: &'a [String],
        unavailable: &'a dyn Fn(Option<&str>) -> bool,
        has_more: &'a HashMap<String, bool>,
        format_time: &'a dyn Fn(&str) -> String,
    ) -> GroupsEnv<'a> {
        let loading: &'a HashMap<String, bool> = Box::leak(Box::new(HashMap::new()));
        let counts: &'a HashMap<String, f64> = Box::leak(Box::new(HashMap::new()));
        let no_inflight: &'a dyn Fn(&str) -> bool = &|_| false;
        GroupsEnv {
            workspace_of,
            workspaces_view: workspaces,
            pinned_session_ids: pinned,
            host_unavailable: unavailable,
            sessions_has_more: has_more,
            sessions_loading_more: loading,
            sessions_initial_count: counts,
            initial_page_size: 20.0,
            format_time,
            in_flight: no_inflight,
        }
    }

    #[core::prelude::v1::test]
    fn groups_sessions_by_workspace_newest_first() {
        let workspace_of = |session: &ViewSession| session.workspaceId.clone().unwrap_or_default();
        let workspaces = vec![WorkspaceView { id: "w1".into(), hostId: None }, WorkspaceView { id: "w2".into(), hostId: Some("h2".into()) }];
        let pinned = vec!["p1".to_string()];
        let unavailable = |host: Option<&str>| host == Some("h2");
        let has_more = HashMap::from([("w1".to_string(), true)]);
        let listed = vec![
            ViewSession { workspaceId: Some("w1".into()), ..session("s1", "2026-01-01T00:00:00.000Z") },
            ViewSession { workspaceId: Some("w1".into()), ..session("s2", "2026-01-03T00:00:00.000Z") },
            ViewSession { workspaceId: Some("w1".into()), ..session("p1", "2026-01-02T00:00:00.000Z") },
            ViewSession { workspaceId: Some("w1".into()), parentSessionId: Some("s1".into()), ..session("child", "2026-01-04T00:00:00.000Z") },
            ViewSession { workspaceId: Some("w1".into()), archived: true, ..session("archived", "2026-01-04T00:00:00.000Z") },
            ViewSession { workspaceId: Some("w2".into()), ..session("s3", "2026-01-05T00:00:00.000Z") },
        ];
        let groups = build_workspace_groups(&listed, true, &env(&workspace_of, &workspaces, &pinned, &unavailable, &has_more));
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].sessions.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), vec!["s2", "s1"]);
        assert_eq!(groups[0].pinnedCount, 1);
        assert!(groups[0].hasMore);
        assert_eq!(groups[0].initialCount, 20.0);
        // The unavailable host shows an empty group.
        assert!(groups[1].sessions.is_empty());
        assert_eq!(groups[1].pinnedCount, 0);
        assert!(!groups[1].hasMore);
        // Keeping pinned sessions includes them.
        let groups = build_workspace_groups(&listed, false, &env(&workspace_of, &workspaces, &pinned, &unavailable, &has_more));
        assert!(groups[0].sessions.iter().any(|s| s.id == "p1"));
        assert_eq!(groups[0].pinnedCount, 0);
        // Times are formatted through the injected formatter.
        let format = |updated: &str| updated.to_string();
        let groups = build_workspace_groups(&listed, true, &env_with(&workspace_of, &workspaces, &pinned, &unavailable, &has_more, &format));
        assert_eq!(groups[0].sessions[0].time, "2026-01-03T00:00:00.000Z");
    }

    #[core::prelude::v1::test]
    fn merges_unread_flags() {
        let mut unread = UnreadState::default();
        unread.mark_unread("a");
        unread.mark_manual_unread("b");
        assert_eq!(unread.unread_by_session(), BTreeMap::from([("a".to_string(), true), ("b".to_string(), true)]));
        unread.clear_automatic_unread("a");
        assert!(!unread.unread_by_session().contains_key("a"));
        unread.clear_unread("b");
        assert!(unread.unread_by_session().is_empty());
    }

    #[core::prelude::v1::test]
    fn runs_the_time_clock_lifecycle() {
        let mut clock = SessionTimeClock::new();
        assert_eq!(clock.ensure(0.0), ClockTransition::StartInterval);
        assert!(clock.interval_running);
        assert_eq!(clock.ensure(0.0), ClockTransition::None);
        clock.tick(100.0);
        assert_eq!(clock.value, 1.0);
        assert_eq!(clock.on_visibility_change(true, 100.0), ClockTransition::ClearTimers);
        assert!(!clock.interval_running);
        // Resuming schedules the remainder of the interval.
        assert_eq!(clock.on_visibility_change(false, 100.0), ClockTransition::ScheduleResume { after_ms: 30_000 });
        assert!(clock.resume_due_at.is_some());
        assert_eq!(clock.resume(100.0), ClockTransition::None);
        clock.on_resume_timer(30_100.0);
        assert_eq!(clock.value, 2.0);
        assert!(clock.interval_running);
        // After a long pause the resume ticks immediately.
        clock.clear_timers();
        clock.last_tick_at = 0.0;
        assert_eq!(clock.resume(60_000.0), ClockTransition::StartInterval);
        assert_eq!(clock.value, 3.0);
        // The value wraps at the JS max safe integer.
        clock.value = JS_MAX_SAFE_INTEGER - 1.0;
        clock.tick(1.0);
        assert_eq!(clock.value, 0.0);
        clock.stop();
        assert!(!clock.visibility_listening && !clock.interval_running);
    }

    #[core::prelude::v1::test]
    fn lists_recent_workspace_sessions() {
        let open = vec![
            ViewSession { workspaceId: Some("w1".into()), ..session("a", "2026-01-01T00:00:00.000Z") },
            ViewSession { workspaceId: Some("w2".into()), ..session("b", "2026-01-02T00:00:00.000Z") },
        ];
        let done = vec![ViewSession { workspaceId: Some("w1".into()), archived: true, ..session("c", "2026-01-03T00:00:00.000Z") }];
        let rows = recent_sessions_for_workspace(&open, &done, "w1", |s| s.workspaceId.clone().unwrap_or_default(), 5, |u| u.to_string());
        assert_eq!(rows.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), vec!["c", "a"]);
        let capped = recent_sessions_for_workspace(&open, &done, "w1", |s| s.workspaceId.clone().unwrap_or_default(), 1, |u| u.to_string());
        assert_eq!(capped.len(), 1);
        assert!(is_main_turn_active(true, None, None));
        assert!(is_main_turn_active(false, None, Some(true)));
        assert!(!is_main_turn_active(false, Some(false), Some(true)));
        let mut frontier = FlatSessionsFrontier::default();
        frontier.set(Some(5));
        assert_eq!(frontier.value, Some(5));
    }
}


pub fn document_hidden(is_hidden: bool) -> bool {
    is_hidden
}

pub fn documentHidden(is_hidden: bool) -> bool {
    document_hidden(is_hidden)
}

pub fn format_time(now_ms: i64, iso_ms: i64, fallback_iso: &str, just_now_label: &str) -> String {
    let diff_ms = now_ms - iso_ms;
    if diff_ms < 60_000 {
        return just_now_label.to_string();
    }
    let diff_h = diff_ms as f64 / 3_600_000.0;
    if diff_h < 1.0 {
        return format!("{}m", (diff_ms as f64 / 60_000.0).round() as i64);
    }
    if diff_h < 24.0 {
        return format!("{}h", diff_h.round() as i64);
    }
    let diff_d = diff_ms as f64 / 86_400_000.0;
    if diff_d < 7.0 {
        return format!("{}d", diff_d.round() as i64);
    }
    if diff_d < 30.0 {
        return format!("{}w", (diff_d / 7.0).round() as i64);
    }
    if diff_d < 365.0 {
        return format!("{}mo", (diff_d / 30.0).round() as i64);
    }
    let _ = fallback_iso;
    format!("{}y", (diff_d / 365.0).round() as i64)
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SessionViewsStoreState {
    pub unread: UnreadState,
    pub clock: SessionTimeClock,
    pub frontier: FlatSessionsFrontier,
    pub local_approval_counts: BTreeMap<String, usize>,
}

impl SessionViewsStoreState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn tick_session_time_clock(&mut self, now: f64) {
        self.clock.tick(now);
    }

    pub fn resume_session_time_clock(&mut self, now: f64) -> ClockTransition {
        self.clock.resume(now)
    }

    pub fn on_session_time_clock_visibility_change(&mut self, hidden: bool, now: f64) -> ClockTransition {
        self.clock.on_visibility_change(hidden, now)
    }

    pub fn ensure_session_time_clock(&mut self, now: f64) -> ClockTransition {
        self.clock.ensure(now)
    }

    pub fn set_flat_sessions_frontier(&mut self, value: Option<i64>) {
        self.frontier.set(value);
    }
}

pub fn session_views_store() -> SessionViewsStoreState {
    SessionViewsStoreState::new()
}
