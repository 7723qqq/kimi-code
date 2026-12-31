//! Port of `apps/desktop/src/renderer/composables/useJumpList.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use serde_json::{json, Value};

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/composables/useJumpList.ts";
pub const TS_LINES: usize = 93;
pub const MAX_ENTRIES: usize = 9;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct JumpListWorkspaceEntry { pub name: String, pub root: String }

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LaunchActionPayload {
    NewChat,
    OpenWorkspace { root: String, new_chat: Option<bool> },
    OpenSession { session_id: String },
    PrPreview { pr: u64 },
    OpenSettings { tab: String },
}

impl LaunchActionPayload {
    pub fn as_value(&self) -> Value {
        match self {
            Self::NewChat => json!({ "action": "new-chat" }),
            Self::OpenWorkspace { root, new_chat } => {
                let mut obj = serde_json::Map::new();
                obj.insert("action".into(), json!("open-workspace"));
                obj.insert("root".into(), json!(root));
                if let Some(new_chat) = new_chat { obj.insert("newChat".into(), json!(new_chat)); }
                Value::Object(obj)
            }
            Self::OpenSession { session_id } => json!({ "action": "open-session", "sessionId": session_id }),
            Self::PrPreview { pr } => json!({ "action": "pr-preview", "pr": pr }),
            Self::OpenSettings { tab } => json!({ "action": "open-settings", "tab": tab }),
        }
    }
    pub fn from_value(value: &Value) -> Option<Self> {
        match value.get("action")?.as_str()? {
            "new-chat" => Some(Self::NewChat),
            "open-workspace" => Some(Self::OpenWorkspace { root: value.get("root")?.as_str()?.to_string(), new_chat: value.get("newChat").and_then(Value::as_bool) }),
            "open-session" => Some(Self::OpenSession { session_id: value.get("sessionId")?.as_str()?.to_string() }),
            "pr-preview" => Some(Self::PrPreview { pr: value.get("pr")?.as_u64()? }),
            "open-settings" => Some(Self::OpenSettings { tab: value.get("tab")?.as_str()?.to_string() }),
            _ => None,
        }
    }
}

fn bridge(available: bool) -> bool {
    available
}

pub fn create_jump_list_reporter() -> JumpListReportDriver {
    JumpListReportDriver::new()
}

pub fn use_jump_list() -> JumpListReportDriver {
    create_jump_list_reporter()
}

pub fn jump_list_entries_equal(a: &[JumpListWorkspaceEntry], b: &[JumpListWorkspaceEntry]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.name == y.name && x.root == y.root)
}

pub trait JumpListReporter {
    fn set_jump_list(&mut self, workspaces: &[JumpListWorkspaceEntry]);
}

pub struct JumpListReportDriver {
    last_pushed: Option<Vec<JumpListWorkspaceEntry>>,
}

impl JumpListReportDriver {
    pub fn new() -> Self { Self { last_pushed: None } }
    pub fn report(&mut self, reporter: Option<&mut dyn JumpListReporter>, entries: Option<&[JumpListWorkspaceEntry]>) {
        let Some(reporter) = reporter else { return; };
        let Some(entries) = entries else { return; };
        if self.last_pushed.as_ref().is_some_and(|last| jump_list_entries_equal(entries, last)) {
            return;
        }
        self.last_pushed = Some(entries.to_vec());
        reporter.set_jump_list(entries);
    }
}

impl Default for JumpListReportDriver { fn default() -> Self { Self::new() } }

pub fn create_launch_action_router(
    subscriber: Option<&mut dyn FnMut(&mut dyn FnMut(LaunchActionPayload))>,
    handler: &mut dyn FnMut(LaunchActionPayload),
) -> bool {
    match subscriber {
        Some(sub) => { sub(handler); true }
        None => false,
    }
}

pub fn native_path(root: &str) -> String {
    let trimmed = root.trim();
    if trimmed.len() >= 2 && trimmed.as_bytes()[1] == b':' {
        trimmed.replace('/', "\\")
    } else {
        trimmed.to_string()
    }
}

pub fn jump_list_entries_for(workspaces: &[(String, String)], initialized: bool) -> Option<Vec<JumpListWorkspaceEntry>> {
    if !initialized { return None; }
    Some(workspaces.iter().take(MAX_ENTRIES).map(|(name, root)| JumpListWorkspaceEntry { name: name.clone(), root: native_path(root) }).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Reporter(Vec<Vec<JumpListWorkspaceEntry>>);
    impl JumpListReporter for Reporter {
        fn set_jump_list(&mut self, workspaces: &[JumpListWorkspaceEntry]) { self.0.push(workspaces.to_vec()); }
    }

    #[core::prelude::v1::test]
    fn reports_changed_entries_routes_actions_and_roundtrips_payloads() {
        let entries = jump_list_entries_for(&[("a".into(), "C:/work".into())], true).unwrap();
        assert_eq!(entries[0].root, "C:\\work");
        assert!(jump_list_entries_for(&[], false).is_none());
        let mut driver = JumpListReportDriver::new();
        let mut reporter = Reporter::default();
        let big: Vec<JumpListWorkspaceEntry> = (0..12).map(|i| JumpListWorkspaceEntry { name: format!("n{i}"), root: format!("/r{i}") }).collect();
        let first_nine = &big[..9];
        assert_eq!(first_nine.len(), MAX_ENTRIES);
        driver.report(Some(&mut reporter), Some(&entries));
        driver.report(Some(&mut reporter), Some(&entries));
        driver.report(Some(&mut reporter), Some(first_nine));
        assert_eq!(reporter.0.len(), 2);
        driver.report(None, Some(first_nine));
        let mut received = Vec::new();
        let mut subscribe = |cb: &mut dyn FnMut(LaunchActionPayload)| { cb(LaunchActionPayload::OpenSession { session_id: "s".into() }); };
        assert!(create_launch_action_router(Some(&mut subscribe), &mut |p| received.push(p)));
        assert_eq!(received.len(), 1);
        assert!(!create_launch_action_router(None, &mut |_| {}));
        let payload = LaunchActionPayload::OpenWorkspace { root: "/r".into(), new_chat: Some(true) };
        assert_eq!(LaunchActionPayload::from_value(&payload.as_value()), Some(payload));
        assert_eq!(LaunchActionPayload::from_value(&json!({ "action": "pr-preview", "pr": 3 })), Some(LaunchActionPayload::PrPreview { pr: 3 }));
        assert_eq!(LaunchActionPayload::from_value(&json!({ "action": "nope" })), None);
        assert!(jump_list_entries_equal(&entries, &entries));
    }
}