//! Port of `packages/app-core/src/lib/storage.ts`.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

pub fn electron_ui_state_path() -> Option<std::path::PathBuf> {
    let appdata = std::env::var_os("APPDATA")?;
    Some(
        std::path::PathBuf::from(appdata)
            .join("kimi-code-app")
            .join("ui-state.json"),
    )
}

pub fn local_day_key(ms: i64) -> String {
    let (y, m, d, _, _) = local_civil_from_unix_secs(ms.div_euclid(1000));
    format!("{y:04}-{m:02}-{d:02}")
}

pub const NEW_SESSION_SCOPE: &str = "__new__";

/// TS `composerSessionScope`: sessions are keyed by id, drafts by `__new__`.
pub fn composer_session_scope(sid: Option<&str>) -> String {
    match sid {
        Some(id) if !id.is_empty() => id.to_string(),
        _ => NEW_SESSION_SCOPE.to_string(),
    }
}

pub fn draft_storage_key(sid: Option<&str>) -> String {
    format!("kimi-web.draft.{}", composer_session_scope(sid))
}

pub fn attachment_draft_storage_key(sid: Option<&str>) -> String {
    format!("kimi-web.attachment-draft.{}", composer_session_scope(sid))
}

pub fn draft_attachments_storage_key(sid: Option<&str>) -> String {
    format!("kimi-web.draft-atts.{}", composer_session_scope(sid))
}

pub fn draft_snapshot_storage_key(sid: Option<&str>) -> String {
    format!("kimi-web.draft-snapshot.{}", composer_session_scope(sid))
}

pub fn browser_day_label(day: &str, locale: &str) -> String {
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    let today = local_day_key(now_ms);
    let (ny, nm, nd, _, _) = local_civil_from_unix_secs(now_ms.div_euclid(1000));
    let (yy, ym, yd) = epoch_to_ymd((days_from_civil(ny, nm as i64, nd as i64) - 1) * 86400);
    let yesterday = format!("{yy:04}-{ym:02}-{yd:02}");
    if day == today {
        if locale == "en" { "Today".to_string() } else { "今天".to_string() }
    } else if day == yesterday {
        if locale == "en" { "Yesterday".to_string() } else { "昨天".to_string() }
    } else {
        day.to_string()
    }
}

pub fn format_epoch_ms(ms: i64) -> String {
    let secs = ms.div_euclid(1000);
    let days = secs.div_euclid(86400);
    let tod = secs.rem_euclid(86400);
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z.rem_euclid(146097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y_base = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y_base + 1 } else { y_base };
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02}", tod / 3600, (tod % 3600) / 60)
}

#[cfg(windows)]
pub fn read_local_json(file: &str) -> Value {
    let path = kimi_home().join(file);
    match std::fs::read_to_string(&path) {
        Ok(text) => serde_json::from_str::<Value>(&text).unwrap_or_else(|_| json!({})),
        Err(_) => json!({}),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrowserTabTitleToken {
    Workspace,
    Session,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrowserTabTitleSegment {
    pub id: BrowserTabTitleToken,
    pub enabled: bool,
}

pub fn default_browser_tab_title_segments() -> Vec<BrowserTabTitleSegment> {
    vec![
        BrowserTabTitleSegment {
            id: BrowserTabTitleToken::Workspace,
            enabled: true,
        },
        BrowserTabTitleSegment {
            id: BrowserTabTitleToken::Session,
            enabled: true,
        },
    ]
}

pub fn normalize_browser_tab_title_segments(parsed: Option<&Value>) -> Vec<BrowserTabTitleSegment> {
    let Some(Value::Array(items)) = parsed else {
        return default_browser_tab_title_segments();
    };
    let mut seen: Vec<BrowserTabTitleToken> = Vec::new();
    let mut out: Vec<BrowserTabTitleSegment> = Vec::new();
    for item in items {
        let Some(obj) = item.as_object() else { continue };
        let id = match obj.get("id").and_then(Value::as_str) {
            Some("workspace") => BrowserTabTitleToken::Workspace,
            Some("session") => BrowserTabTitleToken::Session,
            _ => continue,
        };
        let Some(enabled) = obj.get("enabled").and_then(Value::as_bool) else {
            continue;
        };
        if seen.contains(&id) {
            continue;
        }
        seen.push(id);
        out.push(BrowserTabTitleSegment { id, enabled });
    }
    for def in default_browser_tab_title_segments() {
        if !seen.contains(&def.id) {
            out.push(def);
        }
    }
    out
}

pub fn parse_browser_tab_title_segments(raw: Option<&str>) -> Vec<BrowserTabTitleSegment> {
    let Some(raw) = raw.filter(|value| !value.is_empty()) else {
        return default_browser_tab_title_segments();
    };
    match serde_json::from_str::<Value>(raw) {
        Ok(parsed) => normalize_browser_tab_title_segments(Some(&parsed)),
        Err(_) => default_browser_tab_title_segments(),
    }
}

pub fn format_browser_tab_title_mode(segments: &[BrowserTabTitleSegment]) -> &'static str {
    let enabled: Vec<BrowserTabTitleToken> = segments
        .iter()
        .filter(|segment| segment.enabled)
        .map(|segment| segment.id)
        .collect();
    if enabled.len() == 2 {
        return if enabled[0] == BrowserTabTitleToken::Session {
            "session-workspace"
        } else {
            "workspace-session"
        };
    }
    if enabled.len() == 1 {
        return if enabled[0] == BrowserTabTitleToken::Session {
            "session"
        } else {
            "workspace"
        };
    }
    "none"
}

#[cfg(test)]
mod browser_tab_title_tests {
    use super::*;
    use serde_json::json;

    #[core::prelude::v1::test]
    fn parses_and_normalizes_segments() {
        assert_eq!(
            parse_browser_tab_title_segments(None),
            default_browser_tab_title_segments()
        );
        assert_eq!(
            parse_browser_tab_title_segments(Some("not json")),
            default_browser_tab_title_segments()
        );
        let parsed = parse_browser_tab_title_segments(Some(
            r#"[{"id":"session","enabled":false},{"id":"session","enabled":true},{"id":"bogus","enabled":true}]"#,
        ));
        assert_eq!(
            parsed,
            vec![
                BrowserTabTitleSegment { id: BrowserTabTitleToken::Session, enabled: false },
                BrowserTabTitleSegment { id: BrowserTabTitleToken::Workspace, enabled: true },
            ]
        );
        assert_eq!(
            normalize_browser_tab_title_segments(Some(&json!({"not":"array"}))),
            default_browser_tab_title_segments()
        );
    }

    #[core::prelude::v1::test]
    fn formats_tab_title_mode() {
        let seg = |id, enabled| BrowserTabTitleSegment { id, enabled };
        use BrowserTabTitleToken::{Session, Workspace};
        assert_eq!(
            format_browser_tab_title_mode(&[seg(Workspace, true), seg(Session, true)]),
            "workspace-session"
        );
        assert_eq!(
            format_browser_tab_title_mode(&[seg(Session, true), seg(Workspace, true)]),
            "session-workspace"
        );
        assert_eq!(format_browser_tab_title_mode(&[seg(Session, true), seg(Workspace, false)]), "session");
        assert_eq!(format_browser_tab_title_mode(&[seg(Session, false), seg(Workspace, false)]), "none");
    }
}
