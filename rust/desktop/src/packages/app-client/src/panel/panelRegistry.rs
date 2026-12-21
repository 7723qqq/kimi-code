//! Port of `packages/app-client/src/panel/panelRegistry.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use serde_json::{Map, Value};

pub const TS_SOURCE: &str = "packages/app-client/src/panel/panelRegistry.ts";
pub const TS_LINES: usize = 196;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("PanelTabDef", "interface"),
    ("DiffTabPayload", "interface"),
    ("AgentTabPayload", "interface"),
    ("TurnDiffTabPayload", "interface"),
    ("CompactionTabPayload", "interface"),
    ("BtwTabPayload", "interface"),
    ("TermTabPayload", "interface"),
    ("BrowserTabController", "interface"),
    ("BrowserTabPayload", "interface"),
    ("PanelTabType", "type"),
    ("PanelTabPolicy", "type"),
    ("PanelLauncherType", "type"),
    ("FileTabPayload", "type"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PanelTabType {
    File,
    Files,
    Diff,
    TurnDiff,
    Compaction,
    Agent,
    Btw,
    Term,
    Browser,
    Inspector,
    Context,
}

impl PanelTabType {
    pub const ALL: &'static [PanelTabType] = &[
        Self::File,
        Self::Files,
        Self::Diff,
        Self::TurnDiff,
        Self::Compaction,
        Self::Agent,
        Self::Btw,
        Self::Term,
        Self::Browser,
        Self::Inspector,
        Self::Context,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::File => "file",
            Self::Files => "files",
            Self::Diff => "diff",
            Self::TurnDiff => "turn-diff",
            Self::Compaction => "compaction",
            Self::Agent => "agent",
            Self::Btw => "btw",
            Self::Term => "term",
            Self::Browser => "browser",
            Self::Inspector => "inspector",
            Self::Context => "context",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "file" => Some(Self::File),
            "files" => Some(Self::Files),
            "diff" => Some(Self::Diff),
            "turn-diff" => Some(Self::TurnDiff),
            "compaction" => Some(Self::Compaction),
            "agent" => Some(Self::Agent),
            "btw" => Some(Self::Btw),
            "term" => Some(Self::Term),
            "browser" => Some(Self::Browser),
            "inspector" => Some(Self::Inspector),
            "context" => Some(Self::Context),
            _ => None,
        }
    }
}

impl std::fmt::Display for PanelTabType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl Default for PanelTabType {
    fn default() -> Self {
        Self::File
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanelTabPolicy {
    Singleton,
    Keyed,
    Always,
}

impl PanelTabPolicy {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Singleton => "singleton",
            Self::Keyed => "keyed",
            Self::Always => "always",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "singleton" => Some(Self::Singleton),
            "keyed" => Some(Self::Keyed),
            "always" => Some(Self::Always),
            _ => None,
        }
    }
}

impl Default for PanelTabPolicy {
    fn default() -> Self {
        Self::Singleton
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanelLauncherType {
    Diff,
    Browser,
    Term,
    Files,
    Btw,
    Inspector,
}

impl PanelLauncherType {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Diff => "diff",
            Self::Browser => "browser",
            Self::Term => "term",
            Self::Files => "files",
            Self::Btw => "btw",
            Self::Inspector => "inspector",
        }
    }
}

pub const PANEL_LAUNCHER_ORDER: &[PanelLauncherType] = &[
    PanelLauncherType::Diff,
    PanelLauncherType::Browser,
    PanelLauncherType::Term,
    PanelLauncherType::Files,
    PanelLauncherType::Btw,
    PanelLauncherType::Inspector,
];

pub trait Translator {
    fn t(&self, key: &str) -> String;
}

pub type KeyOfFn = fn(&Value) -> String;
pub type TitleFn = fn(&Value, &dyn Translator) -> String;

#[derive(Clone)]
pub struct PanelTabDef {
    pub r#type: PanelTabType,
    pub policy: PanelTabPolicy,
    pub key_of: Option<KeyOfFn>,
    pub title: TitleFn,
    pub icon: &'static str,
    pub i18n_key: &'static str,
    pub restorable: bool,
    pub expandable: bool,
}

fn base_name(path: &str) -> String {
    let parts: Vec<&str> = path
        .split(|ch| ch == '\\' || ch == '/')
        .filter(|part| !part.is_empty())
        .collect();
    parts.last().map(|s| s.to_string()).unwrap_or_else(|| path.to_string())
}

fn payload_str<'a>(payload: &'a Value, key: &str) -> Option<&'a str> {
    payload.as_object().and_then(|record| record.get(key)).and_then(Value::as_str)
}

fn payload_title_file(payload: &Value, _t: &dyn Translator) -> String {
    base_name(payload_str(payload, "path").unwrap_or(""))
}

