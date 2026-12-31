//! Port of `packages/app-components/src/composables/useFileStaleness.ts`.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use crate::packages::app_components::src::chatTurnRendering::normalizePathKey;
use crate::packages::app_core::src::client::tool_diff::tool_file_path;
use crate::packages::app_core::src::client::types::ChatTurn;
use crate::packages::app_core::src::lib::normalize_tool_name::normalizeToolName;

pub const TS_SOURCE: &str = "packages/app-components/src/composables/useFileStaleness.ts";
pub const TS_LINES: usize = 113;

const EDIT_KINDS: &[&str] = &["edit", "multi_edit", "write"];

fn is_edit_kind(name: &str) -> bool {
    let normalized = normalizeToolName(name);
    EDIT_KINDS.contains(&normalized.as_str())
}

struct EditToolView {
    id: String,
    name: String,
    status: String,
    arg: String,
}

fn tools_of(turn: &ChatTurn) -> Vec<EditToolView> {
    if !turn.blocks.is_empty() {
        let mut out = Vec::new();
        for block in &turn.blocks {
            if block.get("kind").and_then(|v| v.as_str()) != Some("tool") {
                continue;
            }
            let Some(tool) = block.get("tool") else { continue; };
            let field = |key: &str| -> String {
                tool.get(key).and_then(|v| v.as_str()).unwrap_or("").to_string()
            };
            out.push(EditToolView {
                id: field("id"),
                name: field("name"),
                status: field("status"),
                arg: field("arg"),
            });
        }
        return out;
    }
    turn.tools
        .iter()
        .map(|tool| EditToolView {
            id: tool.id.clone(),
            name: tool.name.clone(),
            status: tool.status.clone(),
            arg: tool.arg.clone(),
        })
        .collect()
}

pub fn completed_edit_tool_ids(turn: &ChatTurn) -> Vec<String> {
    tools_of(turn)
        .into_iter()
        .filter(|tool| tool.status == "ok" && is_edit_kind(&tool.name))
        .map(|tool| tool.id)
        .collect()
}

pub fn running_edit_tool_ids(turn: &ChatTurn) -> Vec<String> {
    tools_of(turn)
        .into_iter()
        .filter(|tool| tool.status == "running" && is_edit_kind(&tool.name))
        .map(|tool| tool.id)
        .collect()
}

fn tool_path_keys(path: &str, cwd: Option<&str>) -> Vec<String> {
    let norm = path.replace('\\', "/");
    let bytes = norm.as_bytes();
    let is_absolute = norm.starts_with('/')
        || norm.starts_with("//")
        || (bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && bytes[2] == b'/');
    let cwd = cwd.filter(|value| !value.is_empty());
    if is_absolute || cwd.is_none() {
        return vec![normalizePathKey(path)];
    }
    let cwd = cwd.unwrap_or("").trim_end_matches('/');
    vec![
        normalizePathKey(path),
        normalizePathKey(&format!("{}/{}", cwd, norm)),
    ]
}

pub fn turn_file_edit_counts(
    turn: &ChatTurn,
    cwd: Option<&str>,
    skip_tool_id: Option<&dyn Fn(&str) -> bool>,
) -> HashMap<String, usize> {
    let mut counts: HashMap<String, usize> = HashMap::new();
    for tool in tools_of(turn) {
        if tool.status != "ok" || !is_edit_kind(&tool.name) {
            continue;
        }
        if skip_tool_id.is_some_and(|skip| skip(&tool.id)) {
            continue;
        }
        let Some(path) = tool_file_path(&tool.arg) else { continue; };
        for key in tool_path_keys(&path, cwd) {
            *counts.entry(key).or_insert(0) += 1;
        }
    }
    counts
}

pub fn edited_file_count(turns: &[ChatTurn], cwd: Option<&str>) -> usize {
    let mut paths: HashSet<String> = HashSet::new();
    let mut unnamed: usize = 0;
    for turn in turns {
        for tool in tools_of(turn) {
            if tool.status != "ok" || !is_edit_kind(&tool.name) {
                continue;
            }
            match tool_file_path(&tool.arg) {
                Some(path) => {
                    if let Some(last) = tool_path_keys(&path, cwd).last() {
                        paths.insert(last.clone());
                    }
                }
                None => unnamed += 1,
            }
        }
    }
    paths.len() + unnamed
}

