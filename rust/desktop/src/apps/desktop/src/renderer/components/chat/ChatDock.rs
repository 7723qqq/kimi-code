//! Port of `apps/desktop/src/renderer/components/chat/ChatDock.vue` (1102 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::collections::HashMap;

use crate::prelude::*;
use crate::packages::app_client::src::lib::dock_pills::{
    dock_tasks_pill_priority, plan_dock_pill_collapse, DockPillCollapseInput, DockPillKey,
    DockPillMeasure, DockTaskInfo, LIVE_PILL_PRIORITY,
};
use crate::packages::app_i18n::src::i18n::{t, Locale};

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/components/chat/ChatDock.vue";
pub const TS_LINES: usize = 1102;

pub const TS_FUNCTIONS: &[&str] = &[
    "onGoalCancel",
    "openLatestPlan",
    "onPillClick",
    "loadForEdit",
    "insertQuote",
    "insertPathMention",
    "insertScreenshotAnnotation",
    "addFiles",
    "hasInsertableComposer",
    "loadAttachmentsForEdit",
    "restoreDraftEntries",
    "focus",
    "clearAfterDispatch",
    "onDocumentMouseDown",
    "onDocumentKeydown",
    "updateWorkBodyScrollState",
    "onWorkBodyScroll",
    "measurePillCollapse",
    "resetPillCollapse",
    "onDockResize",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DockPanel {
    Bash,
    Subagent,
    Todos,
    Goal,
    Plan,
}

pub fn chat_dock_el(pills: Vec<AnyElement>, body: Option<AnyElement>, th: Theme) -> Div {
    let mut bar = div().flex().flex_row().flex_wrap().items_center().gap(px(6.));
    for pill in pills {
        bar = bar.child(pill);
    }
    let mut root = div()
        .border_t(px(1.))
        .border_color(th.line)
        .bg(th.bg)
        .px(px(12.))
        .py(px(6.))
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(bar);
    if let Some(b) = body {
        root = root.child(b);
    }
    root
}

impl DockPanel {
    pub fn from_str(value: &str) -> Option<Self> {
        match value {
            "bash" => Some(Self::Bash),
            "subagent" => Some(Self::Subagent),
            "todos" => Some(Self::Todos),
            "goal" => Some(Self::Goal),
            "plan" => Some(Self::Plan),
            _ => None,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Bash => "bash",
            Self::Subagent => "subagent",
            Self::Todos => "todos",
            Self::Goal => "goal",
            Self::Plan => "plan",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub interruptArmed: bool,
    pub sessionPlans: Value,
    pub dockPanel: String,
    pub bashTasks: Vec<Value>,
    pub subagentTasks: Vec<Value>,
    pub bashRunning: f64,
    pub subagentRunning: f64,
    pub todoDoneCount: f64,
    pub hasDockWork: bool,
    pub todos: Vec<Value>,
    pub pendingQuestion: Value,
    pub questionBusyKind: String,
    pub pendingApproval: Value,
    pub approvalBusy: bool,
    pub mobile: bool,
    pub statusNote: String,
    pub sessionSubmitBlockedReason: String,
    pub sessionSubmitBlockedTooltip: String,
    pub beforeSubmit: Value,
    pub deferSubmitReset: bool,
    pub onCaptureScreenshot: Value,
    pub screenshotShortcutKeys: Vec<String>,
    pub screenshotShortcutUnavailable: bool,
    pub screenshotShortcutFailureReason: Value,
    pub onConfigureScreenshotShortcut: Value,
}

pub fn has_pending_card(props: &Props) -> bool {
    !props.pendingQuestion.is_null() || !props.pendingApproval.is_null()
}

pub fn composer_hidden(props: &Props, has_worktree_card: bool) -> bool {
    has_pending_card(props) || has_worktree_card
}

pub fn focus_composer(
    panel_expanded: bool,
    active_tab_type: &str,
    active_tab_pure_preview: bool,
) -> bool {
    panel_expanded && active_tab_type != "btw" && !active_tab_pure_preview
}

pub fn has_insertable_composer(composer_mounted: bool, props: &Props, has_worktree_card: bool) -> bool {
    composer_mounted && !composer_hidden(props, has_worktree_card)
}

pub fn raised_for_panel(any_popup_open: bool, props: &Props) -> bool {
    any_popup_open || DockPanel::from_str(&props.dockPanel).is_some()
}

pub fn goal_status_label(status: Option<&str>, locale: Locale) -> String {
    match status {
        Some("active") => t(locale, "status.goalStatusActive").to_string(),
        Some("paused") => t(locale, "status.goalStatusPaused").to_string(),
        Some("blocked") => t(locale, "status.goalStatusBlocked").to_string(),
        Some("complete") => t(locale, "status.goalStatusComplete").to_string(),
        _ => String::new(),
    }
}

pub fn goal_pill_label(status: Option<&str>, locale: Locale) -> String {
    format!("{} {}", t(locale, "status.goalLabel"), goal_status_label(status, locale))
        .trim()
        .to_string()
}

pub fn has_tool_tasks(bash_tasks: &[Value]) -> bool {
    bash_tasks
        .iter()
        .any(|task| task.get("kind").and_then(Value::as_str) == Some("tool"))
}

pub fn bash_panel_label_key(bash_tasks: &[Value]) -> &'static str {
    if has_tool_tasks(bash_tasks) {
        "tasks.dockTasks"
    } else {
        "tasks.dockBash"
    }
}

pub fn bash_pill_label(bash_tasks: &[Value], bash_running: usize, locale: Locale) -> String {
    let base = t(locale, bash_panel_label_key(bash_tasks));
    if bash_running > 0 {
        format!("{base} {bash_running} {}", t(locale, "tasks.running"))
    } else {
        base.to_string()
    }
}

pub fn subagent_pill_label(subagent_running: usize, locale: Locale) -> String {
    let base = t(locale, "tasks.dockSubagent");
    if subagent_running > 0 {
        format!("{base} {subagent_running} {}", t(locale, "tasks.running"))
    } else {
        base.to_string()
    }
}

pub fn todo_all_done(todos: &[Value], todo_done_count: usize) -> bool {
    !todos.is_empty() && todo_done_count == todos.len()
}

pub fn todos_pill_label(todos: &[Value], todo_done_count: usize, locale: Locale) -> String {
    format!(
        "{} {}/{}",
        t(locale, "tasks.todoProgressTitle"),
        todo_done_count,
        todos.len()
    )
}

pub fn latest_plan(session_plans: &Value) -> Option<Value> {
    session_plans
        .as_object()
        .and_then(|map| map.values().next_back().cloned())
}

pub fn plan_review_label(session_plans: &Value, locale: Locale) -> String {
    let state = latest_plan(session_plans)
        .and_then(|plan| plan.get("review")?.get("state")?.as_str().map(str::to_string));
    match state {
        Some(s) => t(locale, &format!("tools.plan.review.{s}")).to_string(),
        None => String::new(),
    }
}

pub fn visible_pill_keys(
    has_goal: bool,
    plan_mode: bool,
    has_latest_plan: bool,
    bash_tasks: &[Value],
    subagent_tasks: &[Value],
    todos: &[Value],
) -> Vec<DockPillKey> {
    let mut keys = Vec::new();
    if has_goal {
        keys.push(DockPillKey::Goal);
    }
    if plan_mode || has_latest_plan {
        keys.push(DockPillKey::Plan);
    }
    if !bash_tasks.is_empty() {
        keys.push(DockPillKey::Bash);
    }
    if !subagent_tasks.is_empty() {
        keys.push(DockPillKey::Subagent);
    }
    if !todos.is_empty() {
        keys.push(DockPillKey::Todos);
    }
    keys
}

pub fn tasks_pill_priority_from_values(tasks: &[Value]) -> f64 {
    let infos: Vec<DockTaskInfo<'_>> = tasks
        .iter()
        .map(|task| DockTaskInfo {
            state: task.get("state").and_then(Value::as_str).unwrap_or(""),
            completed_at: task.get("completedAt").and_then(Value::as_str),
            created_at: task.get("createdAt").and_then(Value::as_str),
        })
        .collect();
    dock_tasks_pill_priority(&infos)
}

pub fn compute_pill_priority(
    goal_status: Option<&str>,
    plan_mode: bool,
    bash_tasks: &[Value],
    subagent_tasks: &[Value],
    todos: &[Value],
) -> HashMap<DockPillKey, f64> {
    let mut map = HashMap::new();
    map.insert(
        DockPillKey::Goal,
        if goal_status == Some("active") { LIVE_PILL_PRIORITY } else { 0.0 },
    );
    map.insert(
        DockPillKey::Plan,
        if plan_mode { LIVE_PILL_PRIORITY } else { 0.0 },
    );
    map.insert(DockPillKey::Bash, tasks_pill_priority_from_values(bash_tasks));
    map.insert(DockPillKey::Subagent, tasks_pill_priority_from_values(subagent_tasks));
    map.insert(
        DockPillKey::Todos,
        if todos
            .iter()
            .any(|todo| todo.get("status").and_then(Value::as_str) == Some("in_progress"))
        {
            LIVE_PILL_PRIORITY
        } else {
            0.0
        },
    );
    map
}

pub fn panel_origin_x_px(pill_left: f64, pill_width: f64, dock_left: f64) -> String {
    format!("{}px", pill_left + pill_width / 2.0 - dock_left)
}

pub fn should_close_on_mousedown(
    has_dock_panel: bool,
    inside_work_panel: bool,
    inside_workbar_pill: bool,
) -> bool {
    has_dock_panel && !inside_work_panel && !inside_workbar_pill
}

pub struct EscapeGate<'a> {
    pub key: &'a str,
    pub repeat: bool,
    pub is_ime: bool,
    pub default_prevented: bool,
    pub inside_goal_editor: bool,
    pub inside_terminal_host: bool,
    pub any_popup_open: bool,
    pub confirm_open: bool,
    pub any_overlay_open: bool,
}

pub fn should_close_on_escape(gate: &EscapeGate<'_>) -> bool {
    gate.key == "Escape"
        && !gate.repeat
        && !gate.is_ime
        && !gate.default_prevented
        && !gate.inside_goal_editor
        && !gate.inside_terminal_host
        && !gate.any_popup_open
        && !gate.confirm_open
        && !gate.any_overlay_open
}

#[derive(Clone, Debug, Default)]
pub struct PillCollapseState {
    pub collapsed: Vec<DockPillKey>,
    pub widths: HashMap<DockPillKey, (f64, f64)>,
    pub collapsed_at: HashMap<DockPillKey, f64>,
}

impl PillCollapseState {
    pub fn reset(&mut self) {
        self.collapsed.clear();
        self.widths.clear();
        self.collapsed_at.clear();
    }

    pub fn record_width(&mut self, key: DockPillKey, offset_width: f64) {
        let entry = self.widths.entry(key).or_insert((0.0, 0.0));
        if self.collapsed.contains(&key) {
            entry.1 = offset_width;
        } else {
            entry.0 = offset_width;
        }
    }

    pub fn measure(
        &mut self,
        visible_keys: &[DockPillKey],
        priorities: &HashMap<DockPillKey, f64>,
        available_width: f64,
        gap: f64,
        dock_width: f64,
    ) -> bool {
        let pills: Vec<DockPillMeasure> = visible_keys
            .iter()
            .copied()
            .map(|key| {
                let (expanded, collapsed) = self.widths.get(&key).copied().unwrap_or((0.0, 0.0));
                DockPillMeasure {
                    key,
                    priority: priorities.get(&key).copied().unwrap_or(0.0),
                    expanded_width: expanded.max(collapsed),
                    collapsed_width: if collapsed > 0.0 { collapsed } else { expanded },
                }
            })
            .collect();
        let plan = plan_dock_pill_collapse(DockPillCollapseInput {
            pills: &pills,
            available_width,
            gap,
            collapsed: &self.collapsed,
            collapsed_at: &self.collapsed_at,
            dock_width,
            expand_margin: None,
        });
        self.collapsed_at = plan.collapsed_at;
        let changed = plan.collapsed != self.collapsed;
        self.collapsed = plan.collapsed;
        changed
    }
}


use crate::packages::app_core::src::lib::format_duration::format_duration_default;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChatDockEvent {
    ToggleDockPanel(DockPanel),
    CloseDockPanel,
    OpenFile { path: String, content: Option<String> },
    CloseComposerOverlays,
    ConfirmGoalCancel,
    LoadForEdit { value: String },
    InsertQuote { quote: String, comment: Option<String>, source: Option<String> },
    InsertPathMention { path: String, kind: String },
    InsertScreenshotAnnotation { comment: String },
    AddFiles { count: usize },
    Focus,
    ClearAfterDispatch,
}

#[derive(Clone, Debug)]
pub struct ChatDockState {
    pub props: Props,
    pub locale: Locale,
    pub goal_status: Option<String>,
    pub goal_wall_clock_ms: Option<f64>,
    pub plan_mode: bool,
    pub goal_editing: bool,
    pub worktree_card: Option<Value>,
    pub composer_mounted: bool,
    pub composer_any_popup_open: bool,
    pub composer_empty: bool,
    pub panel_expanded: bool,
    pub active_tab_type: String,
    pub active_tab_pure_preview: bool,
    pub confirm_open: bool,
    pub any_overlay_open: bool,
    pub is_ime_event: bool,
    pub default_prevented: bool,
    pub body_scrolled_up: bool,
    pub panel_origin_x: String,
    pub listeners_attached: bool,
    pub disposed: bool,
    pub pill_collapse: PillCollapseState,
    pub events: Vec<ChatDockEvent>,
}

impl Default for ChatDockState {
    fn default() -> Self {
        Self {
            props: Props::default(),
            locale: Locale::En,
            goal_status: None,
            goal_wall_clock_ms: None,
            plan_mode: false,
            goal_editing: false,
            worktree_card: None,
            composer_mounted: false,
            composer_any_popup_open: false,
            composer_empty: true,
            panel_expanded: false,
            active_tab_type: String::new(),
            active_tab_pure_preview: false,
            confirm_open: false,
            any_overlay_open: false,
            is_ime_event: false,
            default_prevented: false,
            body_scrolled_up: false,
            panel_origin_x: "50%".into(),
            listeners_attached: false,
            disposed: false,
            pill_collapse: PillCollapseState::default(),
            events: Vec::new(),
        }
    }
}

impl ChatDockState {
    pub fn pending_card(&self) -> bool {
        has_pending_card(&self.props)
    }

    pub fn composer_hidden(&self) -> bool {
        composer_hidden(&self.props, self.worktree_card.is_some())
    }

    pub fn focus_composer(&self) -> bool {
        focus_composer(
            self.panel_expanded,
            &self.active_tab_type,
            self.active_tab_pure_preview,
        )
    }

    pub fn has_insertable_composer(&self) -> bool {
        has_insertable_composer(self.composer_mounted, &self.props, self.worktree_card.is_some())
    }

    pub fn raised_for_panel(&self) -> bool {
        raised_for_panel(self.composer_any_popup_open, &self.props)
    }

    pub fn goal_status_label(&self) -> String {
        goal_status_label(self.goal_status.as_deref(), self.locale)
    }

    pub fn goal_pill_label(&self) -> String {
        goal_pill_label(self.goal_status.as_deref(), self.locale)
    }

    pub fn goal_wall_clock_label(&self) -> String {
        let ms = self.goal_wall_clock_ms.unwrap_or(0.0);
        format_duration_default(ms, self.locale.as_str())
    }

    pub fn on_goal_cancel(&mut self) -> String {
        self.events.push(ChatDockEvent::ConfirmGoalCancel);
        t(self.locale, "status.goalCancelConfirm").to_string()
    }

    pub fn todo_all_done(&self) -> bool {
        todo_all_done(&self.props.todos, self.props.todoDoneCount.max(0.0) as usize)
    }

    pub fn bash_panel_label_key(&self) -> &'static str {
        bash_panel_label_key(&self.props.bashTasks)
    }

    pub fn bash_pill(&self) -> (String, Vec<Value>) {
        let tasks = &self.props.bashTasks;
        let running = self.props.bashRunning.max(0.0) as usize;
        let label = bash_pill_label(tasks, running, self.locale);
        (label, self.task_indicators(tasks, running))
    }

    pub fn subagent_pill(&self) -> (String, Vec<Value>) {
        let tasks = &self.props.subagentTasks;
        let running = self.props.subagentRunning.max(0.0) as usize;
        let label = subagent_pill_label(running, self.locale);
        (label, self.task_indicators(tasks, running))
    }

    fn task_indicators(&self, tasks: &[Value], running: usize) -> Vec<Value> {
        let mut done = 0usize;
        let mut cancelled = 0usize;
        let mut fail = 0usize;
        for task in tasks {
            match task.get("state").and_then(Value::as_str).unwrap_or("") {
                "done" => done += 1,
                "cancelled" => cancelled += 1,
                "fail" => fail += 1,
                _ => {}
            }
        }
        let mut out = Vec::new();
        if done > 0 {
            out.push(json!({ "status": "done", "count": done }));
        }
        if cancelled > 0 {
            out.push(json!({ "status": "cancelled", "count": cancelled }));
        }
        if fail > 0 {
            out.push(json!({ "status": "fail", "count": fail }));
        }
        if running > 0 {
            out.push(json!({ "status": "run", "count": running }));
        }
        out
    }

    pub fn todos_in_progress(&self) -> usize {
        self.props
            .todos
            .iter()
            .filter(|todo| todo.get("status").and_then(Value::as_str) == Some("in_progress"))
            .count()
    }

    pub fn todos_pill(&self) -> (String, String, String) {
        let total = self.props.todos.len();
        let done = self.props.todoDoneCount.max(0.0) as usize;
        let in_progress = self.todos_in_progress();
        let pending = total.saturating_sub(done + in_progress);
        let progress = format!("{done}/{total}");
        let label = format!("{} {progress}", t(self.locale, "tasks.todoProgressTitle"));
        let status = if self.todo_all_done() {
            "done"
        } else if in_progress > 0 {
            "in_progress"
        } else {
            "pending"
        };
        (label, status.to_string(), progress)
    }

    pub fn latest_plan(&self) -> Option<Value> {
        latest_plan(&self.props.sessionPlans)
    }

    pub fn plan_review_label(&self) -> String {
        plan_review_label(&self.props.sessionPlans, self.locale)
    }

    pub fn open_latest_plan(&mut self) -> bool {
        let Some(plan) = self.latest_plan() else {
            return false;
        };
        let Some(path) = plan
            .get("path")
            .and_then(Value::as_str)
            .filter(|path| !path.is_empty())
            .map(str::to_string)
        else {
            return false;
        };
        let content = plan
            .get("plan")
            .and_then(Value::as_str)
            .filter(|content| !content.is_empty())
            .map(str::to_string);
        self.events.push(ChatDockEvent::OpenFile { path, content });
        true
    }

    pub fn on_pill_click(
        &mut self,
        panel: &str,
        pill_left: Option<f64>,
        pill_width: Option<f64>,
        dock_left: Option<f64>,
    ) -> bool {
        if self.pending_card() {
            return false;
        }
        let Some(panel) = DockPanel::from_str(panel) else {
            return false;
        };
        if let (Some(left), Some(width), Some(dock_left)) = (pill_left, pill_width, dock_left) {
            self.panel_origin_x = panel_origin_x_px(left, width, dock_left);
        }
        self.events.push(ChatDockEvent::ToggleDockPanel(panel));
        true
    }

    pub fn load_for_edit(&mut self, value: &str) -> bool {
        if !self.composer_mounted || self.composer_hidden() {
            return false;
        }
        self.events.push(ChatDockEvent::LoadForEdit { value: value.to_string() });
        true
    }

    pub fn insert_quote(&mut self, quote: &str, comment: Option<&str>, source: Option<&str>) -> bool {
        if !self.composer_mounted || self.composer_hidden() {
            return false;
        }
        self.events.push(ChatDockEvent::InsertQuote {
            quote: quote.to_string(),
            comment: comment.map(str::to_string),
            source: source.map(str::to_string),
        });
        true
    }

    pub fn insert_path_mention(&mut self, path: &str, kind: &str) -> bool {
        if !self.composer_mounted || self.composer_hidden() {
            return false;
        }
        self.events.push(ChatDockEvent::InsertPathMention {
            path: path.to_string(),
            kind: kind.to_string(),
        });
        true
    }

    pub fn insert_screenshot_annotation(&mut self, comment: &str) -> bool {
        if !self.composer_mounted || self.composer_hidden() {
            return false;
        }
        self.events.push(ChatDockEvent::InsertScreenshotAnnotation {
            comment: comment.to_string(),
        });
        true
    }

    pub fn add_files(&mut self, count: usize) -> bool {
        if !self.composer_mounted || self.composer_hidden() {
            return false;
        }
        self.events.push(ChatDockEvent::AddFiles { count });
        true
    }

    pub fn focus(&mut self) -> bool {
        if !self.composer_mounted || self.composer_hidden() {
            return false;
        }
        self.events.push(ChatDockEvent::Focus);
        true
    }

    pub fn clear_after_dispatch(&mut self) -> bool {
        if !self.composer_mounted || self.composer_hidden() {
            return false;
        }
        self.events.push(ChatDockEvent::ClearAfterDispatch);
        true
    }

    pub fn is_empty(&self) -> bool {
        if !self.composer_mounted {
            return true;
        }
        self.composer_empty
    }

    pub fn on_document_mousedown(&mut self, inside_work_panel: bool, inside_workbar_pill: bool) -> bool {
        let close = should_close_on_mousedown(
            DockPanel::from_str(&self.props.dockPanel).is_some(),
            inside_work_panel,
            inside_workbar_pill,
        );
        if close {
            self.events.push(ChatDockEvent::CloseDockPanel);
        }
        close
    }

    pub fn on_document_keydown(
        &mut self,
        key: &str,
        repeat: bool,
        inside_goal_editor: bool,
        inside_terminal_host: bool,
    ) -> bool {
        let close = should_close_on_escape(&EscapeGate {
            key,
            repeat,
            is_ime: self.is_ime_event,
            default_prevented: self.default_prevented,
            inside_goal_editor,
            inside_terminal_host,
            any_popup_open: self.composer_any_popup_open,
            confirm_open: self.confirm_open,
            any_overlay_open: self.any_overlay_open,
        });
        if close {
            self.events.push(ChatDockEvent::CloseDockPanel);
        }
        close
    }

    pub fn update_work_body_scroll_state(&mut self, scroll_top: Option<f64>) {
        self.body_scrolled_up = scroll_top.map(|top| top > 0.0).unwrap_or(false);
    }

    pub fn on_work_body_scroll(&mut self, scroll_top: f64) {
        self.body_scrolled_up = scroll_top > 0.0;
    }

    pub fn bind_dock_panel(&mut self, panel: &str) -> bool {
        let open = DockPanel::from_str(panel).is_some();
        self.listeners_attached = open;
        if !open {
            self.body_scrolled_up = false;
        }
        open
    }

    pub fn on_pending_card_change(&mut self) {
        if self.pending_card() && DockPanel::from_str(&self.props.dockPanel).is_some() {
            self.events.push(ChatDockEvent::CloseDockPanel);
        }
    }

    pub fn on_composer_hidden_change(&mut self) {
        if self.composer_hidden() {
            self.events.push(ChatDockEvent::CloseComposerOverlays);
        }
    }

    pub fn on_dock_panel_prop_change(&mut self) {
        if self.props.dockPanel != "goal" {
            self.goal_editing = false;
        }
    }

    pub fn visible_pill_keys(&self) -> Vec<DockPillKey> {
        visible_pill_keys(
            self.goal_status.is_some(),
            self.plan_mode,
            self.latest_plan().is_some(),
            &self.props.bashTasks,
            &self.props.subagentTasks,
            &self.props.todos,
        )
    }

    pub fn pill_priorities(&self) -> HashMap<DockPillKey, f64> {
        compute_pill_priority(
            self.goal_status.as_deref(),
            self.plan_mode,
            &self.props.bashTasks,
            &self.props.subagentTasks,
            &self.props.todos,
        )
    }

    pub fn measure_pill_collapse(
        &mut self,
        available_width: f64,
        gap: f64,
        dock_width: f64,
    ) -> bool {
        let keys = self.visible_pill_keys();
        let priorities = self.pill_priorities();
        self.pill_collapse
            .measure(&keys, &priorities, available_width, gap, dock_width)
    }

    pub fn reset_pill_collapse(&mut self) {
        self.pill_collapse.reset();
    }

    pub fn on_unmounted(&mut self) {
        self.disposed = true;
        self.listeners_attached = false;
    }

    pub fn load_attachments_for_edit(&self, attachments: &[Value]) -> Vec<Value> {
        attachments.to_vec()
    }

    pub fn restore_draft_entries(&self, draft: &Value) -> Vec<Value> {
        draft
            .get("entries")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    }

    pub fn on_document_mouse_down(&mut self, inside_dock: bool) -> bool {
        if inside_dock {
            return false;
        }
        true
    }

    pub fn on_dock_resize(&mut self, available_width: f64, gap: f64, dock_width: f64) -> bool {
        self.measure_pill_collapse(available_width, gap, dock_width)
    }
}

