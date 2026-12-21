//! Port of `packages/app-components/src/chat/tool-calls/browserToolView.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::collections::HashSet;

use serde_json::{json, Map, Value};

use crate::packages::app_components::src::chat::tool_calls::browserToolPresentation::{
    browser_receipt_id_is_valid, browser_tool_data, BrowserToolContext, BrowserToolSource,
    BrowserToolShot,
};
use crate::packages::app_core::src::client::types::{ToolCall, ToolMedia};

pub const TS_SOURCE: &str = "packages/app-components/src/chat/tool-calls/browserToolView.ts";
pub const TS_LINES: usize = 572;

pub const TS_FUNCTIONS: &[&str] = &["browserToolView"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("BrowserFact", "interface"),
    ("BrowserChange", "interface"),
    ("BrowserBounds", "interface"),
    ("BrowserRestEntry", "interface"),
    ("BrowserElementRow", "interface"),
    ("BrowserTextBlock", "interface"),
    ("BrowserCandidateRow", "interface"),
    ("BrowserTabRow", "interface"),
    ("BrowserToolView", "interface"),
    ("BrowserValue", "type"),
    ("BrowserMark", "type"),
    ("BrowserTableName", "type"),
    ("BrowserSection", "type"),
    ("Segment", "type"),
    ("Cell", "type"),
    ("browserToolView", "function"),
];