pub fn edited_file_markers(
    turns: &[ChatTurn],
    cwd: Option<&str>,
    is_history_tool: Option<&dyn Fn(&str, &str) -> bool>,
) -> HashMap<String, String> {
    let mut markers: HashMap<String, String> = HashMap::new();
    for turn in turns {
        let skip = |tool_id: &str| is_history_tool.is_some_and(|history| history(&turn.id, tool_id));
        let counts = turn_file_edit_counts(turn, cwd, Some(&skip));
        for (path_key, count) in counts {
            markers.insert(path_key, format!("{}:{}", turn.id, count));
        }
    }
    markers
}

pub fn is_stale_since(
    markers: &HashMap<String, String>,
    snapshot: &HashMap<String, Option<String>>,
    keys: &[String],
) -> bool {
    keys.iter().any(|key| {
        markers.get(key) != snapshot.get(key).and_then(|value| value.as_ref())
    })
}

fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = year - if month <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = month + if month > 2 { -3 } else { 9 };
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn parse_js_date_ms(input: &str) -> Option<f64> {
    let s = input.trim();
    if s.is_empty() {
        return None;
    }
    let bytes = s.as_bytes();
    if bytes.len() < 10 {
        return None;
    }
    let date_part = &s[..10];
    let mut date_iter = date_part.split('-');
    let year: i64 = date_iter.next()?.parse().ok()?;
    let month: i64 = date_iter.next()?.parse().ok()?;
    let day: i64 = date_iter.next()?.parse().ok()?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let mut hour: i64 = 0;
    let mut minute: i64 = 0;
    let mut second: i64 = 0;
    let mut millis: i64 = 0;
    let mut offset_minutes: i64 = 0;
    if bytes.len() > 10 {
        let rest = s[10..].trim_start();
        let rest = rest.strip_prefix(['T', 't']).or_else(|| rest.strip_prefix(' '));
        let Some(time_and_zone) = rest else { return None; };
        let mut time_part = time_and_zone;
        let mut zone_part = "";
        if let Some(stripped) = time_and_zone.strip_suffix(['Z', 'z']) {
            time_part = stripped;
        } else if let Some(pos) = time_and_zone.rfind(['+', '-']) {
            time_part = &time_and_zone[..pos];
            zone_part = &time_and_zone[pos..];
        }
        let colon_count = time_part.matches(':').count();
        let (hms, frac) = match time_part.find('.') {
            Some(pos) => (&time_part[..pos], Some(&time_part[pos + 1..])),
            None => (time_part, None),
        };
        let mut pieces = hms.split(':');
        hour = pieces.next()?.parse().ok()?;
        minute = pieces.next().unwrap_or("0").parse().ok()?;
        second = if colon_count >= 2 { pieces.next().unwrap_or("0").parse().ok()? } else { 0 };
        if let Some(frac) = frac {
            let digits: String = frac.chars().take_while(|c| c.is_ascii_digit()).collect();
            if digits.is_empty() {
                return None;
            }
            let mut padded = digits;
            while padded.len() < 3 { padded.push('0'); }
            millis = padded[..3].parse().ok()?;
        }
        if !zone_part.is_empty() {
            let sign = if zone_part.starts_with('-') { -1 } else { 1 };
            let digits = zone_part[1..].replace(':', "");
            if digits.len() >= 4 {
                let oh: i64 = digits[..2].parse().ok()?;
                let om: i64 = digits[2..4].parse().ok()?;
                offset_minutes = sign * (oh * 60 + om);
            } else if digits.len() == 2 {
                let oh: i64 = digits.parse().ok()?;
                offset_minutes = sign * oh * 60;
            } else {
                return None;
            }
        }
    }
    let days = days_from_civil(year, month, day);
    let total = ((days * 24 + hour) * 60 + minute - offset_minutes) * 60 + second;
    Some((total as f64) * 1000.0 + millis as f64)
}

