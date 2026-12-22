//! Port of `apps/desktop/src/main/browser/browser-wait-script.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use crate::apps::desktop::src::shared::browser_automation::BrowserWaitEvidence;
use serde_json::Value;

pub const TS_SOURCE: &str = "apps/desktop/src/main/browser/browser-wait-script.ts";
pub const TS_LINES: usize = 57;
pub const MAX_SCANNED_ELEMENTS: usize = 10_000;
pub const EVIDENCE_MAX_CHARS: usize = 512;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextBlock {
    pub id: String,
    pub text: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BrowserTextSnapshotForWait {
    pub blocks: Vec<TextBlock>,
    pub scan_truncated: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WaitElement {
    pub role: String,
    pub name: String,
    pub shown: bool,
    pub enabled: bool,
}

pub struct WaitInspection {
    pub matched: bool,
    pub evidence: BrowserWaitEvidence,
}

fn slice_chars(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}

pub fn inspect_browser_condition(
    condition: &Value,
    texts: impl FnOnce() -> BrowserTextSnapshotForWait,
    elements: impl FnOnce() -> (Vec<WaitElement>, bool),
) -> WaitInspection {
    let kind = condition.get("kind").and_then(Value::as_str).unwrap_or("");
    if kind == "text" {
        let snapshot = texts();
        let mut merged: Vec<String> = Vec::new();
        let mut last_id = String::new();
        for block in &snapshot.blocks {
            if last_id == block.id {
                if let Some(last) = merged.last_mut() {
                    last.push_str(&block.text);
                }
            } else {
                merged.push(block.text.clone());
            }
            last_id = block.id.clone();
        }
        let wanted = condition.get("text").and_then(Value::as_str).unwrap_or("");
        let exact = condition.get("match").and_then(Value::as_str) == Some("exact");
        let found = merged.iter().find(|text| if exact { text.as_str() == wanted } else { text.contains(wanted) });
        let state = condition.get("state").and_then(Value::as_str).unwrap_or("present");
        let matched = if state == "present" { found.is_some() } else { found.is_none() && !snapshot.scan_truncated };
        let value = slice_chars(found.map(String::as_str).or_else(|| merged.first().map(String::as_str)).unwrap_or(""), EVIDENCE_MAX_CHARS);
        WaitInspection {
            matched,
            evidence: BrowserWaitEvidence {
                kind: Value::String("text".to_string()),
                value,
                count: Some(if found.is_none() { 0.0 } else { 1.0 }),
                scanTruncated: Some(snapshot.scan_truncated),
            },
        }
    } else {
        let locator = condition.get("locator").cloned().unwrap_or(Value::Null);
        let wanted_role = locator.get("role").and_then(Value::as_str).unwrap_or("");
        let wanted_name = locator.get("name").and_then(Value::as_str);
        let exact = locator.get("exact").and_then(Value::as_bool).unwrap_or(true);
        let (elements, mut scan_truncated) = elements();
        if elements.len() > MAX_SCANNED_ELEMENTS {
            scan_truncated = true;
        }
        let mut count = 0usize;
        let mut visible = 0usize;
        let mut enabled = 0usize;
        let mut name = String::new();
        for element in elements.iter().take(MAX_SCANNED_ELEMENTS) {
            if element.role != wanted_role {
                continue;
            }
            let name_matches = match wanted_name {
                None => true,
                Some(wanted) => if exact { element.name == wanted } else { element.name.contains(wanted) },
            };
            if !name_matches {
                continue;
            }
            count += 1;
            if element.shown {
                visible += 1;
                name = element.name.clone();
                if element.enabled {
                    enabled += 1;
                }
            }
            if scan_truncated {
                break;
            }
        }
        let state = condition.get("state").and_then(Value::as_str).unwrap_or("visible");
        let matched = match state {
            "hidden" => visible == 0 && !scan_truncated,
            "enabled" => enabled > 0,
            _ => visible > 0,
        };
        WaitInspection {
            matched,
            evidence: BrowserWaitEvidence {
                kind: Value::String("element".to_string()),
                value: slice_chars(&name, EVIDENCE_MAX_CHARS),
                count: Some(count as f64),
                scanTruncated: Some(scan_truncated),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[core::prelude::v1::test]
    fn inspects_text_and_element_conditions() {
        let blocks = || BrowserTextSnapshotForWait {
            blocks: vec![
                TextBlock { id: "b1".into(), text: "Hel".into() },
                TextBlock { id: "b1".into(), text: "lo".into() },
                TextBlock { id: "b2".into(), text: "world".into() },
            ],
            scan_truncated: false,
        };
        let done = inspect_browser_condition(&json!({"kind": "text", "text": "Hello", "match": "exact", "state": "present"}), blocks, || (vec![], false));
        assert!(done.matched);
        assert_eq!(done.evidence.value, "Hello");
        assert_eq!(done.evidence.count, Some(1.0));
        let absent = inspect_browser_condition(&json!({"kind": "text", "text": "missing", "state": "absent"}), blocks, || (vec![], false));
        assert!(absent.matched);
        assert_eq!(absent.evidence.value, "Hello");
        let elements = || (vec![
            WaitElement { role: "button".into(), name: "Save".into(), shown: true, enabled: false },
            WaitElement { role: "button".into(), name: "Cancel".into(), shown: false, enabled: true },
        ], false);
        let hidden = inspect_browser_condition(&json!({"kind": "element", "state": "hidden", "locator": {"role": "button", "name": "Nope"}}), || Default::default(), elements);
        assert!(hidden.matched);
        let enabled = inspect_browser_condition(&json!({"kind": "element", "state": "enabled", "locator": {"role": "button", "name": "Save"}}), || Default::default(), elements);
        assert!(!enabled.matched);
        assert_eq!(enabled.evidence.count, Some(1.0));
    }
}