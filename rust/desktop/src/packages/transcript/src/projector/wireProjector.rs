//! Port of `packages/transcript/src/projector/wireProjector.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use crate::packages::transcript::src::history::foldPrompts::{
    create_prompt_facts_projector, PromptFactsProjector,
};
use crate::packages::transcript::src::history::groupTurns::{
    without_user_prompt_submit_hook_parts, HistoryMessage,
};
use crate::packages::transcript::src::model::prompt::TranscriptPrompt;
use crate::packages::transcript::src::ops::operation::AgentTranscriptSnapshot;
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/transcript/src/projector/wireProjector.ts";
pub const TS_LINES: usize = 399;

pub const TS_FUNCTIONS: &[&str] = &["createWireTranscriptProjector"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("WireTranscriptContext", "interface"),
    ("WireTranscriptContextReducer", "interface"),
    ("WireTranscriptProjectorOptions", "interface"),
    ("WireTranscriptProjector", "interface"),
    ("createWireTranscriptProjector", "function"),
];

pub type WireRecord = Value;

pub type ResolvePlanRevisionKey = dyn Fn(&str) -> String;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireTranscriptContext {
    pub entries: Vec<Rc<HistoryMessage>>,
    pub times: Vec<Option<f64>>,
    pub foldedLength: f64,
}

pub trait WireTranscriptContextReducer {
    fn add(&mut self, record: &WireRecord);
    fn result(&self) -> WireTranscriptContext;
}

pub trait WireMessageProjector {
    fn sync_options(&mut self, options: Option<&HistoryScanOptions>);
    fn add(&mut self, message: &HistoryMessage);
    fn result(&self) -> AgentTranscriptSnapshot;
}

pub trait WireFactsProjector {
    fn sync_base(&mut self, base: &AgentTranscriptSnapshot);
    fn add(&mut self, record: &WireRecord);
    fn result(&self, base: &AgentTranscriptSnapshot) -> AgentTranscriptSnapshot;
}

pub trait WireTranscriptHost {
    fn create_message_projector(&self) -> Box<dyn WireMessageProjector>;
    fn create_facts_projector(
        &self,
        agent_id: &str,
        resolve_plan_revision_key: Option<Arc<ResolvePlanRevisionKey>>,
    ) -> Box<dyn WireFactsProjector>;
}

#[derive(Default)]
pub struct DefaultWireTranscriptHost;

impl WireTranscriptHost for DefaultWireTranscriptHost {
    fn create_message_projector(&self) -> Box<dyn WireMessageProjector> {
        Box::new(crate::packages::transcript::src::history::groupTurns::create_history_message_projector())
    }

    fn create_facts_projector(
        &self,
        agent_id: &str,
        resolve_plan_revision_key: Option<Arc<ResolvePlanRevisionKey>>,
    ) -> Box<dyn WireFactsProjector> {
        use crate::packages::transcript::src::history::foldFacts::{
            create_wire_record_facts_projector, WireRecordFactsProjectionOptions,
        };
        Box::new(create_wire_record_facts_projector(WireRecordFactsProjectionOptions {
            agentId: Some(agent_id.to_string()),
            resolvePlanRevisionKey: resolve_plan_revision_key,
            activeWireTurnId: None,
        }))
    }
}

pub struct WireTranscriptProjectorOptions {
    pub agentId: String,
    pub create_context_reducer: Box<dyn Fn() -> Box<dyn WireTranscriptContextReducer>>,
    pub map_fact_record: Option<Box<dyn Fn(&WireRecord) -> WireRecord>>,
    pub resolve_plan_revision_key: Option<Box<ResolvePlanRevisionKey>>,
}

pub struct WireTranscriptProjector {
    agent_id: String,
    create_context_reducer: Box<dyn Fn() -> Box<dyn WireTranscriptContextReducer>>,
    host: Box<dyn WireTranscriptHost>,
    map_fact_record: Option<Box<dyn Fn(&WireRecord) -> WireRecord>>,
    resolve_plan_revision_key: Option<Arc<ResolvePlanRevisionKey>>,
    processed_records: usize,
    reducer: Box<dyn WireTranscriptContextReducer>,
    group: Box<dyn WireMessageProjector>,
    facts: Box<dyn WireFactsProjector>,
    prompts: PromptFactsProjector,
    scan: ColdScanState,
    signatures: Vec<MessageSignature>,
    projected_message_ids: HashSet<String>,
    projected_task_ids: HashSet<String>,
    cached: Option<AgentTranscriptSnapshot>,
}

pub fn create_wire_transcript_projector(
    options: WireTranscriptProjectorOptions,
    host: Box<dyn WireTranscriptHost>,
) -> WireTranscriptProjector {
    let WireTranscriptProjectorOptions {
        agentId,
        create_context_reducer,
        map_fact_record,
        resolve_plan_revision_key,
    } = options;
    let resolve_plan_revision_key: Option<Arc<ResolvePlanRevisionKey>> = resolve_plan_revision_key.map(Arc::from);
    let reducer = (create_context_reducer)();
    let group = host.create_message_projector();
    let facts = host.create_facts_projector(&agentId, resolve_plan_revision_key.clone());
    WireTranscriptProjector {
        agent_id: agentId,
        create_context_reducer,
        host,
        map_fact_record,
        resolve_plan_revision_key,
        processed_records: 0,
        reducer,
        group,
        facts,
        prompts: create_prompt_facts_projector(),
        scan: wire_empty_scan_state(),
        signatures: Vec::new(),
        projected_message_ids: HashSet::new(),
        projected_task_ids: HashSet::new(),
        cached: None,
    }
}

impl WireTranscriptProjector {
    pub fn new(options: WireTranscriptProjectorOptions) -> Self {
        create_wire_transcript_projector(options, Box::new(DefaultWireTranscriptHost))
    }

    fn reset(&mut self) {
        self.reducer = (self.create_context_reducer)();
        self.group = self.host.create_message_projector();
        self.facts = self
            .host
            .create_facts_projector(&self.agent_id, self.resolve_plan_revision_key.clone());
        self.prompts = create_prompt_facts_projector();
        self.scan = wire_empty_scan_state();
        self.signatures = Vec::new();
        self.projected_message_ids = HashSet::new();
        self.projected_task_ids = HashSet::new();
        self.processed_records = 0;
        self.cached = None;
    }

    fn tracked_message(&mut self, message: &HistoryMessage) {
        if !message.id.is_empty() {
            self.projected_message_ids.insert(message.id.clone());
        }
        if message.role != "user" {
            return;
        }
        let origin = &message.origin;
        let kind = origin.get("kind").and_then(Value::as_str);
        if kind == Some("task") || kind == Some("background_task") {
            if let Some(task_id) = origin.get("taskId").and_then(Value::as_str) {
                self.projected_task_ids.insert(task_id.to_string());
            }
        }
    }