fn current_epoch_ms() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as f64)
        .unwrap_or(0.0)
}

#[derive(Clone)]
struct SavedSnapshot {
    keys: Vec<String>,
    snapshot: HashMap<String, Option<String>>,
}

#[derive(Clone)]
struct TrackerShared {
    stale: Rc<Cell<bool>>,
    keys: Rc<RefCell<Vec<String>>>,
    snapshot: Rc<RefCell<HashMap<String, Option<String>>>>,
}

struct State {
    turns: Vec<ChatTurn>,
    session_id: Option<String>,
    cwd: String,
    history_tool_keys: HashSet<String>,
    seen_running_tool_ids: HashSet<String>,
    latest_markers: HashMap<String, String>,
    saved_snapshots: HashMap<String, SavedSnapshot>,
    last_session_id: Option<String>,
    last_head_turn_id: Option<String>,
    session_started_at: f64,
    now_ms: f64,
    trackers: Vec<(String, TrackerShared)>,
}

pub struct FileStalenessTracker {
    id: String,
    state: Rc<RefCell<State>>,
    shared: TrackerShared,
    paths: Rc<dyn Fn() -> Vec<Option<String>>>,
}

impl FileStalenessTracker {
    pub fn stale(&self) -> bool {
        self.shared.stale.get()
    }

    pub fn mark_loaded(&self, markers_override: Option<&HashMap<String, String>>) {
        let mut state = self.state.borrow_mut();
        let source = match markers_override {
            Some(map) => map.clone(),
            None => state.latest_markers.clone(),
        };
        let mut seen: HashSet<String> = HashSet::new();
        let mut keys: Vec<String> = Vec::new();
        for path in (self.paths)() {
            let Some(path) = path else { continue; };
            if path.is_empty() {
                continue;
            }
            let key = normalizePathKey(&path);
            if seen.insert(key.clone()) {
                keys.push(key);
            }
        }
        let snapshot: HashMap<String, Option<String>> = keys
            .iter()
            .map(|key| (key.clone(), source.get(key).cloned()))
            .collect();
        *self.shared.keys.borrow_mut() = keys.clone();
        *self.shared.snapshot.borrow_mut() = snapshot.clone();
        let stale = is_stale_since(&state.latest_markers, &snapshot, &keys);
        self.shared.stale.set(stale);
        state.saved_snapshots.insert(
            self.id.clone(),
            SavedSnapshot { keys, snapshot },
        );
    }

    pub fn markLoaded(&self, markers_override: Option<&HashMap<String, String>>) {
        self.mark_loaded(markers_override);
    }
}

pub struct UseFileStaleness {
    state: Rc<RefCell<State>>,
}

impl UseFileStaleness {
    pub fn new(turns: Vec<ChatTurn>, session_id: Option<String>, cwd: String) -> Self {
        Self::new_at(turns, session_id, cwd, current_epoch_ms())
    }

    pub fn new_at(turns: Vec<ChatTurn>, session_id: Option<String>, cwd: String, now_ms: f64) -> Self {
        let last_head = turns.first().map(|turn| turn.id.clone());
        let state = Rc::new(RefCell::new(State {
            turns,
            session_id,
            cwd,
            history_tool_keys: HashSet::new(),
            seen_running_tool_ids: HashSet::new(),
            latest_markers: HashMap::new(),
            saved_snapshots: HashMap::new(),
            last_session_id: None,
            last_head_turn_id: last_head,
            session_started_at: now_ms,
            now_ms,
            trackers: Vec::new(),
        }));
        let handle = Self { state };
        {
            let mut state = handle.state.borrow_mut();
            let session = state.session_id.clone();
            let now = state.now_ms;
            state.sync_session(session, now);
            state.update_markers_from_watch();
        }
        handle
    }

    pub fn set_now_ms(&self, now_ms: f64) {
        self.state.borrow_mut().now_ms = now_ms;
    }

    pub fn markers(&self) -> HashMap<String, String> {
        self.state.borrow().latest_markers.clone()
    }