#[derive(Clone, Debug, PartialEq)]
pub enum BrowserValue {
    Text(String),
    Code(String),
    Url(String),
    Keys(Vec<String>),
    Number(f64),
    Bool(bool),
    Duration(f64),
    Time(f64),
    Bytes(f64),
    Point { x: f64, y: f64 },
    Size { width: f64, height: f64 },
    Region(BrowserBounds),
    Element { r#ref: String, name: Option<String> },
}

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserFact {
    pub key: String,
    pub value: BrowserValue,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserChange {
    pub key: String,
    pub before: BrowserValue,
    pub after: BrowserValue,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BrowserBounds {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BrowserPoint {
    pub x: f64,
    pub y: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserRestEntry {
    pub source: String,
    pub path: String,
    pub value: Value,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserElementRow {
    pub r#ref: Option<String>,
    pub role: Option<String>,
    pub name: Option<String>,
    pub text: Option<String>,
    pub value: Option<String>,
    pub states: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserTextBlock {
    pub id: Option<String>,
    pub kind: Option<String>,
    pub text: String,
    pub part: Option<f64>,
    pub continued: Option<bool>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserCandidateRow {
    pub relation: String,
    pub r#ref: Option<String>,
    pub tagName: Option<String>,
    pub role: Option<String>,
    pub name: Option<String>,
    pub id: Option<String>,
    pub classes: Vec<String>,
    pub clickable: Option<bool>,
    pub disabled: Option<bool>,
    pub evidence: Option<String>,
    pub bounds: Option<BrowserBounds>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserTabRow {
    pub tabId: Option<String>,
    pub title: Option<String>,
    pub url: Option<String>,
    pub controlled: Option<bool>,
    pub visible: Option<bool>,
    pub loading: Option<bool>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrowserTableName {
    History,
    Downloads,
    DeviceProfiles,
}

impl BrowserTableName {
    pub fn as_str(&self) -> &'static str {
        match self {
            BrowserTableName::History => "history",
            BrowserTableName::Downloads => "downloads",
            BrowserTableName::DeviceProfiles => "deviceProfiles",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum BrowserMark {
    Point { x: f64, y: f64 },
    Box {
        tone: String,
        label: Option<String>,
        x: f64,
        y: f64,
        width: f64,
        height: f64,
    },
    Arrow { from: BrowserPoint, to: BrowserPoint },
}

#[derive(Clone, Debug, PartialEq)]
pub enum BrowserSection {
    Error {
        code: String,
        message: String,
        facts: Vec<BrowserFact>,
    },
    Request {
        facts: Vec<BrowserFact>,
    },
    Receipt {
        id: String,
    },
    Result {
        facts: Vec<BrowserFact>,
    },
    Shot {
        origin: String,
        media: Option<ToolMedia>,
        width: f64,
        height: f64,
        marks: Vec<BrowserMark>,
        facts: Vec<BrowserFact>,
    },
    Candidates {
        rows: Vec<BrowserCandidateRow>,
    },
    Elements {
        rows: Vec<BrowserElementRow>,
        facts: Vec<BrowserFact>,
    },
    Text {
        blocks: Vec<BrowserTextBlock>,
        facts: Vec<BrowserFact>,
    },
    Table {
        name: BrowserTableName,
        columns: Vec<String>,
        rows: Vec<Vec<Option<BrowserValue>>>,
    },
    Page {
        title: String,
        url: String,
        compared: bool,
        changes: Vec<BrowserChange>,
        facts: Vec<BrowserFact>,
    },
    Tabs {
        rows: Vec<BrowserTabRow>,
    },
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserToolView {
    pub operation: String,
    pub sections: Vec<BrowserSection>,
    pub rest: Vec<BrowserRestEntry>,
    pub result_unreadable: bool,
}

#[derive(Clone, Debug, Default)]
pub struct BrowserToolViewTool {
    pub id: Option<String>,
    pub arg: String,
    pub output: Option<Vec<String>>,
    pub result_text: Option<String>,
    pub status: Option<String>,
    pub media: Option<ToolMedia>,
}

impl BrowserToolViewTool {
    pub fn from_tool_call(tool: &ToolCall) -> Self {
        BrowserToolViewTool {
            id: if tool.id.is_empty() { None } else { Some(tool.id.clone()) },
            arg: tool.arg.clone(),
            output: Some(tool.output.clone()),
            result_text: if tool.resultText.is_empty() { None } else { Some(tool.resultText.clone()) },
            status: Some(tool.status.clone()),
            media: if tool.media.kind.is_empty()
                && tool.media.url.is_empty()
                && tool.media.path.is_empty()
                && tool.media.name.is_empty()
                && tool.media.mimeType.is_empty()
            {
                None
            } else {
                Some(tool.media.clone())
            },
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Segment {
    Key(String),
    Index(usize),
}

pub type Cell = fn(&mut Fields, &[Segment]) -> Option<BrowserValue>;

fn key(name: &str) -> Segment {
    Segment::Key(name.to_string())
}

fn index(value: usize) -> Segment {
    Segment::Index(value)
}

fn is_record(value: Option<&Value>) -> bool {
    value.is_some_and(Value::is_object)
}

fn path_label(path: &[Segment]) -> String {
    let mut out = String::new();
    for (position, part) in path.iter().enumerate() {
        match part {
            Segment::Index(value) => out.push_str(&format!("[{value}]")),
            Segment::Key(name) => {
                if position == 0 {
                    out.push_str(name);
                } else {
                    out.push('.');
                    out.push_str(name);
                }
            }
        }
    }
    out
}

fn path_key(path: &[Segment]) -> String {
    let parts: Vec<Value> = path
        .iter()
        .map(|part| match part {
            Segment::Key(name) => Value::String(name.clone()),
            Segment::Index(value) => json!(value),
        })
        .collect();
    serde_json::to_string(&Value::Array(parts)).unwrap_or_default()
}

pub struct Fields<'a> {
    root: Option<&'a Value>,
    source: &'static str,
    used: HashSet<String>,
}

impl<'a> Fields<'a> {
    pub fn new(root: Option<&'a Value>, source: &'static str) -> Self {
        Fields {
            root,
            source,
            used: HashSet::new(),
        }
    }

    pub fn peek(&self, path: &[Segment]) -> Option<&'a Value> {
        if path.is_empty() {
            return self.root;
        }
        let mut current: Option<&'a Value> = match &path[0] {
            Segment::Key(name) => self.root?.as_object()?.get(name),
            Segment::Index(_) => None,
        };
        for part in &path[1..] {
            let existing = current?;
            current = match part {
                Segment::Index(idx) => existing.as_array().and_then(|arr| arr.get(*idx)),
                Segment::Key(name) => existing.as_object().and_then(|obj| obj.get(name)),
            };
        }
        current
    }
    pub fn use_path(&mut self, path: &[Segment]) {
        self.used.insert(path_key(path));
    }

    pub fn str_path(&mut self, path: &[Segment]) -> Option<String> {
        let value = self.peek(path)?.as_str()?.to_string();
        self.use_path(path);
        Some(value)
    }

    pub fn num_path(&mut self, path: &[Segment]) -> Option<f64> {
        let value = self.peek(path)?.as_f64()?;
        if !value.is_finite() {
            return None;
        }
        self.use_path(path);
        Some(value)
    }

    pub fn bool_path(&mut self, path: &[Segment]) -> Option<bool> {
        let value = self.peek(path)?.as_bool()?;
        self.use_path(path);
        Some(value)
    }

    pub fn strings_path(&mut self, path: &[Segment]) -> Option<Vec<String>> {
        let value = self.peek(path)?;
        let array = value.as_array()?;
        let mut out = Vec::with_capacity(array.len());
        for item in array {
            out.push(item.as_str()?.to_string());
        }
        self.use_path(path);
        Some(out)
    }

    pub fn count_path(&mut self, path: &[Segment]) -> Option<usize> {
        let value = self.peek(path)?;
        let array = value.as_array()?;
        if array.is_empty() {
            self.use_path(path);
        }
        Some(array.len())
    }

    pub fn point_path(&mut self, path: &[Segment]) -> Option<BrowserPoint> {
        let mut x_path = path.to_vec();
        x_path.push(key("x"));
        let mut y_path = path.to_vec();
        y_path.push(key("y"));
        if self.peek(&x_path)?.as_f64().is_none() || self.peek(&y_path)?.as_f64().is_none() {
            return None;
        }
        let x = self.num_path(&x_path)?;
        let y = self.num_path(&y_path)?;
        Some(BrowserPoint { x, y })
    }

    pub fn size_path(&mut self, path: &[Segment]) -> Option<(f64, f64)> {
        let mut width_path = path.to_vec();
        width_path.push(key("width"));
        let mut height_path = path.to_vec();
        height_path.push(key("height"));
        if self.peek(&width_path)?.as_f64().is_none()
            || self.peek(&height_path)?.as_f64().is_none()
        {
            return None;
        }
        let width = self.num_path(&width_path)?;
        let height = self.num_path(&height_path)?;
        Some((width, height))
    }

    pub fn bounds_path(&mut self, path: &[Segment]) -> Option<BrowserBounds> {
        let keys = ["x", "y", "width", "height"];
        for field in keys {
            let mut probe = path.to_vec();
            probe.push(key(field));
            if self.peek(&probe)?.as_f64().is_none() {
                return None;
            }
        }
        let point = self.point_path(path)?;
        let (width, height) = self.size_path(path)?;
        Some(BrowserBounds {
            x: point.x,
            y: point.y,
            width,
            height,
        })
    }

    pub fn rest(&self) -> Vec<BrowserRestEntry> {
        fn walk(
            fields: &Fields<'_>,
            value: &Value,
            path: &mut Vec<Segment>,
            entries: &mut Vec<BrowserRestEntry>,
        ) {
            if fields.used.contains(&path_key(path)) {
                return;
            }
            if let Some(array) = value.as_array() {
                let has_object = array
                    .iter()
                    .any(|item| item.is_object() || item.is_array());
                if has_object {
                    for (idx, item) in array.iter().enumerate() {
                        if item.is_null() {
                            let mut child = path.clone();
                            child.push(index(idx));
                            if !fields.used.contains(&path_key(&child)) {
                                entries.push(BrowserRestEntry {
                                    source: fields.source.to_string(),
                                    path: path_label(&child),
                                    value: Value::Null,
                                });
                            }
                            continue;
                        }
                        let before = entries.len();
                        path.push(index(idx));
                        walk(fields, item, path, entries);
                        path.pop();
                    }
                    return;
                }
            }
            if let Some(object) = value.as_object() {
                if !object.is_empty() {
                    for (name, item) in object {
                        path.push(key(name));
                        walk(fields, item, path, entries);
                        path.pop();
                    }
                    return;
                }
            }
            entries.push(BrowserRestEntry {
                source: fields.source.to_string(),
                path: path_label(path),
                value: value.clone(),
            });
        }

        let mut entries = Vec::new();
        if let Some(root) = self.root.and_then(Value::as_object) {
            for (name, value) in root {
                let mut path = vec![key(name)];
                walk(self, value, &mut path, &mut entries);
            }
        }
        entries
    }
}

fn fact(facts: &mut Vec<BrowserFact>, key_name: &str, value: Option<BrowserValue>) {
    if let Some(value) = value {
        facts.push(BrowserFact {
            key: key_name.to_string(),
            value,
        });
    }
}

fn text_value(value: Option<String>) -> Option<BrowserValue> {
    value.map(BrowserValue::Text)
}
fn code_value(value: Option<String>) -> Option<BrowserValue> {
    value.map(BrowserValue::Code)
}
fn link_value(value: Option<String>) -> Option<BrowserValue> {
    value.map(BrowserValue::Url)
}
fn number_value(value: Option<f64>) -> Option<BrowserValue> {
    value.map(BrowserValue::Number)
}
fn bool_value(value: Option<bool>) -> Option<BrowserValue> {
    value.map(BrowserValue::Bool)
}
fn duration_value(value: Option<f64>) -> Option<BrowserValue> {
    value.map(BrowserValue::Duration)
}
fn time_value(value: Option<f64>) -> Option<BrowserValue> {
    value.map(BrowserValue::Time)
}
fn bytes_value(value: Option<f64>) -> Option<BrowserValue> {
    value.map(BrowserValue::Bytes)
}
fn point_value(value: Option<BrowserPoint>) -> Option<BrowserValue> {
    value.map(|p| BrowserValue::Point { x: p.x, y: p.y })
}
fn size_value(value: Option<(f64, f64)>) -> Option<BrowserValue> {
    value.map(|(width, height)| BrowserValue::Size { width, height })
}
fn region_value(value: Option<BrowserBounds>) -> Option<BrowserValue> {
    value.map(BrowserValue::Region)
}

fn request_facts(operation: &str, args: &mut Fields<'_>, context: &BrowserToolContext) -> Vec<BrowserFact> {
    let mut facts = Vec::new();
    if operation.starts_with("page.element.") {
        if let Some(reference) = args.str_path(&[key("ref")]) {
            facts.push(BrowserFact {
                key: "target".into(),
                value: BrowserValue::Element {
                    r#ref: reference,
                    name: context.element.clone(),
                },
            });
        }
    }
    fact(&mut facts, "url", link_value(args.str_path(&[key("url")])));
    fact(&mut facts, "text", text_value(args.str_path(&[key("text")])));
    fact(&mut facts, "replace", bool_value(args.bool_path(&[key("replace")])));
    if let Some(keys) = args.strings_path(&[key("keys")]) {
        facts.push(BrowserFact {
            key: "keys".into(),
            value: BrowserValue::Keys(keys),
        });
    }
    fact(&mut facts, "optionValue", text_value(args.str_path(&[key("value")])));
    fact(&mut facts, "optionLabel", text_value(args.str_path(&[key("label")])));
    fact(&mut facts, "optionIndex", number_value(args.num_path(&[key("index")])));
    fact(&mut facts, "checked", bool_value(args.bool_path(&[key("checked")])));
    fact(&mut facts, "point", point_value(args.point_path(&[])));
    fact(&mut facts, "from", point_value(args.point_path(&[key("from")])));
    fact(&mut facts, "to", point_value(args.point_path(&[key("to")])));
    fact(&mut facts, "deltaX", number_value(args.num_path(&[key("deltaX")])));
    fact(&mut facts, "deltaY", number_value(args.num_path(&[key("deltaY")])));
    fact(&mut facts, "button", code_value(args.str_path(&[key("button")])));
    fact(&mut facts, "clickCount", number_value(args.num_path(&[key("clickCount")])));
    fact(&mut facts, "radius", number_value(args.num_path(&[key("radius")])));
    fact(&mut facts, "region", region_value(args.bounds_path(&[key("region")])));
    fact(&mut facts, "loadState", code_value(args.str_path(&[key("state")])));
    fact(&mut facts, "conditionKind", code_value(args.str_path(&[key("condition"), key("kind")])));
    fact(&mut facts, "locatorRole", code_value(args.str_path(&[key("condition"), key("locator"), key("role")])));
    fact(&mut facts, "locatorName", text_value(args.str_path(&[key("condition"), key("locator"), key("name")])));
    fact(&mut facts, "locatorExact", bool_value(args.bool_path(&[key("condition"), key("locator"), key("exact")])));
    fact(&mut facts, "conditionState", code_value(args.str_path(&[key("condition"), key("state")])));
    fact(&mut facts, "conditionText", text_value(args.str_path(&[key("condition"), key("text")])));
    fact(&mut facts, "conditionValue", text_value(args.str_path(&[key("condition"), key("value")])));
    fact(&mut facts, "conditionMatch", code_value(args.str_path(&[key("condition"), key("match")])));
    fact(&mut facts, "timeout", duration_value(args.num_path(&[key("timeoutMs")])));
    fact(&mut facts, "stableFor", duration_value(args.num_path(&[key("stableForMs")])));
    let scope = args
        .str_path(&[key("scope")])
        .or_else(|| args.str_path(&[key("scope"), key("kind")]));
    fact(&mut facts, "scope", code_value(scope));
    if let Some(scope_ref) = args.str_path(&[key("scope"), key("ref")]) {
        facts.push(BrowserFact {
            key: "scopeTarget".into(),
            value: BrowserValue::Element {
                r#ref: scope_ref,
                name: None,
            },
        });
    }
    fact(&mut facts, "filterRole", code_value(args.str_path(&[key("filter"), key("role")])));
    fact(&mut facts, "filterText", text_value(args.str_path(&[key("filter"), key("text")])));
    fact(&mut facts, "cursor", code_value(args.str_path(&[key("cursor")])));
    fact(&mut facts, "deviceEnabled", bool_value(args.bool_path(&[key("device"), key("enabled")])));
    fact(&mut facts, "deviceProfile", code_value(args.str_path(&[key("device"), key("profileId")])));
    fact(&mut facts, "deviceOrientation", code_value(args.str_path(&[key("device"), key("orientation")])));
    facts
}

fn evidence_facts(fields: &mut Fields<'_>, path: &[Segment]) -> Vec<BrowserFact> {
    let mut facts = Vec::new();
    fn extended(path: &[Segment], name: &str) -> Vec<Segment> {
        let mut out = path.to_vec();
        out.push(key(name));
        out
    }
    fact(&mut facts, "evidenceKind", code_value(fields.str_path(&extended(path, "kind"))));
    fact(&mut facts, "evidenceValue", text_value(fields.str_path(&extended(path, "value"))));
    fact(&mut facts, "evidenceCount", number_value(fields.num_path(&extended(path, "count"))));
    fact(&mut facts, "evidenceScanTruncated", bool_value(fields.bool_path(&extended(path, "scanTruncated"))));
    facts
}

fn element_states(result: &mut Fields<'_>, path: &[Segment]) -> Vec<String> {
    let mut state_path = path.to_vec();
    state_path.push(key("state"));
    if let Some(packed) = result.str_path(&state_path) {
        return packed.split_whitespace().map(str::to_string).collect();
    }
    let mut states = Vec::new();
    let mut probe = |name: &str| -> Vec<Segment> {
        let mut out = path.to_vec();
        out.push(key(name));
        out
    };
    if result.bool_path(&probe("disabled")) == Some(true) {
        states.push("disabled".to_string());
    }
    if let Some(checked) = result.bool_path(&probe("checked")) {
        states.push(if checked { "checked" } else { "unchecked" }.to_string());
    }
    if result.bool_path(&probe("selected")) == Some(true) {
        states.push("selected".to_string());
    }
    if let Some(expanded) = result.bool_path(&probe("expanded")) {
        states.push(if expanded { "expanded" } else { "collapsed" }.to_string());
    }
    if result.bool_path(&probe("inViewport")) == Some(false) {
        states.push("offscreen".to_string());
    }
    states
}

fn elements_section(result: &mut Fields<'_>) -> Option<BrowserSection> {
    let count = result.count_path(&[key("elements"), key("elements")])?;
    let mut rows = Vec::new();
    for idx in 0..count {
        let mut path = vec![key("elements"), key("elements"), index(idx)];
        let reference = result.str_path(&{
            let mut p = path.clone();
            p.push(key("ref"));
            p
        });
        let role = result.str_path(&{
            let mut p = path.clone();
            p.push(key("role"));
            p
        });
        let name = result.str_path(&{
            let mut p = path.clone();
            p.push(key("name"));
            p
        });
        let text = result.str_path(&{
            let mut p = path.clone();
            p.push(key("text"));
            p
        });
        let value = result.str_path(&{
            let mut p = path.clone();
            p.push(key("value"));
            p
        });
        let states = element_states(result, &path);
        for name_key in ["text", "value", "state"] {
            let mut probe = path.clone();
            probe.push(key(name_key));
            if result.peek(&probe) == Some(&Value::Null) {
                result.use_path(&probe);
            }
        }
        rows.push(BrowserElementRow {
            r#ref: reference,
            role,
            name,
            text,
            value,
            states,
        });
    }
    let mut facts = Vec::new();
    fact(&mut facts, "scope", code_value(result.str_path(&[key("elements"), key("scope")])));
    fact(&mut facts, "total", number_value(result.num_path(&[key("elements"), key("total")])));
    fact(&mut facts, "truncated", bool_value(result.bool_path(&[key("elements"), key("truncated")])));
    fact(&mut facts, "scanTruncated", bool_value(result.bool_path(&[key("elements"), key("scanTruncated")])));
    fact(&mut facts, "nextCursor", code_value(result.str_path(&[key("elements"), key("nextCursor")])));
    Some(BrowserSection::Elements { rows, facts })
}

fn text_section(result: &mut Fields<'_>) -> Option<BrowserSection> {
    let count = result.count_path(&[key("text"), key("blocks")])?;
    let mut blocks = Vec::new();
    for idx in 0..count {
        let path = [key("text"), key("blocks"), index(idx)];
        let with = |p: &[Segment], name: &str| {
            let mut out = p.to_vec();
            out.push(key(name));
            out
        };
        let id = result.str_path(&with(&path, "id"));
        let kind = result.str_path(&with(&path, "kind"));
        let text = result.str_path(&with(&path, "text")).unwrap_or_default();
        let part = result.num_path(&with(&path, "part"));
        let continued = result.bool_path(&with(&path, "continued"));
        blocks.push(BrowserTextBlock { id, kind, text, part, continued });
    }
    let mut facts = Vec::new();
    fact(&mut facts, "scope", code_value(result.str_path(&[key("text"), key("scope")])));
    fact(&mut facts, "truncated", bool_value(result.bool_path(&[key("text"), key("truncated")])));
    fact(&mut facts, "scanTruncated", bool_value(result.bool_path(&[key("text"), key("scanTruncated")])));
    fact(&mut facts, "nextCursor", code_value(result.str_path(&[key("text"), key("nextCursor")])));
    fact(&mut facts, "capturedAt", time_value(result.num_path(&[key("text"), key("capturedAt")])));
    Some(BrowserSection::Text { blocks, facts })
}

fn candidate(result: &mut Fields<'_>, relation: &str, path: &[Segment]) -> BrowserCandidateRow {
    let with = |name: &str| {
        let mut out = path.to_vec();
        out.push(key(name));
        out
    };
    let reference = result.str_path(&with("ref"));
    let tag_name = result.str_path(&with("tagName"));
    let role = result.str_path(&with("role"));
    let name = result.str_path(&with("name"));
    let id = result.str_path(&with("id"));
    let classes = result.strings_path(&with("classes")).unwrap_or_default();
    let clickable = result.bool_path(&with("clickable"));
    let disabled = result.bool_path(&with("disabled"));
    let evidence = result.str_path(&with("evidence"));
    let bounds = result.bounds_path(&with("bounds"));
    BrowserCandidateRow {
        relation: relation.to_string(),
        r#ref: reference,
        tagName: tag_name,
        role,
        name,
        id,
        classes,
        clickable,
        disabled,
        evidence,
        bounds,
    }
}

fn candidate_rows(result: &mut Fields<'_>) -> Vec<BrowserCandidateRow> {
    let mut rows = Vec::new();
    let target_probe = [key("click"), key("target")];
    if is_record(result.peek(&target_probe)) {
        rows.push(candidate(result, "target", &target_probe));
    }
    let nearby = result.count_path(&[key("click"), key("nearby")]).unwrap_or(0);
    for idx in 0..nearby {
        rows.push(candidate(result, "nearby", &[key("click"), key("nearby"), index(idx)]));
    }
    rows
}

const PAGE_FLAGS: &[(&str, &str)] = &[
    ("loading", "loading"),
    ("canGoBack", "canGoBack"),
    ("canGoForward", "canGoForward"),
    ("active", "controlled"),
    ("visible", "visible"),
];

fn page_section(result: &mut Fields<'_>, context: &BrowserToolContext) -> Option<BrowserSection> {
    if !is_record(result.peek(&[key("tab")])) {
        return None;
    }
    let previous = context.previous_tab.as_ref().and_then(Value::as_object);
    let title = result.str_path(&[key("tab"), key("title")]).unwrap_or_default();
    if previous.is_none() {
        let mut facts = Vec::new();
        let url = result.str_path(&[key("tab"), key("url")]).unwrap_or_default();
        for (field, fact_key) in PAGE_FLAGS {
            fact(&mut facts, fact_key, bool_value(result.bool_path(&[key("tab"), key(field)])));
        }
        return Some(BrowserSection::Page {
            title,
            url,
            compared: false,
            changes: Vec::new(),
            facts,
        });
    }
    let previous = previous.unwrap();
    let mut changes = Vec::new();
    if let Some(prev_title) = previous.get("title").and_then(Value::as_str) {
        if prev_title != title {
            changes.push(BrowserChange {
                key: "pageTitle".into(),
                before: BrowserValue::Text(prev_title.to_string()),
                after: BrowserValue::Text(title.clone()),
            });
        }
    }
    let url = result.peek(&[key("tab"), key("url")]);
    if let (Some(url_str), Some(prev_url)) = (url.and_then(Value::as_str), previous.get("url").and_then(Value::as_str)) {
        if prev_url != url_str {
            result.use_path(&[key("tab"), key("url")]);
            changes.push(BrowserChange {
                key: "pageUrl".into(),
                before: BrowserValue::Url(prev_url.to_string()),
                after: BrowserValue::Url(url_str.to_string()),
            });
        }
    }
    for (field, fact_key) in PAGE_FLAGS {
        let before = previous.get(*field).and_then(Value::as_bool);
        let after = result.peek(&[key("tab"), key(field)]).and_then(Value::as_bool);
        if let (Some(before), Some(after)) = (before, after) {
            if before != after {
                result.use_path(&[key("tab"), key(field)]);
                changes.push(BrowserChange {
                    key: (*fact_key).into(),
                    before: BrowserValue::Bool(before),
                    after: BrowserValue::Bool(after),
                });
            }
        }
    }
    Some(BrowserSection::Page {
        title,
        url: String::new(),
        compared: true,
        changes,
        facts: Vec::new(),
    })
}

fn tabs_section(result: &mut Fields<'_>) -> Option<BrowserSection> {
    let count = result.count_path(&[key("browser"), key("tabs")])?;
    let mut rows = Vec::new();
    for idx in 0..count {
        let path = [key("browser"), key("tabs"), index(idx)];
        let with = |name: &str| {
            let mut out = path.to_vec();
            out.push(key(name));
            out
        };
        rows.push(BrowserTabRow {
            tabId: result.str_path(&with("tabId")),
            title: result.str_path(&with("title")),
            url: result.str_path(&with("url")),
            controlled: result.bool_path(&with("active")),
            visible: result.bool_path(&with("visible")),
            loading: result.bool_path(&with("loading")),
        });
    }
    Some(BrowserSection::Tabs { rows })
}

fn table_sections(result: &mut Fields<'_>) -> Vec<BrowserSection> {
    let mut sections = Vec::new();
    let specs: &[(BrowserTableName, &[&str])] = &[
        (BrowserTableName::History, &["title", "url", "visitedAt"]),
        (BrowserTableName::Downloads, &["filename", "state", "received", "total", "startedAt", "url", "savePath"]),
        (BrowserTableName::DeviceProfiles, &["profileId", "size", "deviceScaleFactor", "mobile", "touch", "orientation"]),
    ];
    for (table, columns) in specs {
        let name = table.as_str();
        let count = match result.count_path(&[key(name)]) {
            Some(count) => count,
            None => continue,
        };
        let mut rows: Vec<Vec<Option<BrowserValue>>> = Vec::new();
        for idx in 0..count {
            let path = [key(name), index(idx)];
            let mut row: Vec<Option<BrowserValue>> = Vec::with_capacity(columns.len());
            match table {
                BrowserTableName::History => {
                    row.push(text_value(result.str_path(&[path[0].clone(), path[1].clone(), key("title")])));
                    row.push(link_value(result.str_path(&[path[0].clone(), path[1].clone(), key("url")])));
                    row.push(time_value(result.num_path(&[path[0].clone(), path[1].clone(), key("visitedAt")])));
                }
                BrowserTableName::Downloads => {
                    let p = &path;
                    row.push(text_value(result.str_path(&[p[0].clone(), p[1].clone(), key("filename")])));
                    row.push(code_value(result.str_path(&[p[0].clone(), p[1].clone(), key("state")])));
                    row.push(bytes_value(result.num_path(&[p[0].clone(), p[1].clone(), key("receivedBytes")])));
                    row.push(bytes_value(result.num_path(&[p[0].clone(), p[1].clone(), key("totalBytes")])));
                    row.push(time_value(result.num_path(&[p[0].clone(), p[1].clone(), key("startedAt")])));
                    row.push(link_value(result.str_path(&[p[0].clone(), p[1].clone(), key("url")])));
                    row.push(code_value(result.str_path(&[p[0].clone(), p[1].clone(), key("savePath")])));
                }
                BrowserTableName::DeviceProfiles => {
                    let p = &path;
                    row.push(code_value(result.str_path(&[p[0].clone(), p[1].clone(), key("profileId")])));
                    row.push(size_value(result.size_path(&path)));
                    row.push(number_value(result.num_path(&[p[0].clone(), p[1].clone(), key("deviceScaleFactor")])));
                    row.push(bool_value(result.bool_path(&[p[0].clone(), p[1].clone(), key("mobile")])));
                    row.push(bool_value(result.bool_path(&[p[0].clone(), p[1].clone(), key("touch")])));
                    row.push(code_value(result.str_path(&[p[0].clone(), p[1].clone(), key("orientation")])));
                }
            }
            rows.push(row);
        }
        sections.push(BrowserSection::Table {
            name: *table,
            columns: columns.iter().map(|c| (*c).to_string()).collect(),
            rows,
        });
    }
    sections
}

fn snapshot_marks(
    operation: &str,
    args: &mut Fields<'_>,
    candidates: &[BrowserCandidateRow],
) -> Vec<BrowserMark> {
    let mut marks = Vec::new();
    let at = args.point_path(&[]);
    if operation == "page.visual.crop" {
        if let Some(bounds) = args.bounds_path(&[key("region")]) {
            marks.push(BrowserMark::Box {
                tone: "primary".into(),
                label: None,
                x: bounds.x,
                y: bounds.y,
                width: bounds.width,
                height: bounds.height,
            });
        }
    } else if operation == "page.visual.drag" {
        let from = args.point_path(&[key("from")]);
        let to = args.point_path(&[key("to")]);
        if let (Some(from), Some(to)) = (from, to) {
            marks.push(BrowserMark::Arrow { from, to });
        }
    } else if operation == "page.visual.scroll" {
        let delta_x = args.num_path(&[key("deltaX")]).unwrap_or(0.0);
        let delta_y = args.num_path(&[key("deltaY")]).unwrap_or(0.0);
        if let Some(at) = at {
            if delta_x != 0.0 || delta_y != 0.0 {
                marks.push(BrowserMark::Arrow {
                    from: at,
                    to: BrowserPoint {
                        x: at.x + delta_x,
                        y: at.y + delta_y,
                    },
                });
            } else {
                marks.push(BrowserMark::Point { x: at.x, y: at.y });
            }
        }
    } else {
        for relation in ["nearby", "target"] {
            for row in candidates {
                if row.relation == relation {
                    if let Some(bounds) = row.bounds {
                        marks.push(BrowserMark::Box {
                            tone: if relation == "target" { "primary" } else { "secondary" }.into(),
                            label: row.r#ref.clone(),
                            x: bounds.x,
                            y: bounds.y,
                            width: bounds.width,
                            height: bounds.height,
                        });
                    }
                }
            }
        }
        if let Some(at) = at {
            marks.push(BrowserMark::Point { x: at.x, y: at.y });
        }
    }
    marks
}

fn media_from_value(value: Option<&Value>) -> Option<ToolMedia> {
    let object = value?.as_object()?;
    let get_str = |name: &str| object.get(name).and_then(Value::as_str).unwrap_or("").to_string();
    Some(ToolMedia {
        kind: get_str("kind"),
        url: get_str("url"),
        path: get_str("path"),
        name: get_str("name"),
        mimeType: get_str("mimeType"),
        bytes: object.get("bytes").and_then(Value::as_f64).unwrap_or(0.0),
        dimensions: get_str("dimensions"),
        fileId: get_str("fileId"),
        sessionId: get_str("sessionId"),
    })
}

fn source_from_view_tool(tool: &BrowserToolViewTool) -> BrowserToolSource {
    BrowserToolSource {
        id: tool.id.clone(),
        name: None,
        arg: tool.arg.clone(),
        output: tool.output.clone(),
        result_text: tool.result_text.clone(),
        status: tool.status.clone(),
        agent_id: None,
        media: tool.media.as_ref().map(|media| {
            json!({
                "kind": media.kind,
                "url": media.url,
                "path": media.path,
                "name": media.name,
                "mimeType": media.mimeType,
                "bytes": media.bytes,
                "dimensions": media.dimensions,
                "fileId": media.fileId,
                "sessionId": media.sessionId,
            })
        }),
    }
}

pub fn browser_tool_view(
    tool: &BrowserToolViewTool,
    context: &BrowserToolContext,
) -> Option<BrowserToolView> {
    let source = source_from_view_tool(tool);
    let data = browser_tool_data(&source);
    let args_value = data.args.as_ref()?;
    let args_object = args_value.as_object()?;
    let result_object = data.result.as_ref().and_then(Value::as_object);
    let mut args = Fields::new(Some(args_value), "args");
    let mut result = Fields::new(data.result.as_ref(), "result");
    let operation = args_object
        .get("operation")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let mut sections: Vec<BrowserSection> = Vec::new();

    if is_record(result.peek(&[key("error")])) {
        let code = result.str_path(&[key("error"), key("code")]).unwrap_or_default();
        let message = result.str_path(&[key("error"), key("message")]).unwrap_or_default();
        let facts = evidence_facts(&mut result, &[key("error"), key("lastObserved")]);
        sections.push(BrowserSection::Error { code, message, facts });
    }

    let request = request_facts(&operation, &mut args, context);
    if !request.is_empty() {
        sections.push(BrowserSection::Request { facts: request });
    }
    let receipt = result.peek(&[key("receipt")]);
    if let Some(receipt_str) = receipt.and_then(Value::as_str) {
        if browser_receipt_id_is_valid(receipt_str) {
            let id = result.str_path(&[key("receipt")]).unwrap_or_default();
            sections.push(BrowserSection::Receipt { id });
        }
    }

    let candidates = candidate_rows(&mut result);
    if let Some(shot) = context.shot.as_ref() {
        let marks = snapshot_marks(&operation, &mut args, &candidates);
        if !marks.is_empty() {
            sections.push(BrowserSection::Shot {
                origin: "snapshot".into(),
                media: media_from_value(Some(&shot.media)),
                width: shot.width,
                height: shot.height,
                marks,
                facts: Vec::new(),
            });
        }
    }
    if !candidates.is_empty() {
        sections.push(BrowserSection::Candidates { rows: candidates });
    }

    if let Some(elements) = elements_section(&mut result) {
        sections.push(elements);
    }
    if let Some(text_blocks) = text_section(&mut result) {
        sections.push(text_blocks);
    }
    sections.extend(table_sections(&mut result));

    let mut facts = Vec::new();
    fact(&mut facts, "matched", bool_value(result.bool_path(&[key("wait"), key("matched")])));
    fact(&mut facts, "elapsed", duration_value(result.num_path(&[key("wait"), key("elapsedMs")])));
    facts.extend(evidence_facts(&mut result, &[key("wait"), key("evidence")]));
    fact(&mut facts, "outcome", code_value(result.str_path(&[key("click"), key("outcome")])));
    fact(&mut facts, "message", text_value(result.str_path(&[key("click"), key("message")])));
    fact(&mut facts, "searchRadius", number_value(result.num_path(&[key("click"), key("radius")])));
    fact(&mut facts, "candidatesTruncated", bool_value(result.bool_path(&[key("click"), key("truncated")])));
    fact(&mut facts, "needsVisualConfirmation", bool_value(result.bool_path(&[key("click"), key("needsVisualConfirmation")])));
    fact(&mut facts, "available", bool_value(result.bool_path(&[key("browser"), key("available")])));
    fact(&mut facts, "panelVisible", bool_value(result.bool_path(&[key("browser"), key("panelVisible")])));
    fact(&mut facts, "controlledTab", code_value(result.str_path(&[key("browser"), key("activeTabId")])));
    fact(&mut facts, "visibleTab", code_value(result.str_path(&[key("browser"), key("visibleTabId")])));
    if !facts.is_empty() {
        sections.push(BrowserSection::Result { facts });
    }

    for key_name in ["visual", "crop"] {
        let image = result.size_path(&[key(key_name)]);
        let Some((width, height)) = image else {
            continue;
        };
        let mut shot = Vec::new();
        fact(&mut shot, "imageSize", size_value(Some((width, height))));
        fact(&mut shot, "viewport", size_value(result.size_path(&[key(key_name), key("viewport")])));
        fact(&mut shot, "deviceScaleFactor", number_value(result.num_path(&[key(key_name), key("deviceScaleFactor")])));
        fact(&mut shot, "cropAvailable", bool_value(result.bool_path(&[key(key_name), key("cropAvailable")])));
        fact(&mut shot, "region", region_value(result.bounds_path(&[key(key_name), key("region")])));
        fact(&mut shot, "capturedAt", time_value(result.num_path(&[key(key_name), key("capturedAt")])));
        sections.push(BrowserSection::Shot {
            origin: "result".into(),
            media: tool.media.clone(),
            width,
            height,
            marks: Vec::new(),
            facts: shot,
        });
    }

    if let Some(page) = page_section(&mut result, context) {
        sections.push(page);
    } else if let Some(page_title) = context.page.as_ref().filter(|page| !page.is_empty()) {
        sections.push(BrowserSection::Page {
            title: page_title.clone(),
            url: String::new(),
            compared: false,
            changes: Vec::new(),
            facts: Vec::new(),
        });
    }
    if let Some(tabs) = tabs_section(&mut result) {
        sections.push(tabs);
    }

    let has_output = tool
        .output
        .as_ref()
        .is_some_and(|lines| lines.iter().any(|line| !line.trim().is_empty()));
    let result_unreadable = tool.status.as_deref() != Some("running")
        && has_output
        && data.result.is_none();

    let mut rest = args.rest();
    rest.extend(result.rest());
    Some(BrowserToolView {
        operation,
        sections,
        rest,
        result_unreadable,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::app_components::src::chat::tool_calls::browserToolPresentation::BROWSER_PROTOCOL;

    fn view_tool(operation: &str, extra: Value, result: Value, status: &str) -> BrowserToolViewTool {
        let mut args = Map::new();
        args.insert("protocol".into(), json!(BROWSER_PROTOCOL));
        args.insert("operation".into(), json!(operation));
        if let Value::Object(extra) = extra {
            for (k, v) in extra {
                args.insert(k, v);
            }
        }
        let result_text = match result {
            Value::Object(mut map) => {
                map.entry("ok").or_insert(json!(true));
                Value::Object(map).to_string()
            }
            other => other.to_string(),
        };
        BrowserToolViewTool {
            id: Some("t".into()),
            arg: Value::Object(args).to_string(),
            output: Some(vec![result_text]),
            result_text: None,
            status: Some(status.into()),
            media: None,
        }
    }

    #[test]
    fn renders_request_result_elements_and_page_sections() {
        let tool = view_tool(
            "page.element.click",
            json!({"tabId": "t1", "ref": "e1", "timeoutMs": 1200}),
            json!({
                "tab": {"tabId": "t1", "title": "Example", "url": "https://example.com/", "loading": false, "active": true},
                "elements": {"scope": "page", "elements": [{"ref": "e1", "role": "button", "name": "Go", "state": "enabled checked"}], "total": 1}
            }),
            "ok",
        );
        let context = BrowserToolContext::default();
        let view = browser_tool_view(&tool, &context).unwrap();
        assert_eq!(view.operation, "page.element.click");
        assert!(view.sections.iter().any(|s| matches!(s, BrowserSection::Request { facts } if facts.iter().any(|f| f.key == "target"))));
        assert!(view.sections.iter().any(|s| matches!(s, BrowserSection::Elements { rows, .. } if rows[0].states == vec!["enabled", "checked"])));
        assert!(view.sections.iter().any(|s| matches!(s, BrowserSection::Page { title, compared, .. } if title == "Example" && !compared)));
        let page = view.sections.iter().find_map(|s| match s {
            BrowserSection::Page { .. } => Some(()),
            _ => None,
        });
        assert!(page.is_some());
    }

    #[test]
    fn compares_previous_tab_and_renders_table_rows() {
        let tool = view_tool(
            "tab.get_state",
            json!({"tabId": "t1"}),
            json!({
                "tab": {"tabId": "t1", "title": "New", "url": "https://b.test/", "canGoBack": true},
                "history": [{"title": "H", "url": "https://a.test/", "visitedAt": 10}]
            }),
            "ok",
        );
        let context = BrowserToolContext {
            previous_tab: Some(json!({"title": "Old", "url": "https://a.test/", "canGoBack": false})),
            ..Default::default()
        };
        let view = browser_tool_view(&tool, &context).unwrap();
        let page = view.sections.iter().find_map(|s| match s {
            BrowserSection::Page { compared, changes, .. } => Some((*compared, changes)),
            _ => None,
        }).unwrap();
        assert!(page.0);
        assert_eq!(page.1.iter().map(|c| c.key.as_str()).collect::<Vec<_>>(), vec!["pageTitle", "pageUrl", "canGoBack"]);
        let table = view.sections.iter().find_map(|s| match s {
            BrowserSection::Table { name, columns, rows } => Some((name, columns, rows)),
            _ => None,
        }).unwrap();
        assert_eq!(*table.0, BrowserTableName::History);
        assert_eq!(table.1, &vec!["title".to_string(), "url".to_string(), "visitedAt".to_string()]);
        assert_eq!(table.2[0][0], Some(BrowserValue::Text("H".into())));
        assert_eq!(table.2[0][2], Some(BrowserValue::Time(10.0)));
    }

    #[test]
    fn marks_snapshot_and_reports_unreadable_result() {
        let tool = BrowserToolViewTool {
            arg: json!({"protocol": BROWSER_PROTOCOL, "operation": "page.visual.click", "x": 5, "y": 6}).to_string(),
            output: Some(vec!["not json".into()]),
            status: Some("ok".into()),
            ..Default::default()
        };
        let context = BrowserToolContext {
            shot: Some(BrowserToolShot {
                media: json!({"kind": "image", "url": "u"}),
                width: 100.0,
                height: 80.0,
            }),
            ..Default::default()
        };
        let view = browser_tool_view(&tool, &context).unwrap();
        assert!(view.result_unreadable);
        assert!(view.sections.iter().any(|s| matches!(s, BrowserSection::Shot { origin, marks, .. } if origin == "snapshot" && marks == &vec![BrowserMark::Point { x: 5.0, y: 6.0 }])));
    }
}