    fn append_messages(&mut self, from: usize, entries: &[Rc<HistoryMessage>]) {
        for index in from..entries.len() {
            let message = &entries[index];
            self.group.add(message);
            self.tracked_message(message);
        }
    }

    fn map_fact(&self, record: &WireRecord) -> WireRecord {
        match &self.map_fact_record {
            Some(map) => map(record),
            None => record.clone(),
        }
    }

    fn rebuild(&mut self, records: &[WireRecord]) {
        self.reset();
        for record in records {
            wire_scan_record(&mut self.scan, record);
            self.reducer.add(record);
            self.prompts.add(record);
        }
        let context = self.reducer.result();
        if self.scan.optionsDirty {
            let options = wire_scan_options(&self.scan);
            self.group.sync_options(options.as_ref());
            self.scan.optionsDirty = false;
        }
        self.append_messages(0, &context.entries);
        self.signatures = wire_signature_list(&context.entries, &context.times);
        let base = self.group.result();
        self.facts.sync_base(&base);
        for record in records {
            let mapped = self.map_fact(record);
            self.facts.add(&mapped);
        }
        self.processed_records = records.len();
    }

    fn has_retroactive_boundary(&self, record: &WireRecord) -> bool {
        let record_type = wire_record_type(record);
        if record_type == "turn.prompt" {
            if let Some(prompt_id) = record.get("promptId").and_then(Value::as_str) {
                if self.projected_message_ids.contains(prompt_id) {
                    return true;
                }
            }
            if let Some(origin) = record.get("origin") {
                let kind = origin.get("kind").and_then(Value::as_str);
                if kind == Some("task") || kind == Some("background_task") {
                    if let Some(task_id) = origin.get("taskId").and_then(Value::as_str) {
                        if self.projected_task_ids.contains(task_id) {
                            return true;
                        }
                    }
                }
            }
        }
        if record_type == "turn.steer" {
            if let Some(message_id) = record.get("messageId").and_then(Value::as_str) {
                if self.projected_message_ids.contains(message_id) {
                    return true;
                }
            }
        }
        false
    }

    pub fn sync(&mut self, records: &[WireRecord]) {
        if self.processed_records > records.len() {
            self.rebuild(records);
            return;
        }
        let appended = &records[self.processed_records..];
        if appended.iter().any(|record| wire_record_type(record) == "context.undo")
            || appended
                .iter()
                .any(|record| self.has_retroactive_boundary(record))
        {
            self.rebuild(records);
            return;
        }
        if appended.is_empty() {
            return;
        }
        let previous_signatures = self.signatures.clone();
        for record in appended {
            wire_scan_record(&mut self.scan, record);
            self.reducer.add(record);
            self.prompts.add(record);
        }
        let context = self.reducer.result();
        if !wire_same_prefix(&previous_signatures, &context.entries, &context.times) {
            self.rebuild(records);
            return;
        }
        if self.scan.optionsDirty {
            let options = wire_scan_options(&self.scan);
            self.group.sync_options(options.as_ref());
            self.scan.optionsDirty = false;
        }
        self.append_messages(previous_signatures.len(), &context.entries);
        self.signatures = wire_signature_list(&context.entries, &context.times);
        let base = self.group.result();
        self.facts.sync_base(&base);
        for record in appended {
            let mapped = self.map_fact(record);
            self.facts.add(&mapped);
        }
        self.processed_records = records.len();
        self.cached = None;
    }

    pub fn snapshot(&mut self) -> AgentTranscriptSnapshot {
        if let Some(cached) = &self.cached {
            return cached.clone();
        }
        let base = self.group.result();
        let folded = self.facts.result(&base);
        let projected_prompts = self.prompts.result();
        let next = if projected_prompts.is_empty() {
            folded
        } else {
            AgentTranscriptSnapshot {
                prompts: merge_prompts(&base.prompts, &projected_prompts),
                ..folded
            }
        };
        self.cached = Some(next.clone());
        next
    }
}

#[derive(Clone, Debug)]
pub struct MessageSignature {
    pub source: Rc<HistoryMessage>,
    pub contentLength: usize,
    pub toolCallCount: usize,
    pub usage: Value,
    pub llmTiming: Value,
    pub time: Option<f64>,
}