fn title_i18n_diff(_payload: &Value, t: &dyn Translator) -> String {
    t.t("panel.tabs.diff")
}

fn title_i18n_files(_payload: &Value, t: &dyn Translator) -> String {
    t.t("panel.tabs.files")
}

fn title_i18n_agent(_payload: &Value, t: &dyn Translator) -> String {
    t.t("panel.tabs.agent")
}

fn title_i18n_turn_diff(_payload: &Value, t: &dyn Translator) -> String {
    t.t("panel.tabs.turnDiff")
}

fn title_i18n_compaction(_payload: &Value, t: &dyn Translator) -> String {
    t.t("panel.tabs.compaction")
}

fn title_btw(payload: &Value, t: &dyn Translator) -> String {
    let seq = payload.as_object().and_then(|record| record.get("seq")).and_then(Value::as_f64);
    let base = t.t("sideChat.title");
    if seq == Some(1.0) {
        base
    } else {
        match seq {
            Some(value) => format!("{base} {}", js_number_string(value)),
            None => format!("{base} undefined"),
        }
    }
}

fn title_term(payload: &Value, t: &dyn Translator) -> String {
    match payload_str(payload, "title") {
        Some(title) => title.to_string(),
        None => t.t("panel.tabs.term"),
    }
}

fn title_browser(payload: &Value, t: &dyn Translator) -> String {
    let custom = payload_str(payload, "customTitle").unwrap_or("");
    if !custom.is_empty() {
        return custom.to_string();
    }
    let title = payload_str(payload, "title").unwrap_or("");
    if !title.is_empty() {
        return title.to_string();
    }
    t.t("panel.tabs.browser")
}

fn title_i18n_inspector(_payload: &Value, t: &dyn Translator) -> String {
    t.t("panel.tabs.inspector")
}

fn title_i18n_context(_payload: &Value, t: &dyn Translator) -> String {
    t.t("inspector.title")
}

pub fn js_number_string(value: f64) -> String {
    if value.fract() == 0.0 && value.abs() < 1e21 {
        format!("{}", value as i64)
    } else {
        format!("{value}")
    }
}

fn key_of_file(payload: &Value) -> String {
    payload_str(payload, "path").unwrap_or("undefined").to_string()
}

fn key_of_agent(payload: &Value) -> String {
    payload_str(payload, "subagentId").unwrap_or("undefined").to_string()
}

fn key_of_compaction(payload: &Value) -> String {
    payload_str(payload, "turnId").unwrap_or("undefined").to_string()
}

pub const PANEL_REGISTRY: &[PanelTabDef] = &[
    PanelTabDef {
        r#type: PanelTabType::Diff,
        policy: PanelTabPolicy::Singleton,
        key_of: None,
        title: title_i18n_diff,
        icon: "file-diff",
        i18n_key: "panel.tabs.diff",
        restorable: true,
        expandable: false,
    },
    PanelTabDef {
        r#type: PanelTabType::File,
        policy: PanelTabPolicy::Keyed,
        key_of: Some(key_of_file),
        title: payload_title_file,
        icon: "file-text",
        i18n_key: "panel.tabs.file",
        restorable: true,
        expandable: false,
    },
    PanelTabDef {
        r#type: PanelTabType::Files,
        policy: PanelTabPolicy::Singleton,
        key_of: None,
        title: title_i18n_files,
        icon: "folder-closed",
        i18n_key: "panel.tabs.files",
        restorable: true,
        expandable: false,
    },
    PanelTabDef {
        r#type: PanelTabType::Agent,
        policy: PanelTabPolicy::Keyed,
        key_of: Some(key_of_agent),
        title: title_i18n_agent,
        icon: "robot",
        i18n_key: "panel.tabs.agent",
        restorable: true,
        expandable: false,
    },
    PanelTabDef {
        r#type: PanelTabType::TurnDiff,
        policy: PanelTabPolicy::Singleton,
        key_of: None,
        title: title_i18n_turn_diff,
        icon: "file-edit",
        i18n_key: "panel.tabs.turnDiff",
        restorable: true,
        expandable: false,
    },
    PanelTabDef {
        r#type: PanelTabType::Compaction,
        policy: PanelTabPolicy::Keyed,
        key_of: Some(key_of_compaction),
        title: title_i18n_compaction,
        icon: "collapse",
        i18n_key: "panel.tabs.compaction",
        restorable: true,
        expandable: false,
    },
    PanelTabDef {
        r#type: PanelTabType::Btw,
        policy: PanelTabPolicy::Always,
        key_of: None,
        title: title_btw,
        icon: "message",
        i18n_key: "sideChat.title",
        restorable: true,
        expandable: false,
    },
    PanelTabDef {
        r#type: PanelTabType::Term,
        policy: PanelTabPolicy::Always,
        key_of: None,
        title: title_term,
        icon: "terminal",
        i18n_key: "panel.tabs.term",
        restorable: true,
        expandable: false,
    },
    PanelTabDef {
        r#type: PanelTabType::Browser,
        policy: PanelTabPolicy::Always,
        key_of: None,
        title: title_browser,
        icon: "browser",
        i18n_key: "panel.tabs.browser",
        restorable: true,
        expandable: false,
    },
    PanelTabDef {
        r#type: PanelTabType::Inspector,
        policy: PanelTabPolicy::Singleton,
        key_of: None,
        title: title_i18n_inspector,
        icon: "microscope",
        i18n_key: "panel.tabs.inspector",
        restorable: true,
        expandable: false,
    },
    PanelTabDef {
        r#type: PanelTabType::Context,
        policy: PanelTabPolicy::Singleton,
        key_of: None,
        title: title_i18n_context,
        icon: "list-numbers",
        i18n_key: "inspector.title",
        restorable: true,
        expandable: true,
    },
];