fn task_pill(title: &str, states: &[&str], running: usize) -> (usize, usize, usize, usize, String) {
    let (mut done, mut cancelled, mut fail) = (0usize, 0usize, 0usize);
    for state in states {
        match *state {
            "done" => done += 1,
            "cancelled" => cancelled += 1,
            "fail" => fail += 1,
            _ => {}
        }
    }
    let label = if running > 0 { format!("{title} ({running})") } else { title.to_string() };
    (done, cancelled, fail, running, label)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn derives_visibility_labels_and_guards() {
        let mut props = Props::default();
        assert!(!has_pending_card(&props));
        assert!(!composer_hidden(&props, false));
        assert!(composer_hidden(&props, true));
        assert!(has_insertable_composer(true, &props, false));
        assert!(!has_insertable_composer(true, &props, true));

        props.pendingQuestion = json!({ "questionId": "q1" });
        assert!(has_pending_card(&props));
        assert!(!has_insertable_composer(true, &props, false));
        assert!(focus_composer(true, "chat", false));
        assert!(!focus_composer(true, "btw", false));
        assert!(!focus_composer(true, "chat", true));

        assert_eq!(bash_panel_label_key(&[]), "tasks.dockBash");
        assert_eq!(bash_panel_label_key(&[json!({ "kind": "tool" })]), "tasks.dockTasks");
        assert!(todo_all_done(&[json!({})], 1));
        assert!(!todo_all_done(&[], 0));
        assert_eq!(panel_origin_x_px(100.0, 40.0, 20.0), "100px");

        let keys = visible_pill_keys(true, false, true, &[json!({})], &[], &[json!({})]);
        assert_eq!(keys, vec![DockPillKey::Goal, DockPillKey::Plan, DockPillKey::Bash, DockPillKey::Todos]);
        let priorities = compute_pill_priority(Some("active"), false, &[json!({ "state": "run" })], &[], &[json!({ "status": "in_progress" })]);
        assert_eq!(priorities[&DockPillKey::Goal], LIVE_PILL_PRIORITY);
        assert_eq!(priorities[&DockPillKey::Plan], 0.0);
        assert_eq!(priorities[&DockPillKey::Bash], LIVE_PILL_PRIORITY);
        assert_eq!(priorities[&DockPillKey::Todos], LIVE_PILL_PRIORITY);
    }

    #[core::prelude::v1::test]
    fn enforces_escape_and_mousedown_dismiss_gates() {
        assert!(should_close_on_mousedown(true, false, false));
        assert!(!should_close_on_mousedown(false, false, false));
        assert!(!should_close_on_mousedown(true, true, false));
        assert!(!should_close_on_mousedown(true, false, true));

        let open = EscapeGate {
            key: "Escape",
            repeat: false,
            is_ime: false,
            default_prevented: false,
            inside_goal_editor: false,
            inside_terminal_host: false,
            any_popup_open: false,
            confirm_open: false,
            any_overlay_open: false,
        };
        assert!(should_close_on_escape(&open));
        assert!(!should_close_on_escape(&EscapeGate { is_ime: true, ..EscapeGate { key: open.key, repeat: open.repeat, is_ime: false, default_prevented: false, inside_goal_editor: false, inside_terminal_host: false, any_popup_open: false, confirm_open: false, any_overlay_open: false } }));
        assert!(!should_close_on_escape(&EscapeGate { inside_terminal_host: true, ..EscapeGate { key: open.key, repeat: open.repeat, is_ime: false, default_prevented: false, inside_goal_editor: false, inside_terminal_host: false, any_popup_open: false, confirm_open: false, any_overlay_open: false } }));
    }

    #[core::prelude::v1::test]
    fn collapses_pills_when_available_width_is_tight() {
        let mut state = PillCollapseState::default();
        state.record_width(DockPillKey::Goal, 100.0);
        state.record_width(DockPillKey::Bash, 120.0);
        let mut priorities = HashMap::new();
        priorities.insert(DockPillKey::Goal, 10.0);
        priorities.insert(DockPillKey::Bash, LIVE_PILL_PRIORITY);
        let changed = state.measure(&[DockPillKey::Goal, DockPillKey::Bash], &priorities, 140.0, 8.0, 300.0);
        assert!(changed);
        assert_eq!(state.collapsed, vec![DockPillKey::Goal]);
        state.reset();
        assert!(state.collapsed.is_empty());
    }
}
