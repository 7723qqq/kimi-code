#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuitBlockReason {
    Busy,
    RemoteControl,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuitConfirmPurpose {
    Quit,
    Restart,
    Update,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuitConfirmDetails {
    pub purpose: QuitConfirmPurpose,
    pub session_titles: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct UpdateRestartMessageCopy {
    pub busy: String,
    pub sessions: String,
    pub remote_control: String,
    pub more_sessions: fn(usize) -> String,
}

impl PartialEq for UpdateRestartMessageCopy {
    fn eq(&self, other: &Self) -> bool {
        self.busy == other.busy
            && self.sessions == other.sessions
            && self.remote_control == other.remote_control
    }
}

impl Eq for UpdateRestartMessageCopy {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateRestartContent {
    pub intro: Option<String>,
    pub session_titles: Vec<String>,
    pub more_sessions: Option<String>,
    pub remote_control: Option<String>,
}

const SESSION_PREVIEW_LIMIT: usize = 3;

pub fn as_quit_confirm_details(value: Option<&serde_json::Value>) -> QuitConfirmDetails {
    let Some(object) = value.and_then(|v| v.as_object()) else {
        return QuitConfirmDetails { purpose: QuitConfirmPurpose::Quit, session_titles: Vec::new() };
    };
    let purpose = match object.get("purpose").and_then(|v| v.as_str()) {
        Some("update") => QuitConfirmPurpose::Update,
        Some("restart") => QuitConfirmPurpose::Restart,
        _ => QuitConfirmPurpose::Quit,
    };
    let session_titles = object
        .get("sessionTitles")
        .and_then(|v| v.as_array())
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    QuitConfirmDetails { purpose, session_titles }
}

pub fn update_restart_content(
    copy: &UpdateRestartMessageCopy,
    reasons: &[QuitBlockReason],
    session_titles: &[String],
) -> UpdateRestartContent {
    let remote_control = if reasons.contains(&QuitBlockReason::RemoteControl) {
        Some(copy.remote_control.clone())
    } else {
        None
    };
    if !session_titles.is_empty() {
        let preview: Vec<String> = session_titles.iter().take(SESSION_PREVIEW_LIMIT).cloned().collect();
        let hidden = session_titles.len().saturating_sub(SESSION_PREVIEW_LIMIT);
        return UpdateRestartContent {
            intro: Some(copy.sessions.clone()),
            session_titles: preview,
            more_sessions: if hidden > 0 { Some((copy.more_sessions)(hidden)) } else { None },
            remote_control,
        };
    }
    UpdateRestartContent {
        intro: if reasons.contains(&QuitBlockReason::Busy) { Some(copy.busy.clone()) } else { None },
        session_titles: Vec::new(),
        more_sessions: None,
        remote_control,
    }
}

pub fn update_restart_message(
    copy: &UpdateRestartMessageCopy,
    reasons: &[QuitBlockReason],
    session_titles: &[String],
) -> String {
    let content = update_restart_content(copy, reasons, session_titles);
    let mut parts: Vec<String> = Vec::new();
    if !content.session_titles.is_empty() {
        let mut preview: Vec<String> = content.session_titles.iter().map(|title| format!("• {title}")).collect();
        if let Some(more) = &content.more_sessions {
            preview.push(more.clone());
        }
        let mut lines: Vec<String> = Vec::new();
        if let Some(intro) = &content.intro {
            lines.push(intro.clone());
        }
        lines.extend(preview);
        parts.push(lines.join("\n"));
    } else if let Some(intro) = &content.intro {
        parts.push(intro.clone());
    }
    if let Some(remote) = &content.remote_control {
        parts.push(remote.clone());
    }
    parts.join("\n\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn copy() -> UpdateRestartMessageCopy {
        UpdateRestartMessageCopy {
            busy: "Busy".to_string(),
            sessions: "Active sessions".to_string(),
            remote_control: "Remote".to_string(),
            more_sessions: |count| format!("+{count}"),
        }
    }

    #[core::prelude::v1::test]
    fn parses_quit_details_defensively() {
        let parsed = as_quit_confirm_details(Some(&serde_json::json!({
            "purpose": "update", "sessionTitles": ["a", 2, "b"]
        })));
        assert_eq!(parsed.purpose, QuitConfirmPurpose::Update);
        assert_eq!(parsed.session_titles, vec!["a", "b"]);
        let none = as_quit_confirm_details(Some(&serde_json::json!(null)));
        assert_eq!(none.purpose, QuitConfirmPurpose::Quit);
        assert!(none.session_titles.is_empty());
    }

    #[core::prelude::v1::test]
    fn builds_content_and_message_for_sessions_and_reasons() {
        let titles: Vec<String> = (1..=5).map(|i| format!("S{i}")).collect();
        let content = update_restart_content(
            &copy(),
            &[QuitBlockReason::Busy, QuitBlockReason::RemoteControl],
            &titles,
        );
        assert_eq!(content.intro.as_deref(), Some("Active sessions"));
        assert_eq!(content.session_titles, vec!["S1", "S2", "S3"]);
        assert_eq!(content.more_sessions.as_deref(), Some("+2"));
        assert_eq!(content.remote_control.as_deref(), Some("Remote"));
        let message = update_restart_message(&copy(), &[QuitBlockReason::Busy], &titles);
        assert_eq!(message, "Active sessions\n• S1\n• S2\n• S3\n+2");
        let busy = update_restart_message(&copy(), &[QuitBlockReason::Busy, QuitBlockReason::RemoteControl], &[]);
        assert_eq!(busy, "Busy\n\nRemote");
        let quiet = update_restart_message(&copy(), &[], &[]);
        assert_eq!(quiet, "");
    }
}