pub fn panel_registry_entry(tab_type: PanelTabType) -> Option<&'static PanelTabDef> {
    PANEL_REGISTRY.iter().find(|def| def.r#type == tab_type)
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DiffTabPayload {
    pub root: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FileTabPayload {
    pub path: String,
    pub content: Option<String>,
    pub line: Option<i64>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AgentTabPayload {
    pub session_id: String,
    pub subagent_id: String,
    pub shell_task: Option<bool>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TurnDiffTabPayload {
    pub turn_id: String,
    pub daemon_turn_id: Option<i64>,
    pub session_id: Option<String>,
    pub cwd: Option<String>,
    pub change: Value,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CompactionTabPayload {
    pub turn_id: String,
    pub text: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BtwTabPayload {
    pub parent_id: String,
    pub agent_id: String,
    pub seq: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TermTabPayload {
    pub cwd: Option<String>,
    pub pty_id: Option<String>,
    pub title: Option<String>,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserTabController {
    pub run: BrowserTabRun,
    pub profile: Option<String>,
    pub description: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserTabRun {
    pub agent_id: String,
    pub generation: f64,
    pub turn_id: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserControlled {
    pub lease_id: String,
    pub turn_id: String,
    pub status: String,
    pub controller: Option<BrowserTabController>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserTabPayload {
    pub browser_id: String,
    pub custom_title: Option<String>,
    pub controlled: Option<BrowserControlled>,
    pub title: Option<String>,
    pub favicon: Option<String>,
    pub loading: Option<bool>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    struct DictTranslator;
    impl Translator for DictTranslator {
        fn t(&self, key: &str) -> String {
            format!("tr:{key}")
        }
    }

    #[test]
    fn registry_titles_and_policies_match_ts() {
        let t = DictTranslator;
        assert_eq!(PANEL_LAUNCHER_ORDER.iter().map(|v| v.as_str()).collect::<Vec<_>>(), vec!["diff", "browser", "term", "files", "btw", "inspector"]);
        assert_eq!(panel_registry_entry(PanelTabType::File).unwrap().policy, PanelTabPolicy::Keyed);
        assert_eq!((panel_registry_entry(PanelTabType::File).unwrap().title)(&json!({"path": "/a/b/c.ts"}), &t), "c.ts");
        assert_eq!((panel_registry_entry(PanelTabType::Btw).unwrap().title)(&json!({"seq": 1}), &t), "tr:sideChat.title");
        assert_eq!((panel_registry_entry(PanelTabType::Btw).unwrap().title)(&json!({"seq": 2}), &t), "tr:sideChat.title 2");
        assert_eq!((panel_registry_entry(PanelTabType::Term).unwrap().title)(&json!({"title": "bash"}), &t), "bash");
        assert_eq!((panel_registry_entry(PanelTabType::Term).unwrap().title)(&json!({}), &t), "tr:panel.tabs.term");
        assert_eq!((panel_registry_entry(PanelTabType::Browser).unwrap().title)(&json!({"customTitle": "C", "title": "T"}), &t), "C");
        assert_eq!((panel_registry_entry(PanelTabType::Browser).unwrap().title)(&json!({"title": "T"}), &t), "T");
        assert_eq!((panel_registry_entry(PanelTabType::Browser).unwrap().title)(&json!({}), &t), "tr:panel.tabs.browser");
        assert_eq!((panel_registry_entry(PanelTabType::Compaction).unwrap().key_of.unwrap())(&json!({"turnId": "t1"})), "t1");
        assert_eq!(panel_registry_entry(PanelTabType::Context).unwrap().expandable, true);
        assert_eq!(panel_registry_entry(PanelTabType::Diff).unwrap().key_of, None);
    }
}