    pub fn set_session_id(&self, session_id: Option<String>) {
        let mut state = self.state.borrow_mut();
        if state.session_id == session_id {
            return;
        }
        state.session_id = session_id.clone();
        let now = state.now_ms;
        state.sync_session(session_id, now);
    }

    pub fn set_cwd(&self, cwd: String) {
        let mut state = self.state.borrow_mut();
        if state.cwd == cwd {
            return;
        }
        state.cwd = cwd;
        state.update_markers_from_watch();
    }

    pub fn set_turns(&self, turns: Vec<ChatTurn>) {
        let mut state = self.state.borrow_mut();
        state.turns = turns;
        let mut seen_running: Vec<String> = Vec::new();
        for turn in &state.turns {
            for tool_id in running_edit_tool_ids(turn) {
                seen_running.push(format!("{}:{}", turn.id, tool_id));
            }
        }
        for key in seen_running {
            state.seen_running_tool_ids.insert(key);
        }
        let head_id = state.turns.first().map(|turn| turn.id.clone());
        if head_id != state.last_head_turn_id {
            let prev_head_index = match &state.last_head_turn_id {
                Some(prev) => state.turns.iter().position(|turn| &turn.id == prev),
                None => None,
            };
            let to_mark: Vec<ChatTurn> = if let Some(index) = prev_head_index {
                if index > 0 {
                    state.turns[..index].to_vec()
                } else {
                    Vec::new()
                }
            } else if state.last_head_turn_id.is_none() && head_id.is_some() {
                state.turns.clone()
            } else {
                Vec::new()
            };
            for turn in to_mark {
                state.mark_history_tools(&turn);
            }
            state.last_head_turn_id = head_id;
        }
        state.update_markers_from_watch();
    }

    pub fn create_tracker(
        &self,
        id: &str,
        paths: Rc<dyn Fn() -> Vec<Option<String>>>,
    ) -> FileStalenessTracker {
        let mut state = self.state.borrow_mut();
        let saved = state.saved_snapshots.get(id).cloned();
        let (keys, snapshot) = match &saved {
            Some(saved) => (saved.keys.clone(), saved.snapshot.clone()),
            None => (Vec::new(), HashMap::new()),
        };
        let initial_stale = if saved.is_some() {
            is_stale_since(&state.latest_markers, &snapshot, &keys)
        } else {
            false
        };
        let shared = TrackerShared {
            stale: Rc::new(Cell::new(initial_stale)),
            keys: Rc::new(RefCell::new(keys)),
            snapshot: Rc::new(RefCell::new(snapshot)),
        };
        state.trackers.push((id.to_string(), shared.clone()));
        drop(state);
        FileStalenessTracker {
            id: id.to_string(),
            state: self.state.clone(),
            shared,
            paths,
        }
    }

    // TS spelling.
    pub fn createTracker(
        &self,
        id: &str,
        paths: Rc<dyn Fn() -> Vec<Option<String>>>,
    ) -> FileStalenessTracker {
        self.create_tracker(id, paths)
    }
}

impl State {
    fn sync_session(&mut self, session_id: Option<String>, now_ms: f64) {
        if session_id == self.last_session_id {
            return;
        }
        self.last_session_id = session_id;
        self.session_started_at = now_ms;
        self.history_tool_keys.clear();
        self.seen_running_tool_ids.clear();
        self.latest_markers.clear();
        self.saved_snapshots.clear();
        self.last_head_turn_id = self.turns.first().map(|turn| turn.id.clone());
        self.refresh_trackers_stale();
    }

    fn is_live_baseline_turn(&self, turn: &ChatTurn) -> bool {
        if !turn.endedAt.is_empty() {
            if let Some(ms) = parse_js_date_ms(&turn.endedAt) {
                if ms >= self.session_started_at {
                    return true;
                }
            }
        }
        if !turn.createdAt.is_empty() {
            if let Some(ms) = parse_js_date_ms(&turn.createdAt) {
                if ms >= self.session_started_at {
                    return true;
                }
            }
        }
        false
    }

