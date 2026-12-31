//! Port of `packages/app-components/src/chat/tool-calls/SwarmTool.vue` (561 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;
use crate::packages::app_core::src::client::swarm_card_rows::{
    build_swarm_card_rows, SwarmCardRow,
};
use crate::packages::app_core::src::client::swarm_groups::{AppSubagentPhase, SwarmMember};
use crate::packages::app_core::src::client::types::ToolCall;
use crate::packages::app_core::src::lib::parse_swarm_result::{parseSwarmResult, SwarmResult};
use crate::packages::app_core::src::lib::tool_text::toolLabel;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/tool-calls/SwarmTool.vue";
pub const TS_LINES: usize = 561;

pub const TS_FUNCTIONS: &[&str] = &[
    "parseInput",
    "toggle",
    "panelTarget",
    "canExpand",
    "isRowOpen",
    "toggleRow",
    "isOperable",
    "clipHint",
    "errorDetail",
    "pausedReason",
    "rowDescription",
    "openMember",
    "updateMembersScrollState",
    "rowStatus",
    "statusLabel",
    "statusIcon",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("RowStatus", "type"),
];

pub const HINT_MAX_CHARS: usize = 400;
pub const ROW_STATUS_KEYS: &[(&str, &str)] = &[
    ("running", "tools.swarm.phaseWorking"),
    ("queued", "tools.swarm.phaseQueued"),
    ("suspended", "tools.swarm.phaseSuspended"),
    ("error", "tools.swarm.phaseFailed"),
    ("cancelled", "tools.swarm.phaseCancelled"),
    ("finished", "tools.swarm.phaseCompleted"),
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SwarmInput {
    pub description: String,
    pub itemCount: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PhaseCounts {
    pub completed: f64,
    pub working: f64,
    pub suspended: f64,
    pub queued: f64,
    pub failed: f64,
    pub cancelled: f64,
}

pub type RowStatus = String;
pub const ROW_STATUS_VALUES: &[&str] = &["running", "queued", "suspended", "error", "cancelled", "finished"];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub tool: Value,
    pub mobile: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SwarmToolData {
    pub id: String,
    pub name: String,
    pub arg: String,
    pub status: String,
    pub output: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SwarmOpenAction {
    OpenAgent(String),
    ToggleRow(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct SwarmToolState {
    pub open: bool,
    pub open_rows: Vec<String>,
    pub edge_top: bool,
    pub edge_bottom: bool,
    pub scroll_attached: bool,
}

impl Default for SwarmToolState {
    fn default() -> Self {
        Self { open: true, open_rows: Vec::new(), edge_top: false, edge_bottom: false, scroll_attached: false }
    }
}

pub fn parse_input(arg: &str) -> SwarmInput {
    if arg.is_empty() {
        return SwarmInput::default();
    }
    let Ok(Value::Object(object)) = serde_json::from_str::<Value>(arg) else {
        return SwarmInput::default();
    };
    let items_count = object
        .get("items")
        .and_then(Value::as_array)
        .map(Vec::len)
        .unwrap_or(0);
    let resume_count = object
        .get("resume_agent_ids")
        .and_then(Value::as_object)
        .map(|map| map.len())
        .unwrap_or(0);
    let item_count = items_count + resume_count;
    SwarmInput {
        description: object
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        itemCount: if item_count > 0 { item_count as f64 } else { 0.0 },
    }
}

pub fn tool_data(tool: &Value) -> SwarmToolData {
    SwarmToolData {
        id: tool.get("id").and_then(Value::as_str).unwrap_or("").to_string(),
        name: tool.get("name").and_then(Value::as_str).unwrap_or("").to_string(),
        arg: tool.get("arg").and_then(Value::as_str).unwrap_or("").to_string(),
        status: tool.get("status").and_then(Value::as_str).unwrap_or("running").to_string(),
        output: match tool.get("output") {
            Some(Value::Array(items)) => items.iter().filter_map(Value::as_str).map(str::to_string).collect(),
            Some(Value::String(text)) => vec![text.clone()],
            _ => Vec::new(),
        },
    }
}

pub fn tool_data_from_tool_call(tool: &ToolCall) -> SwarmToolData {
    SwarmToolData {
        id: tool.id.clone(),
        name: tool.name.clone(),
        arg: tool.arg.clone(),
        status: tool.status.clone(),
        output: tool.output.clone(),
    }
}

impl Props {
    pub fn data(&self) -> SwarmToolData {
        tool_data(&self.tool)
    }

    pub fn input(&self) -> SwarmInput {
        parse_input(&self.data().arg)
    }

    pub fn label(&self, translate: &dyn Fn(&str) -> String) -> String {
        let data = self.data();
        toolLabel(&|key, _| translate(key), &data.name, Some(&data.arg))
    }

    pub fn description(&self) -> String {
        self.input().description
    }

    pub fn status(&self) -> String {
        let status = self.data().status;
        if status.is_empty() { "running".to_string() } else { status }
    }

    pub fn result(&self) -> Option<SwarmResult> {
        let data = self.data();
        let output = data.output.join("\n");
        parseSwarmResult(Some(&output))
    }
}

pub fn aggregate_status(status: &str, result: Option<&SwarmResult>) -> &'static str {
    if status == "running" {
        return "running";
    }
    if status == "error" || result.is_some_and(|result| result.failed > 0) {
        return "error";
    }
    if status == "cancelled" {
        return "cancelled";
    }
    if let Some(result) = result {
        if result.aborted > 0 && result.completed == 0 && result.failed == 0 {
            return "cancelled";
        }
    }
    "ok"
}

pub fn phase_counts(rows: &[SwarmCardRow]) -> PhaseCounts {
    let mut counts = PhaseCounts::default();
    for row in rows {
        match row.phase {
            AppSubagentPhase::Completed => counts.completed += 1.0,
            AppSubagentPhase::Working => counts.working += 1.0,
            AppSubagentPhase::Suspended => counts.suspended += 1.0,
            AppSubagentPhase::Queued => counts.queued += 1.0,
            AppSubagentPhase::Failed => counts.failed += 1.0,
            AppSubagentPhase::Cancelled => counts.cancelled += 1.0,
        }
    }
    counts
}

pub fn swarm_total(rows: &[SwarmCardRow], input: &SwarmInput, result: Option<&SwarmResult>) -> f64 {
    let result_total = result.map(|result| result.total as f64).unwrap_or(0.0);
    (rows.len() as f64).max(input.itemCount).max(result_total)
}

pub fn swarm_done(counts: &PhaseCounts) -> f64 {
    counts.completed + counts.failed + counts.cancelled
}

pub fn swarm_agent_type(members: &[SwarmMember]) -> Option<String> {
    let first = members.first()?.subagent_type.as_deref()?;
    if members
        .iter()
        .all(|member| member.subagent_type.as_deref() == Some(first))
    {
        Some(first.to_string())
    } else {
        None
    }
}

pub fn swarm_model_label(
    members: &[SwarmMember],
    model_display: &dyn Fn(&str) -> Option<String>,
    subagent_effort: &dyn Fn(&str) -> Option<String>,
) -> Option<String> {
    let mut label: Option<String> = None;
    for member in members {
        let display = member.model.as_deref().and_then(model_display);
        let effort = member
            .thinking_effort
            .as_deref()
            .and_then(subagent_effort);
        let parts: Vec<String> = [display, effort]
            .into_iter()
            .flatten()
            .filter(|part| !part.is_empty())
            .collect();
        if parts.is_empty() {
            continue;
        }
        let current = parts.join(" · ");
        match &label {
            None => label = Some(current),
            Some(existing) if existing != &current => return None,
            Some(_) => {}
        }
    }
    label
}

pub fn swarm_header_meta(agent_type: Option<&str>, model_label: Option<&str>) -> String {
    [agent_type, model_label]
        .into_iter()
        .flatten()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
}

pub fn fallback_output(
    rows_count: usize,
    has_result: bool,
    status: &str,
    output: &[String],
) -> String {
    if rows_count > 0 || has_result {
        return String::new();
    }
    if status == "running" {
        return String::new();
    }
    output.join("\n").trim().to_string()
}

pub fn panel_target(row: &SwarmCardRow) -> Option<String> {
    if let Some(agent_id) = row.agent_id.as_deref().filter(|id| !id.is_empty()) {
        return Some(agent_id.to_string());
    }
    let live = matches!(row.phase, AppSubagentPhase::Queued | AppSubagentPhase::Working | AppSubagentPhase::Suspended);
    if live {
        row.task_id.as_deref().filter(|id| !id.is_empty()).map(str::to_string)
    } else {
        None
    }
}

pub fn can_expand(row: &SwarmCardRow) -> bool {
    if panel_target(row).is_some() {
        return false;
    }
    if !matches!(
        row.phase,
        AppSubagentPhase::Completed | AppSubagentPhase::Cancelled | AppSubagentPhase::Failed
    ) {
        return false;
    }
    !row.detail.is_empty()
}

pub fn is_operable(row: &SwarmCardRow) -> bool {
    panel_target(row).is_some() || can_expand(row)
}

fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}

fn utf16_slice(text: &str, start: usize, end: usize) -> &str {
    let mut offset = 0usize;
    let mut byte_start = text.len();
    let mut byte_end = text.len();
    for (byte_index, ch) in text.char_indices() {
        let units = ch.len_utf16();
        if offset >= start && byte_start == text.len() {
            byte_start = byte_index;
        }
        if offset + units >= end && byte_end == text.len() {
            byte_end = byte_index + ch.len_utf8();
        }
        offset += units;
    }
    if start == 0 {
        byte_start = 0;
    }
    if end >= offset {
        byte_end = text.len();
    }
    if byte_start > byte_end {
        return "";
    }
    &text[byte_start..byte_end]
}

pub fn clip_hint(text: &str, keep_end: bool) -> String {
    if utf16_len(text) <= HINT_MAX_CHARS {
        return text.to_string();
    }
    if keep_end {
        let len = utf16_len(text);
        let slice = utf16_slice(text, len - (HINT_MAX_CHARS - 1), len);
        format!("…{}", slice.trim_start())
    } else {
        let slice = utf16_slice(text, 0, HINT_MAX_CHARS - 1);
        format!("{}…", slice.trim_end())
    }
}

pub fn error_detail(row: &SwarmCardRow) -> String {
    let detail = row
        .detail
        .split('\n')
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    if detail.is_empty() {
        return row.activity.clone();
    }
    clip_hint(&detail, !detail.starts_with(&row.activity))
}

pub fn paused_reason(row: &SwarmCardRow) -> String {
    if row_status(row) == "suspended" {
        row.suspended_reason.as_deref().unwrap_or("").trim().to_string()
    } else {
        String::new()
    }
}

pub fn row_status(row: &SwarmCardRow) -> &'static str {
    match row.phase {
        AppSubagentPhase::Queued => "queued",
        AppSubagentPhase::Suspended => "suspended",
        AppSubagentPhase::Failed => "error",
        AppSubagentPhase::Cancelled => "cancelled",
        AppSubagentPhase::Completed => "finished",
        AppSubagentPhase::Working => "running",
    }
}

pub fn status_label(status: &str, translate: &dyn Fn(&str) -> String) -> String {
    let key = ROW_STATUS_KEYS
        .iter()
        .find(|(name, _)| *name == status)
        .map(|(_, key)| *key)
        .unwrap_or("tools.swarm.phaseWorking");
    translate(key)
}

pub fn status_icon(status: &str) -> Option<&'static str> {
    match status {
        "queued" => Some("clock"),
        "suspended" => Some("pause"),
        "error" => Some("alert-triangle"),
        "cancelled" => Some("close"),
        "finished" => Some("circle-check"),
        _ => None,
    }
}

pub fn row_description(row: &SwarmCardRow, translate: &dyn Fn(&str) -> String) -> Option<String> {
    let status = row_status(row);
    if status == "error" {
        let detail = error_detail(row);
        if !detail.is_empty() {
            return Some(detail);
        }
    }
    let paused = paused_reason(row);
    if !paused.is_empty() {
        return Some(paused);
    }
    if panel_target(row).is_some() {
        return Some(translate("tasks.openDetail"));
    }
    None
}

pub fn open_member(row: &SwarmCardRow) -> Option<SwarmOpenAction> {
    if let Some(target) = panel_target(row) {
        return Some(SwarmOpenAction::OpenAgent(target));
    }
    if can_expand(row) {
        return Some(SwarmOpenAction::ToggleRow(row.id.clone()));
    }
    None
}

impl SwarmToolState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn toggle(&mut self) {
        self.open = !self.open;
    }

    pub fn is_row_open(&self, id: &str) -> bool {
        self.open_rows.iter().any(|entry| entry == id)
    }

    pub fn toggle_row(&mut self, id: &str) {
        if self.is_row_open(id) {
            self.open_rows.retain(|entry| entry != id);
        } else {
            self.open_rows.push(id.to_string());
        }
    }

    pub fn update_members_scroll_state(
        &mut self,
        scroll_top: Option<f64>,
        scroll_height: f64,
        client_height: f64,
    ) {
        self.edge_top = scroll_top.is_some_and(|top| top > 1.0);
        self.edge_bottom = scroll_top
            .is_some_and(|top| scroll_height - client_height - top > 1.0);
    }

    pub fn attach_members_scroll(&mut self) {
        self.scroll_attached = true;
    }

    pub fn detach_members_scroll(&mut self) {
        self.scroll_attached = false;
    }

    pub fn apply_open_action(&mut self, action: &SwarmOpenAction) -> Option<String> {
        match action {
            SwarmOpenAction::OpenAgent(target) => Some(target.clone()),
            SwarmOpenAction::ToggleRow(id) => {
                self.toggle_row(id);
                None
            }
        }
    }
}