impl PartialEq for MessageSignature {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.source, &other.source)
            && self.contentLength == other.contentLength
            && self.toolCallCount == other.toolCallCount
            && self.usage == other.usage
            && self.llmTiming == other.llmTiming
            && self.time == other.time
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum MatchedSteer {
    MessageId { messageId: String, promptIds: Vec<String> },
    Content { key: String, kind: String },
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AnchorFrame {
    pub taskIdsSnapshot: Option<HashSet<String>>,
    pub steerCount: usize,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ColdScanState {
    pub taskOriginTurnTaskIds: HashSet<String>,
    pub matchedSteers: Vec<MatchedSteer>,
    pub pendingSteers: HashMap<String, HashMap<String, u64>>,
    pub turnPromptIds: HashSet<String>,
    pub anchorStack: Vec<AnchorFrame>,
    pub anchorFloor: usize,
    pub sawTurnPrompt: bool,
    pub optionsDirty: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct HistoryScanOptions {
    pub taskOriginTurnTaskIds: HashSet<String>,
    pub steeredContents: Vec<(String, Vec<(String, u64)>)>,
    pub steeredByMessageId: Vec<(String, Vec<String>)>,
    pub turnPromptIds: HashSet<String>,
}

pub fn wire_empty_scan_state() -> ColdScanState {
    ColdScanState::default()
}

pub fn wire_signature_list(
    messages: &[Rc<HistoryMessage>],
    times: &[Option<f64>],
) -> Vec<MessageSignature> {
    messages
        .iter()
        .enumerate()
        .map(|(index, message)| wire_signature_of(message, times.get(index).copied().flatten()))
        .collect()
}

pub fn wire_signature_of(message: &Rc<HistoryMessage>, time: Option<f64>) -> MessageSignature {
    MessageSignature {
        source: message.clone(),
        contentLength: message.content.len(),
        toolCallCount: message.toolCalls.len(),
        usage: message.usage.clone(),
        llmTiming: message.llmTiming.clone(),
        time,
    }
}

pub fn wire_same_prefix(
    signatures: &[MessageSignature],
    messages: &[Rc<HistoryMessage>],
    times: &[Option<f64>],
) -> bool {
    if messages.len() < signatures.len() {
        return false;
    }
    for index in 0..signatures.len() {
        let signature = &signatures[index];
        let message = &messages[index];
        if !Rc::ptr_eq(&signature.source, message)
            || signature.contentLength != message.content.len()
            || signature.toolCallCount != message.toolCalls.len()
            || signature.usage != message.usage
            || signature.llmTiming != message.llmTiming
            || signature.time != times.get(index).copied().flatten()
        {
            return false;
        }
    }
    true
}

pub fn wire_scan_record(scan: &mut ColdScanState, record: &WireRecord) {
    let wire_record_type = wire_record_type(record);
    if wire_record_type == "context.undo" {
        let count = record
            .get("count")
            .and_then(Value::as_f64)
            .unwrap_or(0.0);
        let mut i = 0.0f64;
        while i < count && scan.anchorStack.len() > scan.anchorFloor {
            if let Some(popped) = scan.anchorStack.pop() {
                scan.matchedSteers.truncate(popped.steerCount);
                scan.taskOriginTurnTaskIds.clear();
                if let Some(snapshot) = popped.taskIdsSnapshot {
                    for id in snapshot {
                        scan.taskOriginTurnTaskIds.insert(id);
                    }
                }
                scan.optionsDirty = true;
            }
            i += 1.0;
        }
        return;
    }
    if wire_record_type == "context.clear" {
        let previous_floor = scan.anchorFloor;
        scan.anchorFloor = scan.anchorStack.len();
        for index in previous_floor..scan.anchorFloor {
            scan.anchorStack[index].taskIdsSnapshot = None;
        }
        return;
    }
    if wire_record_type == "context.append_message" {
        if let Some(message) = record.get("message") {
            if !message.is_null() && is_undo_anchor_message(message) {
                scan.anchorStack.push(AnchorFrame {
                    taskIdsSnapshot: Some(scan.taskOriginTurnTaskIds.clone()),
                    steerCount: scan.matchedSteers.len(),
                });
            }
            if message.get("role").and_then(Value::as_str) == Some("user") {
                let content = match message.get("content") {
                    Some(Value::Array(parts)) => without_user_prompt_submit_hook_parts(parts),
                    _ => Vec::new(),
                };
                let key = wire_json_key(&Value::Array(content));
                let steer_kind = message
                    .get("origin")
                    .and_then(|origin| origin.get("kind"))
                    .and_then(Value::as_str)
                    .unwrap_or("user")
                    .to_string();
                let remaining = scan
                    .pendingSteers
                    .get(&key)
                    .and_then(|by_kind| by_kind.get(&steer_kind))
                    .copied()
                    .unwrap_or(0);
                if remaining > 0 {
                    if let Some(by_kind) = scan.pendingSteers.get_mut(&key) {
                        by_kind.insert(steer_kind.clone(), remaining - 1);
                    }
                    scan.matchedSteers
                        .push(MatchedSteer::Content { key, kind: steer_kind });
                    scan.optionsDirty = true;
                }
            }
        }
        return;
    }
    if wire_record_type == "turn.steer" {
        if let Some(message_id) = record.get("messageId").and_then(Value::as_str) {
            if !message_id.is_empty() {
                scan.matchedSteers.push(MatchedSteer::MessageId {
                    messageId: message_id.to_string(),
                    promptIds: prompt_ids_from_steer_record(record),
                });
                scan.optionsDirty = true;
                return;
            }
        }
        if let Some(Value::Array(input)) = record.get("input") {
            let key = wire_json_key(&Value::Array(input.clone()));
            let kind = record
                .get("origin")
                .and_then(|origin| origin.get("kind"))
                .and_then(Value::as_str)
                .unwrap_or("user")
                .to_string();
            let by_kind = scan.pendingSteers.entry(key).or_default();
            *by_kind.entry(kind).or_insert(0) += 1;
        }
        return;
    }
    if wire_record_type != "turn.prompt" {
        return;
    }
    if !scan.sawTurnPrompt {
        scan.sawTurnPrompt = true;
        scan.optionsDirty = true;
    }
    if let Some(prompt_id) = record.get("promptId").and_then(Value::as_str) {
        if !scan.turnPromptIds.contains(prompt_id) {
            scan.turnPromptIds.insert(prompt_id.to_string());
            scan.optionsDirty = true;
        }
    }
    let origin = match record.get("origin") {
        Some(origin) if origin.is_object() => origin,
        _ => return,
    };
    let kind = origin.get("kind").and_then(Value::as_str);
    if kind == Some("task")
        || kind == Some("background_task")
        || kind == Some("task_notification")
    {
        if let Some(task_id) = origin.get("taskId").and_then(Value::as_str) {
            if !scan.taskOriginTurnTaskIds.contains(task_id) {
                scan.taskOriginTurnTaskIds.insert(task_id.to_string());
                scan.optionsDirty = true;
            }
        }
    }
}

pub fn wire_scan_options(scan: &ColdScanState) -> Option<HistoryScanOptions> {
    let mut steered_by_message_id: Vec<(String, Vec<String>)> = Vec::new();
    let mut steered_contents: Vec<(String, Vec<(String, u64)>)> = Vec::new();
    for steer in &scan.matchedSteers {
        match steer {
            MatchedSteer::MessageId { messageId, promptIds } => {
                wire_ordered_set(&mut steered_by_message_id, messageId, promptIds.clone());
            }
            MatchedSteer::Content { key, kind } => {
                let by_kind = wire_ordered_entry(&mut steered_contents, key);
                *wire_ordered_entry(by_kind, kind) += 1;
            }
        }
    }
    if !scan.sawTurnPrompt && steered_contents.is_empty() && steered_by_message_id.is_empty() {
        return None;
    }
    Some(HistoryScanOptions {
        taskOriginTurnTaskIds: scan.taskOriginTurnTaskIds.clone(),
        steeredContents: steered_contents,
        steeredByMessageId: steered_by_message_id,
        turnPromptIds: scan.turnPromptIds.clone(),
    })
}

pub fn prompt_ids_from_steer_record(record: &WireRecord) -> Vec<String> {
    match record.get("promptIds") {
        Some(Value::Array(ids)) => ids
            .iter()
            .filter_map(Value::as_str)
            .filter(|id| !id.is_empty())
            .map(str::to_string)
            .collect(),
        _ => Vec::new(),
    }
}

pub fn is_undo_anchor_message(message: &Value) -> bool {
    if message.get("role").and_then(Value::as_str) != Some("user") {
        return false;
    }
    let origin = message.get("origin");
    let origin_object = origin.and_then(Value::as_object);
    if origin_object
        .and_then(|origin| origin.get("inTurn"))
        .and_then(Value::as_bool)
        == Some(true)
    {
        return false;
    }
    let trigger = origin_object
        .and_then(|origin| origin.get("trigger"))
        .and_then(Value::as_str);
    match origin_object.and_then(|origin| origin.get("kind")) {
        None => true,
        Some(Value::String(kind)) if kind == "user" => true,
        Some(Value::String(kind)) => {
            (kind == "skill_activation" || kind == "plugin_command") && trigger == Some("user-slash")
        }
        Some(_) => false,
    }
}

pub fn merge_prompts(
    base: &[TranscriptPrompt],
    projected: &[TranscriptPrompt],
) -> Vec<TranscriptPrompt> {
    if base.is_empty() {
        return projected.to_vec();
    }
    let mut merged: Vec<(String, TranscriptPrompt)> = Vec::new();
    for prompt in base {
        wire_ordered_set(&mut merged, &prompt.prompt_id, prompt.clone());
    }
    for prompt in projected {
        wire_ordered_set(&mut merged, &prompt.prompt_id, prompt.clone());
    }
    merged.into_iter().map(|(_, prompt)| prompt).collect()
}

fn wire_record_type(record: &WireRecord) -> &str {
    record.get("type").and_then(Value::as_str).unwrap_or("")
}

/// `JSON.stringify(value)` for the shapes that reach the steer-content key:
/// object key order is preserved, strings are quoted with JSON escapes, arrays
/// join with commas, and numbers use the ECMAScript `Number::toString`.
pub fn wire_js_json_stringify(value: &Value) -> String {
    match value {
        Value::Null => "null".to_string(),
        Value::Bool(flag) => flag.to_string(),
        Value::Number(number) => match number.as_f64() {
            Some(number) => wire_js_number_to_string(number),
            None => number.to_string(),
        },
        Value::String(text) => wire_js_quote(text),
        Value::Array(items) => format!(
            "[{}]",
            items.iter().map(wire_js_json_stringify).collect::<Vec<_>>().join(",")
        ),
        Value::Object(map) => format!(
            "{{{}}}",
            map.iter()
                .map(|(key, item)| format!("{}:{}", wire_js_quote(key), wire_js_json_stringify(item)))
                .collect::<Vec<_>>()
                .join(",")
        ),
    }
}

fn wire_js_quote(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            ch if (ch as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", ch as u32)),
            ch => out.push(ch),
        }
    }
    out.push('"');
    out
}

/// ECMAScript `Number::toString`, as used by `JSON.stringify`: the shortest
/// round-trip digits, then the spec's fixed/exponential notation rules.
/// Non-finite numbers serialize as `null`, matching `JSON.stringify`.
pub fn wire_js_number_to_string(value: f64) -> String {
    if !value.is_finite() {
        return "null".to_string();
    }
    if value == 0.0 {
        return "0".to_string();
    }
    let negative = value < 0.0;
    let text = format!("{:?}", value.abs());
    let (mantissa, exp) = match text.split_once(|ch: char| ch == 'e' || ch == 'E') {
        Some((mantissa, exp)) => (mantissa, exp.parse::<i64>().unwrap_or(0)),
        None => (text.as_str(), 0),
    };
    let int_len = mantissa
        .split_once('.')
        .map(|(int, _)| int.len())
        .unwrap_or(mantissa.len()) as i64;
    let mut digits: String = mantissa.chars().filter(|ch| *ch != '.').collect();
    let mut n = int_len + exp;
    while digits.starts_with('0') {
        digits.remove(0);
        n -= 1;
    }
    while digits.ends_with('0') {
        digits.pop();
    }
    let k = digits.len() as i64;
    let body = if k <= n && n <= 21 {
        format!("{}{}", digits, "0".repeat((n - k) as usize))
    } else if 0 < n && n <= 21 {
        format!("{}.{}", &digits[..n as usize], &digits[n as usize..])
    } else if -6 < n && n <= 0 {
        format!("0.{}{}", "0".repeat((-n) as usize), digits)
    } else {
        let exponent = n - 1;
        let sign = if exponent >= 0 { "+" } else { "-" };
        if k == 1 {
            format!("{}e{}{}", digits, sign, exponent.abs())
        } else {
            format!("{}.{}e{}{}", &digits[..1], &digits[1..], sign, exponent.abs())
        }
    };
    if negative {
        format!("-{body}")
    } else {
        body
    }
}

fn wire_json_key(value: &Value) -> String {
    wire_js_json_stringify(value)
}

fn wire_ordered_set<T>(entries: &mut Vec<(String, T)>, key: &str, value: T) {
    if let Some(entry) = entries.iter_mut().find(|(existing, _)| existing == key) {
        entry.1 = value;
    } else {
        entries.push((key.to_string(), value));
    }
}

fn wire_ordered_entry<'a, T: Default>(entries: &'a mut Vec<(String, T)>, key: &str) -> &'a mut T {
    if let Some(index) = entries.iter().position(|(existing, _)| existing == key) {
        return &mut entries[index].1;
    }
    entries.push((key.to_string(), T::default()));
    &mut entries.last_mut().unwrap().1
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};

    use serde_json::json;

    use crate::packages::transcript::src::history::groupTurns::HistoryToolCall;
    use crate::packages::transcript::src::model::item::{TranscriptItem, TranscriptMarker};
    use crate::packages::transcript::src::model::prompt::TranscriptPromptStatus;

    #[derive(Default)]
    struct FakeReducer {
        entries: Vec<Rc<HistoryMessage>>,
        times: Vec<Option<f64>>,
    }

    impl FakeReducer {
        fn push(&mut self, message: HistoryMessage, time: Option<f64>) {
            self.entries.push(Rc::new(message));
            self.times.push(time);
        }
    }

    impl WireTranscriptContextReducer for FakeReducer {
        fn add(&mut self, record: &WireRecord) {
            match wire_record_type(record) {
                "context.append_message" => {
                    let raw = record.get("message").cloned().unwrap_or(Value::Null);
                    let time = record.get("time").and_then(Value::as_f64);
                    self.push(message_from_value(&raw), time);
                }
                "context.undo" => {
                    let count = record.get("count").and_then(Value::as_f64).unwrap_or(0.0);
                    let mut i = 0.0;
                    while i < count && !self.entries.is_empty() {
                        self.entries.pop();
                        self.times.pop();
                        i += 1.0;
                    }
                }
                "context.clear" => {
                    self.entries.clear();
                    self.times.clear();
                }
                "test.replace_first" => {
                    if let Some(first) = self.entries.first().cloned() {
                        self.entries[0] = Rc::new((*first).clone());
                    }
                }
                _ => {}
            }
        }

        fn result(&self) -> WireTranscriptContext {
            WireTranscriptContext {
                entries: self.entries.clone(),
                times: self.times.clone(),
                foldedLength: self.entries.len() as f64,
            }
        }
    }

    fn message_from_value(value: &Value) -> HistoryMessage {
        let object = value.as_object();
        let field = |key: &str| object.and_then(|object| object.get(key)).cloned().unwrap_or(Value::Null);
        let content = match object.and_then(|object| object.get("content")) {
            Some(Value::Array(parts)) => parts.clone(),
            _ => Vec::new(),
        };
        let toolCalls = match object.and_then(|object| object.get("toolCalls")) {
            Some(Value::Array(calls)) => calls
                .iter()
                .filter_map(|call| {
                    let call = call.as_object()?;
                    Some(HistoryToolCall {
                        id: call.get("id").and_then(Value::as_str).unwrap_or("").to_string(),
                        name: call.get("name").and_then(Value::as_str).unwrap_or("").to_string(),
                        arguments: call.get("arguments").cloned().unwrap_or(Value::Null),
                    })
                })
                .collect(),
            _ => Vec::new(),
        };
        let id = field("id");
        let role = field("role");
        let tool_call_id = field("toolCallId");
        let is_error = field("isError");
        HistoryMessage {
            id: id.as_str().unwrap_or("").to_string(),
            role: role.as_str().unwrap_or("").to_string(),
            content,
            toolCalls,
            toolCallId: tool_call_id.as_str().unwrap_or("").to_string(),
            isError: is_error.as_bool().unwrap_or(false),
            origin: field("origin"),
            usage: field("usage"),
            llmTiming: field("llmTiming"),
        }
    }

    #[core::prelude::v1::test]
    fn default_host_projects_message_frames_and_wire_facts() {
        use crate::packages::transcript::src::model::frame::{TextFrameRole, TranscriptFrame};
        let mut projector = WireTranscriptProjector::new(WireTranscriptProjectorOptions {
            agentId: "main".into(),
            create_context_reducer: Box::new(|| Box::new(FakeReducer::default())),
            map_fact_record: None,
            resolve_plan_revision_key: None,
        });
        let records = vec![
            json!({ "type": "context.append_message", "message": { "id": "u1", "role": "user", "content": [{ "type": "text", "text": "hello" }] } }),
            json!({ "type": "context.append_message", "message": { "id": "a1", "role": "assistant", "content": [{ "type": "text", "text": "world" }] } }),
            json!({ "type": "plan_mode.enter", "time": 1000 }),
            json!({ "type": "task.started", "info": { "taskId": "job1", "kind": "process", "status": "running", "description": "compile" } }),
        ];
        projector.sync(&records);
        let snapshot = projector.snapshot();
        let turns: Vec<_> = snapshot.items.iter().filter_map(|item| match item { TranscriptItem::Turn(turn) => Some(turn), _ => None }).collect();
        assert_eq!(turns.len(), 1);
        assert_eq!(turns[0].prompt.as_deref(), Some("hello"));
        assert!(turns[0].steps.iter().flat_map(|step| &step.frames).any(|frame| matches!(frame,
            TranscriptFrame::Text(text) if text.role == TextFrameRole::Assistant && text.text == "world")));
        assert!(snapshot.items.iter().any(|item| matches!(item, TranscriptItem::Marker(marker) if marker.marker == "plan.enter")));
        assert!(snapshot.tasks.iter().any(|task| task.task_id == "job1"));
        assert_eq!(projector.snapshot(), snapshot);
    }

    #[derive(Clone, Default)]
    struct GroupState {
        options: Rc<RefCell<Option<HistoryScanOptions>>>,
        sync_options_calls: Rc<Cell<usize>>,
        added: Rc<Cell<usize>>,
    }

    struct FakeGroup {
        state: GroupState,
        messages: Vec<HistoryMessage>,
    }

    impl WireMessageProjector for FakeGroup {
        fn sync_options(&mut self, options: Option<&HistoryScanOptions>) {
            *self.state.options.borrow_mut() = options.cloned();
            self.state.sync_options_calls.set(self.state.sync_options_calls.get() + 1);
        }

        fn add(&mut self, message: &HistoryMessage) {
            self.state.added.set(self.state.added.get() + 1);
            self.messages.push(message.clone());
        }

        fn result(&self) -> AgentTranscriptSnapshot {
            let items = self
                .messages
                .iter()
                .enumerate()
                .map(|(index, message)| {
                    TranscriptItem::Marker(TranscriptMarker {
                        kind: "marker",
                        marker_id: format!("m{}", index + 1),
                        marker: format!("{}:{}", message.role, message.content.len()),
                        payload: Some(Value::String(message.id.clone())),
                        at: None,
                    })
                })
                .collect();
            AgentTranscriptSnapshot {
                items,
                tasks: Vec::new(),
                interactions: Vec::new(),
                attachments: Vec::new(),
                prompts: Vec::new(),
                has_more_older: None,
            }
        }
    }

    #[derive(Default)]
    struct FakeFacts {
        record_types: Vec<String>,
    }

    impl WireFactsProjector for FakeFacts {
        fn sync_base(&mut self, _base: &AgentTranscriptSnapshot) {}

        fn add(&mut self, record: &WireRecord) {
            self.record_types.push(wire_record_type(record).to_string());
        }

        fn result(&self, base: &AgentTranscriptSnapshot) -> AgentTranscriptSnapshot {
            let mut next = base.clone();
            for (index, record_type) in self.record_types.iter().enumerate() {
                next.items.push(TranscriptItem::Marker(TranscriptMarker {
                    kind: "marker",
                    marker_id: format!("fact{}", index + 1),
                    marker: record_type.clone(),
                    payload: None,
                    at: None,
                }));
            }
            next
        }
    }

    #[derive(Default)]
    struct Harness {
        reducer_creations: Rc<Cell<usize>>,
        group_creations: Rc<Cell<usize>>,
        facts_creations: Rc<Cell<usize>>,
        group_state: GroupState,
        resolver_seen: Rc<Cell<bool>>,
    }

    impl Harness {
        fn projector(&self) -> WireTranscriptProjector {
            self.projector_with(None, None)
        }

        fn projector_with(
            &self,
            map_fact_record: Option<Box<dyn Fn(&WireRecord) -> WireRecord>>,
            resolve_plan_revision_key: Option<Box<ResolvePlanRevisionKey>>,
        ) -> WireTranscriptProjector {
            let reducer_creations = self.reducer_creations.clone();
            create_wire_transcript_projector(
                WireTranscriptProjectorOptions {
                    agentId: "main".to_string(),
                    create_context_reducer: Box::new(move || {
                        reducer_creations.set(reducer_creations.get() + 1);
                        Box::new(FakeReducer::default())
                    }),
                    map_fact_record: map_fact_record,
                    resolve_plan_revision_key: resolve_plan_revision_key,
                },
                Box::new(HarnessHost {
                    group_creations: self.group_creations.clone(),
                    facts_creations: self.facts_creations.clone(),
                    group_state: self.group_state.clone(),
                    resolver_seen: self.resolver_seen.clone(),
                }),
            )
        }
    }

    struct HarnessHost {
        group_creations: Rc<Cell<usize>>,
        facts_creations: Rc<Cell<usize>>,
        group_state: GroupState,
        resolver_seen: Rc<Cell<bool>>,
    }

    impl WireTranscriptHost for HarnessHost {
        fn create_message_projector(&self) -> Box<dyn WireMessageProjector> {
            self.group_creations.set(self.group_creations.get() + 1);
            Box::new(FakeGroup { state: self.group_state.clone(), messages: Vec::new() })
        }

        fn create_facts_projector(
            &self,
            _agent_id: &str,
            resolve_plan_revision_key: Option<Arc<ResolvePlanRevisionKey>>,
        ) -> Box<dyn WireFactsProjector> {
            self.facts_creations.set(self.facts_creations.get() + 1);
            if resolve_plan_revision_key.is_some() {
                self.resolver_seen.set(true);
            }
            Box::new(FakeFacts::default())
        }
    }

    fn prompt_record(prompt_id: &str, origin: Value, input: Value, time: f64) -> Value {
        json!({
            "type": "turn.prompt",
            "promptId": prompt_id,
            "origin": origin,
            "input": input,
            "time": time,
        })
    }

    fn user_message(text: &str, id: &str, origin: Value, time: f64) -> Value {
        json!({
            "type": "context.append_message",
            "message": {
                "id": id,
                "role": "user",
                "content": [{ "type": "text", "text": text }],
                "origin": origin,
            },
            "time": time,
        })
    }

    fn assistant_message(text: &str, time: f64) -> Value {
        json!({
            "type": "context.append_message",
            "message": { "role": "assistant", "content": [{ "type": "text", "text": text }] },
            "time": time,
        })
    }

    fn prompt(id: &str, status: TranscriptPromptStatus) -> TranscriptPrompt {
        TranscriptPrompt {
            prompt_id: id.to_string(),
            status,
            user_message_id: None,
            content: None,
            client_metadata: None,
            created_at: String::new(),
            finished_at: None,
            steered_at: None,
        }
    }

    #[core::prelude::v1::test]
    fn projects_prompt_facts_and_scan_options_from_the_record_stream() {
        let harness = Harness::default();
        let records = vec![
            prompt_record(
                "p1",
                json!({ "kind": "user" }),
                json!([{ "type": "text", "text": "hello" }]),
                1000.0,
            ),
            user_message("hello", "p1", json!({ "kind": "user" }), 1001.0),
            assistant_message("hi", 1002.0),
            json!({ "type": "prompt.completed", "promptId": "p1", "reason": "completed", "time": 1004 }),
        ];
        let mut projector = harness.projector();
        projector.sync(&records);
        let snapshot = projector.snapshot();
        assert_eq!(snapshot.prompts.len(), 1);
        let projected = &snapshot.prompts[0];
        assert_eq!(projected.prompt_id, "p1");
        assert_eq!(projected.status, TranscriptPromptStatus::Completed);
        assert_eq!(projected.user_message_id.as_deref(), Some("p1"));
        assert_eq!(projected.created_at, "1970-01-01T00:00:01.000Z");
        assert_eq!(projected.finished_at.as_deref(), Some("1970-01-01T00:00:01.004Z"));
        assert_eq!(projected.content, Some(json!([{ "type": "text", "text": "hello" }])));
        assert_eq!(harness.group_state.added.get(), 2);
        assert_eq!(harness.group_state.sync_options_calls.get(), 1);
        let options = harness.group_state.options.borrow();
        let options = options.as_ref().unwrap();
        assert!(options.turnPromptIds.contains("p1"));
    }

    #[core::prelude::v1::test]
    fn incremental_sync_matches_full_replay() {
        let harness = Harness::default();
        let records = vec![
            prompt_record("p1", json!({ "kind": "user" }), json!([{ "type": "text", "text": "one" }]), 1000.0),
            user_message("one", "p1", json!({ "kind": "user" }), 1001.0),
            assistant_message("reply", 1002.0),
            json!({ "type": "prompt.completed", "promptId": "p1", "reason": "completed", "time": 1003 }),
            prompt_record(
                "p2",
                json!({ "kind": "task", "taskId": "agent-x" }),
                json!([{ "type": "text", "text": "two" }]),
                2000.0,
            ),
            user_message("two", "p2", json!({ "kind": "task", "taskId": "agent-x" }), 2001.0),
            json!({ "type": "turn.steer", "input": [{ "type": "text", "text": "steer" }], "origin": { "kind": "user" }, "time": 2002 }),
            user_message("steer", "m-steer", json!({ "kind": "user" }), 2003.0),
            json!({ "type": "goal.create", "time": 2004 }),
        ];
        let mut replay = harness.projector();
        replay.sync(&records);
        let expected = replay.snapshot();

        let mut incremental = harness.projector();
        let mut end = 0;
        while end < records.len() {
            end = (end + 3).min(records.len());
            incremental.sync(&records[..end]);
        }
        incremental.sync(&records);
        assert_eq!(incremental.snapshot(), expected);
    }

    #[core::prelude::v1::test]
    fn rebuilds_on_retroactive_steer_and_prompt_boundaries() {
        let harness = Harness::default();
        let records = vec![
            prompt_record("p1", json!({ "kind": "user" }), json!([]), 1000.0),
            user_message("hello", "p1", json!({ "kind": "user" }), 1001.0),
            assistant_message("hi", 1002.0),
            user_message("steer", "m-steer", json!({ "kind": "user" }), 1003.0),
            json!({ "type": "turn.steer", "messageId": "m-steer", "promptIds": ["p2"], "time": 1004 }),
        ];
        let mut projector = harness.projector();
        projector.sync(&records[..4]);
        assert_eq!(harness.reducer_creations.get(), 1);
        projector.sync(&records);
        assert_eq!(harness.reducer_creations.get(), 2);

        let harness = Harness::default();
        let task_message = json!({
            "type": "context.append_message",
            "message": { "role": "user", "content": [], "origin": { "kind": "task", "taskId": "agent-x" } },
            "time": 1000,
        });
        let task_prompt = prompt_record(
            "p2",
            json!({ "kind": "task", "taskId": "agent-x" }),
            json!([]),
            2000.0,
        );
        let mut projector = harness.projector();
        projector.sync(&[task_message.clone()]);
        assert_eq!(harness.reducer_creations.get(), 1);
        projector.sync(&[task_message, task_prompt]);
        assert_eq!(harness.reducer_creations.get(), 2);
    }

    #[core::prelude::v1::test]
    fn rebuilds_on_undo_and_on_a_shrinking_record_stream() {
        let harness = Harness::default();
        let records = vec![
            prompt_record("p1", json!({ "kind": "user" }), json!([]), 1000.0),
            user_message("hello", "p1", json!({ "kind": "user" }), 1001.0),
            json!({ "type": "context.undo", "count": 1, "time": 1002 }),
        ];
        let mut projector = harness.projector();
        projector.sync(&records[..2]);
        assert_eq!(harness.reducer_creations.get(), 1);
        projector.sync(&records);
        assert_eq!(harness.reducer_creations.get(), 2);
        projector.sync(&records[..1]);
        assert_eq!(harness.reducer_creations.get(), 3);
    }

    #[core::prelude::v1::test]
    fn rebuilds_when_the_prefix_changes_identity() {
        let harness = Harness::default();
        let records = vec![
            user_message("hello", "p1", json!({ "kind": "user" }), 1000.0),
            json!({ "type": "test.replace_first" }),
        ];
        let mut projector = harness.projector();
        projector.sync(&records[..1]);
        assert_eq!(harness.reducer_creations.get(), 1);
        projector.sync(&records);
        assert_eq!(harness.reducer_creations.get(), 2);

        let harness = Harness::default();
        let mut stable = harness.projector();
        stable.sync(&records[..1]);
        let before = harness.reducer_creations.get();
        stable.sync(&[
            records[0].clone(),
            user_message("next", "p2", json!({ "kind": "user" }), 1001.0),
        ]);
        assert_eq!(harness.reducer_creations.get(), before);
    }

    #[core::prelude::v1::test]
    fn forwards_fact_mapping_and_plan_revision_resolver() {
        let harness = Harness::default();
        let mut projector = harness.projector_with(
            Some(Box::new(|record: &WireRecord| {
                let mut next = record.clone();
                if let Some(object) = next.as_object_mut() {
                    object.insert("type".into(), Value::String("mapped".into()));
                }
                next
            })),
            Some(Box::new(|key: &str| format!("/plans/{key}"))),
        );
        projector.sync(&[json!({ "type": "goal.create" })]);
        assert!(harness.resolver_seen.get());
        let snapshot = projector.snapshot();
        assert!(snapshot
            .items
            .iter()
            .any(|item| matches!(item, TranscriptItem::Marker(marker) if marker.marker == "mapped")));
    }

    #[core::prelude::v1::test]
    fn snapshot_cache_refreshes_after_sync() {
        let harness = Harness::default();
        let mut projector = harness.projector();
        projector.sync(&[user_message("hello", "p1", json!({ "kind": "user" }), 1000.0)]);
        let first = projector.snapshot();
        // one grouped message marker plus one facts marker
        assert_eq!(first.items.len(), 2);
        assert_eq!(projector.snapshot(), first);
        projector.sync(&[
            user_message("hello", "p1", json!({ "kind": "user" }), 1000.0),
            assistant_message("hi", 1001.0),
        ]);
        let second = projector.snapshot();
        assert_eq!(second.items.len(), 4);
    }

    #[core::prelude::v1::test]
    fn undo_removes_prompts_opened_after_the_anchor() {
        let harness = Harness::default();
        let records = vec![
            prompt_record("p1", json!({ "kind": "user" }), json!([{ "type": "text", "text": "one" }]), 1000.0),
            user_message("one", "p1", json!({ "kind": "user" }), 1001.0),
            json!({ "type": "prompt.completed", "promptId": "p1", "reason": "completed", "time": 1002 }),
            prompt_record("p2", json!({ "kind": "user" }), json!([{ "type": "text", "text": "two" }]), 2000.0),
            user_message("two", "p2", json!({ "kind": "user" }), 2001.0),
            json!({ "type": "context.undo", "count": 1, "time": 3000 }),
        ];
        let mut projector = harness.projector();
        projector.sync(&records);
        let snapshot = projector.snapshot();
        let ids: Vec<&str> = snapshot
            .prompts
            .iter()
            .map(|prompt| prompt.prompt_id.as_str())
            .collect();
        assert_eq!(ids, vec!["p1"]);
    }

    #[core::prelude::v1::test]
    fn cold_scan_tracks_pending_and_matched_steers() {
        let mut scan = wire_empty_scan_state();
        wire_scan_record(
            &mut scan,
            &json!({ "type": "turn.steer", "input": [{ "type": "text", "text": "s" }], "origin": { "kind": "user" } }),
        );
        let key = wire_json_key(&json!([{ "type": "text", "text": "s" }]));
        assert_eq!(scan.pendingSteers.get(&key).unwrap().get("user"), Some(&1u64));
        wire_scan_record(
            &mut scan,
            &json!({
                "type": "context.append_message",
                "message": { "role": "user", "content": [{ "type": "text", "text": "s" }], "origin": { "kind": "user" } },
            }),
        );
        assert_eq!(
            scan.matchedSteers,
            vec![MatchedSteer::Content { key: key.clone(), kind: "user".into() }]
        );
        assert_eq!(scan.pendingSteers.get(&key).unwrap().get("user"), Some(&0u64));
        assert!(scan.optionsDirty);
        let options = wire_scan_options(&scan).unwrap();
        assert_eq!(options.steeredContents, vec![(key, vec![("user".to_string(), 1)])]);
    }

    #[core::prelude::v1::test]
    fn cold_scan_undo_restores_anchor_snapshots_and_truncates_steers() {
        let mut scan = wire_empty_scan_state();
        wire_scan_record(&mut scan, &json!({ "type": "turn.prompt", "promptId": "p1", "origin": { "kind": "task", "taskId": "a" } }));
        wire_scan_record(&mut scan, &json!({ "type": "context.append_message", "message": { "role": "user", "origin": { "kind": "user" } } }));
        wire_scan_record(&mut scan, &json!({ "type": "turn.steer", "messageId": "m1", "promptIds": ["p2"] }));
        wire_scan_record(&mut scan, &json!({ "type": "turn.prompt", "promptId": "p2", "origin": { "kind": "task", "taskId": "b" } }));
        assert_eq!(scan.taskOriginTurnTaskIds.len(), 2);
        assert_eq!(scan.matchedSteers.len(), 1);
        wire_scan_record(&mut scan, &json!({ "type": "context.undo", "count": 1 }));
        assert!(scan.matchedSteers.is_empty());
        let mut expected = HashSet::new();
        expected.insert("a".to_string());
        assert_eq!(scan.taskOriginTurnTaskIds, expected);
        assert!(scan.optionsDirty);
    }

    #[core::prelude::v1::test]
    fn cold_scan_clear_sets_the_undo_floor() {
        let mut scan = wire_empty_scan_state();
        wire_scan_record(&mut scan, &json!({ "type": "context.append_message", "message": { "role": "user" } }));
        wire_scan_record(&mut scan, &json!({ "type": "context.clear" }));
        assert_eq!(scan.anchorFloor, 1);
        wire_scan_record(&mut scan, &json!({ "type": "context.undo", "count": 5 }));
        assert_eq!(scan.anchorStack.len(), 1);
        wire_scan_record(&mut scan, &json!({ "type": "context.append_message", "message": { "role": "user" } }));
        assert_eq!(scan.anchorStack.len(), 2);
        wire_scan_record(&mut scan, &json!({ "type": "context.undo", "count": 5 }));
        assert_eq!(scan.anchorStack.len(), 1);
    }

    #[core::prelude::v1::test]
    fn cold_scan_undo_count_uses_the_js_numeric_loop() {
        let mut scan = wire_empty_scan_state();
        for _ in 0..3 {
            wire_scan_record(&mut scan, &json!({ "type": "context.append_message", "message": { "role": "user" } }));
        }
        wire_scan_record(&mut scan, &json!({ "type": "context.undo", "count": 1.5 }));
        assert_eq!(scan.anchorStack.len(), 1);
        wire_scan_record(&mut scan, &json!({ "type": "context.undo", "count": "2" }));
        assert_eq!(scan.anchorStack.len(), 1);
        wire_scan_record(&mut scan, &json!({ "type": "context.undo", "count": -1 }));
        assert_eq!(scan.anchorStack.len(), 1);
    }

    #[core::prelude::v1::test]
    fn is_undo_anchor_message_matches_user_and_slash_origins() {
        assert!(is_undo_anchor_message(&json!({ "role": "user" })));
        assert!(is_undo_anchor_message(&json!({ "role": "user", "origin": { "kind": "user" } })));
        assert!(is_undo_anchor_message(&json!({ "role": "user", "origin": null })));
        assert!(!is_undo_anchor_message(&json!({ "role": "user", "origin": { "kind": "user", "inTurn": true } })));
        assert!(!is_undo_anchor_message(&json!({ "role": "assistant" })));
        assert!(is_undo_anchor_message(&json!({ "role": "user", "origin": { "kind": "plugin_command", "trigger": "user-slash" } })));
        assert!(!is_undo_anchor_message(&json!({ "role": "user", "origin": { "kind": "plugin_command", "trigger": "auto" } })));
        assert!(!is_undo_anchor_message(&json!({ "role": "user", "origin": { "kind": "injection" } })));
    }

    #[core::prelude::v1::test]
    fn same_prefix_detects_identity_content_and_time_changes() {
        let first = Rc::new(HistoryMessage {
            id: "m1".into(),
            role: "user".into(),
            content: vec![json!({ "type": "text", "text": "a" })],
            ..Default::default()
        });
        let signatures = wire_signature_list(&[first.clone()], &[Some(1.0)]);
        assert!(wire_same_prefix(&signatures, &[first.clone()], &[Some(1.0)]));
        assert!(!wire_same_prefix(&signatures, &[first.clone()], &[Some(2.0)]));
        assert!(!wire_same_prefix(&signatures, &[first.clone()], &[]));
        assert!(!wire_same_prefix(&signatures, &[Rc::new((*first).clone())], &[Some(1.0)]));
        let mut changed = (*first).clone();
        changed.content.push(json!({ "type": "text", "text": "b" }));
        assert!(!wire_same_prefix(&signatures, &[Rc::new(changed)], &[Some(1.0)]));
        assert!(!wire_same_prefix(&signatures, &[], &[]));
    }

    #[core::prelude::v1::test]
    fn merge_prompts_keeps_base_order_and_replaces_duplicates() {
        let base = vec![
            prompt("a", TranscriptPromptStatus::Running),
            prompt("b", TranscriptPromptStatus::Running),
        ];
        let projected = vec![
            prompt("b", TranscriptPromptStatus::Completed),
            prompt("c", TranscriptPromptStatus::Completed),
        ];
        let merged = merge_prompts(&base, &projected);
        let ids: Vec<&str> = merged.iter().map(|prompt| prompt.prompt_id.as_str()).collect();
        assert_eq!(ids, vec!["a", "b", "c"]);
        assert_eq!(merged[1].status, TranscriptPromptStatus::Completed);
        assert_eq!(merge_prompts(&[], &projected).len(), 2);
    }

    #[core::prelude::v1::test]
    fn json_keys_use_js_json_stringify() {
        assert_eq!(wire_json_key(&json!([{ "a": 1.0 }])), wire_json_key(&json!([{ "a": 1 }])));
        assert_eq!(wire_json_key(&json!([])), "[]");
        assert_eq!(wire_json_key(&json!(-0.0)), "0");
        assert_eq!(
            wire_json_key(&json!({ "b": 2, "a": [true, null, "x\n"] })),
            "{\"b\":2,\"a\":[true,null,\"x\\n\"]}"
        );
        assert_ne!(wire_json_key(&json!([1])), wire_json_key(&json!([2])));
    }

    #[core::prelude::v1::test]
    fn js_number_formatting_matches_ecmascript() {
        assert_eq!(wire_js_number_to_string(0.0), "0");
        assert_eq!(wire_js_number_to_string(-0.0), "0");
        assert_eq!(wire_js_number_to_string(1.0), "1");
        assert_eq!(wire_js_number_to_string(1.5), "1.5");
        assert_eq!(wire_js_number_to_string(-1.5), "-1.5");
        assert_eq!(wire_js_number_to_string(0.1), "0.1");
        assert_eq!(wire_js_number_to_string(100.0), "100");
        assert_eq!(wire_js_number_to_string(1e20), "100000000000000000000");
        assert_eq!(wire_js_number_to_string(1e21), "1e+21");
        assert_eq!(wire_js_number_to_string(1e-6), "0.000001");
        assert_eq!(wire_js_number_to_string(1e-7), "1e-7");
        assert_eq!(wire_js_number_to_string(1.5e-7), "1.5e-7");
        assert_eq!(wire_js_number_to_string(123456789012345680000.0), "123456789012345680000");
        assert_eq!(wire_js_number_to_string(f64::NAN), "null");
        assert_eq!(wire_js_number_to_string(f64::INFINITY), "null");
    }
}

pub fn empty_scan_state() -> ColdScanState {
    wire_empty_scan_state()
}

pub fn signature_list(
    messages: &[Rc<HistoryMessage>],
    times: &[Option<f64>],
) -> Vec<MessageSignature> {
    wire_signature_list(messages, times)
}

pub fn signature_of(message: &Rc<HistoryMessage>, time: Option<f64>) -> MessageSignature {
    wire_signature_of(message, time)
}

pub fn same_prefix(
    signatures: &[MessageSignature],
    messages: &[Rc<HistoryMessage>],
    times: &[Option<f64>],
) -> bool {
    wire_same_prefix(signatures, messages, times)
}

pub fn scan_record(scan: &mut ColdScanState, record: &WireRecord) {
    wire_scan_record(scan, record);
}

pub fn scan_options(scan: &ColdScanState) -> Option<HistoryScanOptions> {
    wire_scan_options(scan)
}