    fn mark_history_tools(&mut self, turn: &ChatTurn) {
        if self.is_live_baseline_turn(turn) {
            return;
        }
        for tool_id in completed_edit_tool_ids(turn) {
            let key = format!("{}:{}", turn.id, tool_id);
            if self.seen_running_tool_ids.contains(&key) {
                continue;
            }
            self.history_tool_keys.insert(key);
        }
    }

    fn update_markers_from_watch(&mut self) {
        let history = self.history_tool_keys.clone();
        let is_history = |turn_id: &str, tool_id: &str| -> bool {
            history.contains(&format!("{}:{}", turn_id, tool_id))
        };
        let fresh = edited_file_markers(&self.turns, Some(&self.cwd), Some(&is_history));
        for (key, value) in fresh {
            self.latest_markers.insert(key, value);
        }
        self.refresh_trackers_stale();
    }

    fn refresh_trackers_stale(&mut self) {
        for (_, tracker) in &self.trackers {
            let stale = is_stale_since(
                &self.latest_markers,
                &tracker.snapshot.borrow(),
                &tracker.keys.borrow(),
            );
            tracker.stale.set(stale);
        }
    }
}

pub fn use_file_staleness(
    turns: Vec<ChatTurn>,
    session_id: Option<String>,
    cwd: String,
) -> UseFileStaleness {
    UseFileStaleness::new(turns, session_id, cwd)
}

pub fn useFileStaleness(
    turns: Vec<ChatTurn>,
    session_id: Option<String>,
    cwd: String,
) -> UseFileStaleness {
    use_file_staleness(turns, session_id, cwd)
}

