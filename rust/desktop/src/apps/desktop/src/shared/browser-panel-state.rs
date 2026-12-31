//! Port of apps/desktop/src/shared/browser-panel-state.ts.

use crate::packages::app_core::src::client::browser_panel_state::{
    BrowserPanelSession, BrowserPanelTab,
};
use serde_json::{json, Value};

const RESERVED_IDS: [&str; 3] = ["__proto__", "constructor", "prototype"];

fn is_browser_id(value: &Value) -> bool {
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

fn is_reserved(id: &str) -> bool {
    RESERVED_IDS.contains(&id)
}

fn title_field(obj: &serde_json::Map<String, Value>, key: &str) -> Result<Option<String>, ()> {
    match obj.get(key) {
        None => Ok(None),
        Some(Value::String(text)) if text.encode_utf16().count() <= 512 => Ok(Some(text.clone())),
        Some(_) => Err(()),
    }
}

pub fn as_browser_panel_sessions(value: &Value) -> Option<Vec<BrowserPanelSession>> {
    let items = value.as_array()?;
    let mut sessions = std::collections::HashSet::new();
    let mut browsers = std::collections::HashSet::new();
    let mut result = Vec::with_capacity(items.len());
    for item in items {
        let item = item.as_object()?;
        let session_id = item.get("sessionId")?;
        if !is_browser_id(session_id) {
            return None;
        }
        let session_id = session_id.as_str()?.to_string();
        if is_reserved(&session_id) || !sessions.insert(session_id.clone()) {
            return None;
        }
        let tabs_value = item.get("tabs")?.as_array()?;
        let mut tabs = Vec::with_capacity(tabs_value.len());
        for tab in tabs_value {
            let tab = tab.as_object()?;
            let browser_id_value = tab.get("browserId")?;
            if !is_browser_id(browser_id_value) {
                return None;
            }
            let browser_id = browser_id_value.as_str()?.to_string();
            if is_reserved(&browser_id) || !browsers.insert(browser_id.clone()) {
                return None;
            }
            let title = title_field(tab, "title").ok()?;
            let custom_title = title_field(tab, "customTitle").ok()?;
            tabs.push(BrowserPanelTab { browser_id, title, custom_title });
        }
        let active_value = item.get("activeBrowserId")?;
        let active_browser_id = if active_value.is_null() {
            None
        } else if is_browser_id(active_value) {
            Some(active_value.as_str()?.to_string())
        } else {
            return None;
        };
        if let Some(active) = active_browser_id.as_deref() {
            if !tabs.iter().any(|tab| tab.browser_id == active) {
                return None;
            }
        }
        let visible = item.get("visible")?.as_bool()?;
        result.push(BrowserPanelSession { session_id, tabs, active_browser_id, visible });
    }
    Some(result)
}

/// The parsed sessions back as the JSON shape the panel session bridge expects.
pub fn browser_panel_sessions_to_value(sessions: &[BrowserPanelSession]) -> Value {
    Value::Array(
        sessions
            .iter()
            .map(|session| {
                let tabs = session
                    .tabs
                    .iter()
                    .map(|tab| {
                        let mut out = serde_json::Map::new();
                        out.insert("browserId".into(), json!(tab.browser_id));
                        if let Some(title) = &tab.title {
                            out.insert("title".into(), json!(title));
                        }
                        if let Some(custom) = &tab.custom_title {
                            out.insert("customTitle".into(), json!(custom));
                        }
                        Value::Object(out)
                    })
                    .collect::<Vec<_>>();
                let active = match &session.active_browser_id {
                    Some(id) => json!(id),
                    None => Value::Null,
                };
                json!({
                    "sessionId": session.session_id,
                    "tabs": tabs,
                    "activeBrowserId": active,
                    "visible": session.visible,
                })
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::as_browser_panel_sessions;
    use serde_json::json;

    #[core::prelude::v1::test]
    fn accepts_valid_sessions_and_active_tab() {
        let value = json!([
            {
                "sessionId": "s1",
                "tabs": [{"browserId": "b1", "title": "One", "customTitle": "Mine"}],
                "activeBrowserId": "b1",
                "visible": true,
                "ignored": 1
            },
            {"sessionId": "s2", "tabs": [], "activeBrowserId": null, "visible": false}
        ]);
        let sessions = as_browser_panel_sessions(&value).unwrap();
        assert_eq!(sessions.len(), 2);
        assert_eq!(sessions[0].tabs[0].title.as_deref(), Some("One"));
        assert_eq!(sessions[0].active_browser_id.as_deref(), Some("b1"));
        assert_eq!(sessions[1].active_browser_id, None);
    }

    #[core::prelude::v1::test]
    fn rejects_reserved_duplicate_or_dangling_ids() {
        let reserved = json!([
            {"sessionId": "constructor", "tabs": [], "activeBrowserId": null, "visible": true}
        ]);
        assert!(as_browser_panel_sessions(&reserved).is_none());
        let duplicate_session = json!([
            {"sessionId": "s1", "tabs": [], "activeBrowserId": null, "visible": true},
            {"sessionId": "s1", "tabs": [], "activeBrowserId": null, "visible": true}
        ]);
        assert!(as_browser_panel_sessions(&duplicate_session).is_none());
        let duplicate_browser = json!([
            {"sessionId": "s1", "tabs": [{"browserId": "b1"}], "activeBrowserId": null, "visible": true},
            {"sessionId": "s2", "tabs": [{"browserId": "b1"}], "activeBrowserId": null, "visible": true}
        ]);
        assert!(as_browser_panel_sessions(&duplicate_browser).is_none());
        let dangling = json!([
            {"sessionId": "s1", "tabs": [{"browserId": "b1"}], "activeBrowserId": "b2", "visible": true}
        ]);
        assert!(as_browser_panel_sessions(&dangling).is_none());
        let long_title = json!([
            {"sessionId": "s1", "tabs": [{"browserId": "b1", "title": "x".repeat(513)}], "activeBrowserId": null, "visible": true}
        ]);
        assert!(as_browser_panel_sessions(&long_title).is_none());
    }
}