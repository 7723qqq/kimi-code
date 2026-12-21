//! Port of apps/desktop/src/shared/browser-run.ts.

use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrowserSubagentRun {
    pub agent_id: String,
    pub generation: u64,
    pub turn_id: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrowserController {
    pub run: BrowserSubagentRun,
    pub profile: Option<String>,
    pub description: Option<String>,
}

pub fn same_browser_subagent_run(a: &BrowserSubagentRun, b: &BrowserSubagentRun) -> bool {
    a.agent_id == b.agent_id && a.generation == b.generation && a.turn_id == b.turn_id
}

pub fn browser_controller_label(controller: &BrowserController) -> String {
    let profile = controller
        .profile
        .as_deref()
        .map(str::trim)
        .filter(|text| !text.is_empty());
    let description = controller
        .description
        .as_deref()
        .map(str::trim)
        .filter(|text| !text.is_empty());
    if let (Some(profile), Some(description)) = (profile, description) {
        return format!("{profile} · {description}");
    }
    profile
        .or(description)
        .unwrap_or(controller.run.agent_id.as_str())
        .to_string()
}

pub fn is_browser_id(value: &Value) -> bool {
    let Some(text) = value.as_str() else {
        return false;
    };
    let units = text.encode_utf16().count();
    if units == 0 || units > 128 {
        return false;
    }
    text.chars()
        .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, ':' | '_' | '-'))
}

pub fn as_browser_subagent_run(value: &Value) -> Option<BrowserSubagentRun> {
    let obj = value.as_object()?;
    if obj.len() != 3 {
        return None;
    }
    let agent_id_value = obj.get("agentId")?;
    if !is_browser_id(agent_id_value) {
        return None;
    }
    let generation = obj
        .get("generation")
        .and_then(Value::as_u64)
        .filter(|n| *n <= 9_007_199_254_740_991)?;
    let turn_id = obj
        .get("turnId")
        .and_then(Value::as_u64)
        .filter(|n| *n <= 9_007_199_254_740_991)?;
    Some(BrowserSubagentRun {
        agent_id: agent_id_value.as_str()?.to_string(),
        generation,
        turn_id,
    })
}

pub fn is_browser_subagent_run(value: &Value) -> bool {
    as_browser_subagent_run(value).is_some()
}

pub fn as_browser_controller(value: &Value) -> Option<BrowserController> {
    let obj = value.as_object()?;
    if obj.len() < 1 || obj.len() > 3 {
        return None;
    }
    for key in obj.keys() {
        if !matches!(key.as_str(), "run" | "profile" | "description") {
            return None;
        }
    }
    let run = as_browser_subagent_run(obj.get("run")?)?;
    let profile = match obj.get("profile") {
        None => None,
        Some(value) => {
            let text = value.as_str()?;
            if text.encode_utf16().count() > 500 {
                return None;
            }
            Some(text.to_string())
        }
    };
    let description = match obj.get("description") {
        None => None,
        Some(value) => {
            let text = value.as_str()?;
            if text.encode_utf16().count() > 500 {
                return None;
            }
            Some(text.to_string())
        }
    };
    Some(BrowserController { run, profile, description })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn run() -> BrowserSubagentRun {
        BrowserSubagentRun { agent_id: "agent-1".to_string(), generation: 1, turn_id: 2 }
    }

    #[core::prelude::v1::test]
    fn compares_runs_and_builds_controller_labels() {
        assert!(same_browser_subagent_run(&run(), &run()));
        let mut other = run();
        other.turn_id = 3;
        assert!(!same_browser_subagent_run(&run(), &other));
        assert_eq!(
            browser_controller_label(&BrowserController {
                run: run(),
                profile: Some(" work ".to_string()),
                description: Some(" plan ".to_string()),
            }),
            "work · plan"
        );
        assert_eq!(
            browser_controller_label(&BrowserController {
                run: run(),
                profile: Some("  ".to_string()),
                description: None,
            }),
            "agent-1"
        );
    }

    #[core::prelude::v1::test]
    fn validates_browser_ids_and_runs() {
        assert!(is_browser_id(&json!("abc_1:2-X")));
        assert!(!is_browser_id(&json!("")));
        assert!(!is_browser_id(&json!("has space")));
        assert!(!is_browser_id(&json!(5)));
        assert!(is_browser_subagent_run(&json!({"agentId":"a","generation":0,"turnId":9})));
        assert!(!is_browser_subagent_run(&json!({"agentId":"a","generation":-1,"turnId":9})));
        assert!(!is_browser_subagent_run(&json!({"agentId":"a","generation":1,"turnId":9,"extra":1})));
    }
}