pub fn swarm_tool_el(
    tool: &ToolCall,
    open: bool,
    th: Theme,
    toggle_btn: Option<AnyElement>,
) -> Div {
    let input = parse_input(&tool.arg);
    let mut head = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.))
        .min_w_0()
        .child(div().flex_none().text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(th.text).child("Swarm"));
    if !input.description.is_empty() {
        head = head.child(div().flex_1().min_w_0().truncate().text_size(px(12.)).text_color(th.muted).child(input.description));
    }
    if input.itemCount > 0.0 {
        head = head.child(div().flex_none().text_size(px(11.)).text_color(th.faint).child(format!("{}", input.itemCount as usize)));
    }
    if let Some(btn) = toggle_btn {
        head = head.child(btn);
    }
    let mut root = div().flex().flex_col().gap(px(4.)).child(head);
    if open && !tool.output.is_empty() {
        root = root.child(super::OutputPanel::output_panel_el(&tool.output, "", th));
    }
    root
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn member(id: &str, phase: AppSubagentPhase) -> SwarmMember {
        SwarmMember {
            id: id.into(),
            agent_id: Some(format!("agent-{id}")),
            name: format!("Worker {id}"),
            subagent_type: Some("reviewer".into()),
            model: Some("k2".into()),
            thinking_effort: Some("high".into()),
            phase,
            output_lines: Some(vec!["line one".into(), "line two".into()]),
            text: None,
            suspended_reason: None,
            swarm_index: 0,
        }
    }

    #[core::prelude::v1::test]
    fn parses_swarm_input_items_and_resume_agents() {
        let input = parse_input(r#"{"description":"Audit","items":[1,2],"resume_agent_ids":{"a":true,"b":false}}"#);
        assert_eq!(input.description, "Audit");
        assert_eq!(input.itemCount, 4.0);
        let empty = parse_input("not json");
        assert_eq!(empty, SwarmInput::default());
        assert_eq!(parse_input("").itemCount, 0.0);
        let only_resume = parse_input(r#"{"resume_agent_ids":{"a":true}}"#);
        assert_eq!(only_resume.itemCount, 1.0);
    }

    #[core::prelude::v1::test]
    fn computes_aggregate_status_and_phase_counts() {
        let result = SwarmResult {
            summary: String::new(),
            completed: 0,
            failed: 0,
            aborted: 2,
            total: 2,
            subagents: vec![],
            resume_hint: None,
        };
        assert_eq!(aggregate_status("running", Some(&result)), "running");
        assert_eq!(aggregate_status("error", Some(&result)), "error");
        assert_eq!(aggregate_status("cancelled", Some(&result)), "cancelled");
        assert_eq!(aggregate_status("ok", Some(&result)), "cancelled");
        let mut failed = result.clone();
        failed.failed = 1;
        assert_eq!(aggregate_status("ok", Some(&failed)), "error");
        assert_eq!(aggregate_status("ok", None), "ok");
        let rows = vec![
            build_swarm_card_rows(vec![member("1", AppSubagentPhase::Working)], None).remove(0),
            build_swarm_card_rows(vec![member("2", AppSubagentPhase::Completed)], None).remove(0),
            build_swarm_card_rows(vec![member("3", AppSubagentPhase::Failed)], None).remove(0),
        ];
        let counts = phase_counts(&rows);
        assert_eq!(counts.working, 1.0);
        assert_eq!(counts.completed, 1.0);
        assert_eq!(counts.failed, 1.0);
        assert_eq!(swarm_done(&counts), 2.0);
        assert_eq!(swarm_total(&rows, &SwarmInput { description: String::new(), itemCount: 5.0 }, None), 5.0);
    }

    #[core::prelude::v1::test]
    fn derives_header_meta_only_when_members_agree() {
        let same = vec![member("1", AppSubagentPhase::Working), member("2", AppSubagentPhase::Working)];
        assert_eq!(swarm_agent_type(&same).as_deref(), Some("reviewer"));
        let label = swarm_model_label(&same, &|model| Some(model.to_uppercase()), &|effort| Some(effort.into()));
        assert_eq!(label.as_deref(), Some("K2 · high"));
        let mut differing = same.clone();
        differing[1].subagent_type = Some("coder".into());
        assert_eq!(swarm_agent_type(&differing), None);
        differing[1].model = Some("k3".into());
        assert_eq!(swarm_model_label(&differing, &|model| Some(model.to_uppercase()), &|_| Some("high".into())), None);
        assert_eq!(swarm_header_meta(Some("reviewer"), Some("K2 · high")), "reviewer · K2 · high");
        assert_eq!(swarm_header_meta(None, Some("K2")), "K2");
        assert_eq!(swarm_header_meta(Some("reviewer"), None), "reviewer");
    }

    #[core::prelude::v1::test]
    fn classifies_rows_and_builds_descriptions() {
        let working = build_swarm_card_rows(vec![member("1", AppSubagentPhase::Working)], None).remove(0);
        assert_eq!(row_status(&working), "running");
        assert_eq!(panel_target(&working).as_deref(), Some("agent-1"));
        assert!(!can_expand(&working));
        assert!(is_operable(&working));
        assert_eq!(
            row_description(&working, &|key| format!("T:{key}")),
            Some("T:tasks.openDetail".into())
        );

        let mut failed = working.clone();
        failed.agent_id = None;
        failed.task_id = None;
        failed.phase = AppSubagentPhase::Failed;
        failed.detail = "  boom\n  line  ".into();
        failed.activity = "boom".into();
        assert_eq!(row_status(&failed), "error");
        assert_eq!(error_detail(&failed), "boom\nline");
        assert_eq!(row_description(&failed, &|_| String::new()).as_deref(), Some("boom\nline"));
        assert!(can_expand(&failed));
        assert_eq!(status_icon("error"), Some("alert-triangle"));
        assert_eq!(status_icon("running"), None);
        assert_eq!(status_label("finished", &|key| format!("T:{key}")), "T:tools.swarm.phaseCompleted");

        let mut suspended = failed.clone();
        suspended.phase = AppSubagentPhase::Suspended;
        suspended.suspended_reason = Some(" paused ".into());
        assert_eq!(paused_reason(&suspended), "paused");
        assert_eq!(row_status(&suspended), "suspended");
        assert!(!can_expand(&suspended));
        assert_eq!(row_description(&suspended, &|_| String::new()).as_deref(), Some("paused"));
    }

    #[core::prelude::v1::test]
    fn clips_hints_from_the_requested_end() {
        let short = "abc";
        assert_eq!(clip_hint(short, false), "abc");
        let long = format!("  {}  ", "x".repeat(500));
        let clipped = clip_hint(&long, true);
        assert!(clipped.starts_with('…'));
        assert_eq!(clipped.chars().count(), 400);
        let clipped = clip_hint(&format!("{}  ", "y".repeat(500)), false);
        assert!(clipped.ends_with('…'));
        assert_eq!(clipped.chars().count(), 400);
    }

    #[core::prelude::v1::test]
    fn tracks_open_rows_scroll_edges_and_member_actions() {
        let mut state = SwarmToolState::new();
        assert!(state.open);
        state.toggle();
        assert!(!state.open);
        state.toggle();
        assert!(state.open);
        state.toggle_row("a");
        assert!(state.is_row_open("a"));
        state.toggle_row("a");
        assert!(!state.is_row_open("a"));
        state.update_members_scroll_state(Some(10.0), 300.0, 100.0);
        assert!(state.edge_top && state.edge_bottom);
        state.update_members_scroll_state(Some(0.0), 100.0, 100.0);
        assert!(!state.edge_top && !state.edge_bottom);
        let mut row = build_swarm_card_rows(vec![member("1", AppSubagentPhase::Completed)], None).remove(0);
        row.agent_id = None;
        row.task_id = None;
        let action = open_member(&row).unwrap();
        state.apply_open_action(&action);
        assert!(state.is_row_open("1"));
        assert_eq!(fallback_output(0, false, "ok", &[" a ".into(), "b ".into()]), "a \nb");
        assert_eq!(fallback_output(1, false, "ok", &["a".into()]), "");
        assert_eq!(fallback_output(0, false, "running", &["a".into()]), "");
    }

    #[core::prelude::v1::test]
    fn reads_props_from_json_tool_payload() {
        let props = Props {
            tool: json!({
                "id": "t1",
                "name": "agentswarm",
                "arg": "{\"description\":\"Run\"}",
                "status": "ok",
                "output": ["all done"]
            }),
            mobile: false,
        };
        let data = props.data();
        assert_eq!(data.id, "t1");
        assert_eq!(data.output, vec!["all done"]);
        assert_eq!(props.description(), "Run");
        assert_eq!(props.status(), "ok");
        assert!(props.result().is_none());
        assert_eq!(props.label(&|key| key.to_string()), "tools.label.swarm");
    }
}