fn key_set(paths: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for path in paths {
        if !path.is_empty() {
            let key = path.replace('\\', "/").trim_end_matches('/').to_lowercase();
            if !out.contains(&key) {
                out.push(key);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::app_core::src::client::types::ToolCall;
    use serde_json::json;

    fn tool(id: &str, name: &str, status: &str, path: &str) -> ToolCall {
        ToolCall {
            id: id.into(),
            name: name.into(),
            arg: json!({ "path": path }).to_string(),
            status: status.into(),
            ..Default::default()
        }
    }

    fn turn(id: &str, tools: Vec<ToolCall>) -> ChatTurn {
        ChatTurn {
            id: id.into(),
            role: "assistant".into(),
            tools,
            ..Default::default()
        }
    }

    fn paths_cell(paths: Vec<Option<String>>) -> Rc<dyn Fn() -> Vec<Option<String>>> {
        let cell = Rc::new(RefCell::new(paths));
        Rc::new(move || cell.borrow().clone())
    }

    #[core::prelude::v1::test]
    fn normalizes_paths_and_builds_markers_using_turns_and_cwd() {
        let turn1 = turn(
            "t1",
            vec![
                tool("1", "Edit", "ok", "src/a.ts"),
                tool("2", "write", "ok", "C:\\Repo\\B.ts"),
                tool("3", "read", "ok", "src/a.ts"),
                tool("4", "multi_edit", "running", "src/c.ts"),
            ],
        );
        let mut turn2 = turn("t2", vec![]);
        turn2.blocks = vec![json!({
            "kind": "tool",
            "tool": { "id": "6", "name": "Write", "status": "ok", "arg": "{\"file_path\":\"src/b.ts\"}" }
        })];
        let turn3 = turn("t3", vec![tool("5", "edit", "ok", "src/a.ts")]);
        assert_eq!(completed_edit_tool_ids(&turn1), vec!["1", "2"]);
        assert_eq!(running_edit_tool_ids(&turn1), vec!["4"]);
        assert_eq!(completed_edit_tool_ids(&turn2), vec!["6"]);

        let markers = edited_file_markers(&[turn1.clone(), turn2.clone(), turn3.clone()], Some("/repo/"), None);
        assert_eq!(markers.get("src/a.ts").map(String::as_str), Some("t3:1"));
        assert_eq!(markers.get("/repo/src/a.ts").map(String::as_str), Some("t3:1"));
        assert_eq!(markers.get("c:/repo/b.ts").map(String::as_str), Some("t1:1"));
        assert_eq!(markers.get("/repo/src/b.ts").map(String::as_str), Some("t2:1"));
        assert_eq!(edited_file_count(&[turn1, turn2, turn3], Some("/repo")), 3);
    }

    #[core::prelude::v1::test]
    fn edited_file_count_counts_unnamed_and_last_path_keys() {
        let mut t = turn(
            "t1",
            vec![
                tool("1", "edit", "ok", "a.ts"),
                ToolCall { id: "2".into(), name: "write".into(), status: "ok".into(), arg: "{}".into(), ..Default::default() },
                ToolCall { id: "3".into(), name: "edit".into(), status: "error".into(), arg: "{\"path\":\"z\"}".into(), ..Default::default() },
            ],
        );
        t.tools.push(tool("4", "edit", "ok", "b.ts"));
        assert_eq!(edited_file_count(&[t], Some("/repo")), 3);
    }

    #[core::prelude::v1::test]
    fn marker_tracks_layout_and_ignores_live_baseline_turns() {
        let base = turn("t1", vec![tool("1", "edit", "ok", "a.ts")]);
        let tracker = use_file_staleness(vec![base], Some("s".into()), "/repo".into());
        assert_eq!(tracker.markers().get("a.ts").map(String::as_str), Some("t1:1"));
        assert_eq!(tracker.markers().get("/repo/a.ts").map(String::as_str), Some("t1:1"));

        // New sessions start after the epoch; an edit turn created at epoch is live baseline,
        // so it is not added to history keys when head changes.
        tracker.set_now_ms(10.0);
        let live = turn("t2", vec![tool("2", "edit", "ok", "a.ts")]);
        let mut live = live;
        live.createdAt = "1970-01-01T00:00:00.000Z".into();
        tracker.set_turns(vec![live]);
        assert_eq!(tracker.markers().get("a.ts").map(String::as_str), Some("t2:1"));
    }

    #[core::prelude::v1::test]
    fn head_change_marks_new_head_completed_tools_as_history_and_retains_previous_markers() {
        let tracker = use_file_staleness(
            vec![turn("t1", vec![tool("1", "edit", "ok", "a.ts")])],
            Some("s".into()),
            "/repo".into(),
        );
        assert!(tracker.markers().contains_key("a.ts"));
        tracker.set_turns(vec![
            turn("t0", vec![tool("0", "edit", "ok", "new.ts")]),
            turn("t1", vec![tool("1", "edit", "ok", "a.ts")]),
        ]);
        // New head t0 was not seen running, so its completed tools are marked history
        // and do not contribute fresh markers. The previously observed marker remains.
        assert_eq!(tracker.markers().get("a.ts").map(String::as_str), Some("t1:1"));
        assert!(!tracker.markers().contains_key("new.ts"));

        let history = |turn_id: &str, tool_id: &str| turn_id == "t0" && tool_id == "0";
        let filtered = edited_file_markers(
            &[turn("t0", vec![tool("0", "edit", "ok", "new.ts")])],
            Some("/repo"),
            Some(&history),
        );
        assert!(filtered.is_empty());
    }

    #[core::prelude::v1::test]
    fn tool_seen_running_is_not_reclassified_as_history() {
        let tracker = use_file_staleness(
            vec![turn("t1", vec![tool("1", "edit", "running", "a.ts")])],
            Some("s".into()),
            "/repo".into(),
        );
        tracker.set_turns(vec![
            turn("t0", vec![tool("0", "edit", "ok", "new.ts")]),
            turn("t1", vec![tool("1", "edit", "ok", "a.ts")]),
        ]);
        // t1:1 was seen running, so its completed version is not history-marked;
        // meanwhile t0 completed without being seen running, so it is history-marked.
        assert_eq!(tracker.markers().get("a.ts").map(String::as_str), Some("t1:1"));
        assert!(!tracker.markers().contains_key("new.ts"));
    }

    #[core::prelude::v1::test]
    fn tracker_mark_loaded_override_and_recreate_restore_staleness() {
        let tracker = use_file_staleness(
            vec![turn("t2", vec![tool("2", "edit", "running", "a.ts")])],
            Some("s".into()),
            "/repo".into(),
        );
        let paths = paths_cell(vec![Some("a.ts".into()), Some("./a.ts".into()), Some("".into())]);
        let t = tracker.create_tracker("diff", paths);
        assert!(!t.stale());
        t.mark_loaded(None);
        assert_eq!(t.shared.keys.borrow().clone(), vec!["a.ts".to_string()]);
        assert_eq!(t.shared.snapshot.borrow().get("a.ts"), Some(&None));

        // Completion produces a marker that no longer matches the loaded snapshot.
        tracker.set_turns(vec![turn("t2", vec![tool("2", "edit", "ok", "a.ts")])]);
        assert!(t.stale());

        let mut matching = HashMap::new();
        matching.insert("a.ts".to_string(), "t2:1".to_string());
        t.mark_loaded(Some(&matching));
        assert!(!t.stale());
        assert_eq!(*t.shared.snapshot.borrow(), matching.clone().into_iter().map(|(k, v)| (k, Some(v))).collect());

        // A second edit changes the count marker, making the saved snapshot stale.
        tracker.set_turns(vec![turn("t2", vec![tool("3", "edit", "running", "a.ts"), tool("2", "edit", "ok", "a.ts")])]);
        tracker.set_turns(vec![turn("t2", vec![tool("3", "edit", "ok", "a.ts"), tool("2", "edit", "ok", "a.ts")])]);
        assert!(t.stale());
        let recreated = tracker.create_tracker("diff", paths_cell(vec![Some("a.ts".into())]));
        assert!(recreated.stale());
        recreated.mark_loaded(None);
        assert!(!recreated.stale());
    }

    #[core::prelude::v1::test]
    fn stale_restoration_and_session_switch() {
        let tracker = use_file_staleness(
            vec![turn("t2", vec![tool("2", "edit", "running", "a.ts")])],
            Some("s".into()),
            "/repo".into(),
        );
        let t = tracker.create_tracker("diff", paths_cell(vec![Some("a.ts".into())]));
        t.mark_loaded(None);
        assert!(!t.stale());
        tracker.set_turns(vec![turn("t2", vec![tool("2", "edit", "ok", "a.ts")])]);
        assert!(t.stale());

        // Session switch clears latest markers and saved snapshots.
        tracker.set_session_id(Some("s2".into()));
        assert!(tracker.markers().is_empty());
        // Snapshot recorded None while the edit was still running; with markers cleared
        // the file matches again.
        assert!(!t.stale());
        let fresh = tracker.create_tracker("diff", paths_cell(vec![Some("a.ts".into())]));
        assert!(!fresh.stale());
        // Session setter is a no-op for the same id.
        tracker.set_turns(vec![turn("x", vec![tool("9", "edit", "ok", "b.ts")])]);
        tracker.set_session_id(Some("s2".into()));
        assert!(tracker.markers().contains_key("b.ts"));
    }

    #[core::prelude::v1::test]
    fn cwd_change_updates_path_aliases() {
        let tracker = use_file_staleness(
            vec![turn("t1", vec![tool("1", "edit", "ok", "a.ts")])],
            Some("s".into()),
            "/one".into(),
        );
        assert!(tracker.markers().contains_key("/one/a.ts"));
        tracker.set_cwd("/two".into());
        assert!(tracker.markers().contains_key("/two/a.ts"));
        assert!(tracker.markers().contains_key("/one/a.ts"));
    }

    #[core::prelude::v1::test]
    fn parses_iso_dates_with_offsets_and_fraction() {
        assert_eq!(parse_js_date_ms("1970-01-01T00:00:00Z"), Some(0.0));
        assert_eq!(parse_js_date_ms("1970-01-01T00:00:01.25Z"), Some(1250.0));
        assert_eq!(parse_js_date_ms("1970-01-01T08:00:00+08:00"), Some(0.0));
        assert_eq!(parse_js_date_ms("1970-01-02"), Some(86_400_000.0));
        assert_eq!(parse_js_date_ms("not-a-date"), None);
    }
}
