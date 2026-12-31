//! Port of `packages/app-components/src/chat/NotificationCard.vue` (382 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::collections::{BTreeSet, HashMap};

use crate::prelude::*;
use crate::packages::app_core::src::client::task_notification::{
    clean_notification_rest, compact_notification_output_path, format_notification_duration,
    notification_status, notification_variant, split_notification_wall_time,
    stock_notification_display,
};
use crate::packages::app_core::src::client::types::{
    TaskNotification, TaskNotificationAnswerValue, TaskNotificationOutputFile,
    TaskNotificationOutputPreview, TaskNotificationQuestionAnswer,
};
use crate::packages::app_i18n::src::i18n::{t, Locale};

pub const TS_SOURCE: &str = "packages/app-components/src/chat/NotificationCard.vue";
pub const TS_LINES: usize = 382;

pub const TS_FUNCTIONS: &[&str] = &[
    "keyOf",
    "isOpen",
    "toggleOpen",
    "isSubagentNotification",
    "isQuestionReceipt",
    "leadingIcon",
    "senderLabel",
    "senderShortLabel",
    "variantOf",
    "isWarningNotice",
    "toolStatusOf",
    "statusLabel",
    "wallTimeMsOf",
    "durationText",
    "customTitle",
    "subjectText",
    "fullDescriptionText",
    "formatBytes",
    "previewCaption",
    "hasPreview",
    "previewLines",
    "detailRows",
    "detailPanelTitle",
    "detailPanelMeta",
    "canExpand",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DetailRow {
    pub key: String,
    pub label: String,
    pub value: String,
    pub mono: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub items: Vec<Value>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NotificationOpenState {
    pub open_keys: BTreeSet<String>,
}

impl NotificationOpenState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_open(&self, notification: &TaskNotification, index: usize) -> bool {
        self.open_keys.contains(&key_of(notification, index))
    }

    pub fn toggle_open(&mut self, notification: &TaskNotification, index: usize) {
        let key = key_of(notification, index);
        if !self.open_keys.remove(&key) {
            self.open_keys.insert(key);
        }
    }
}

pub fn key_of(notification: &TaskNotification, index: usize) -> String {
    if !notification.id.is_empty() {
        format!("{}#{index}", notification.id)
    } else {
        format!("ntf-{index}")
    }
}

pub fn notification_from_value(value: &Value) -> Option<TaskNotification> {
    let object = value.as_object()?;
    let output_file = object.get("outputFile").and_then(Value::as_object).map(|file| {
        TaskNotificationOutputFile {
            path: file.get("path").and_then(Value::as_str).unwrap_or("").to_string(),
            bytes: file.get("bytes").and_then(Value::as_f64).unwrap_or(0.0),
        }
    });
    let output_preview = object.get("outputPreview").and_then(Value::as_object).map(|preview| {
        TaskNotificationOutputPreview {
            text: preview.get("text").and_then(Value::as_str).unwrap_or("").to_string(),
            bytes: preview.get("bytes").and_then(Value::as_f64).unwrap_or(0.0),
            truncated: preview.get("truncated").and_then(Value::as_bool).unwrap_or(false),
        }
    });
    let question_answer = object.get("questionAnswer").and_then(Value::as_object).map(|answer| {
        let mut answers = HashMap::new();
        if let Some(map) = answer.get("answers").and_then(Value::as_object) {
            for (key, value) in map {
                let answer_value = match value {
                    Value::String(text) => TaskNotificationAnswerValue::Text(text.clone()),
                    _ => TaskNotificationAnswerValue::True,
                };
                answers.insert(key.clone(), answer_value);
            }
        }
        TaskNotificationQuestionAnswer {
            answers,
            note: answer.get("note").and_then(Value::as_str).unwrap_or("").to_string(),
        }
    });
    Some(TaskNotification {
        id: object.get("id").and_then(Value::as_str).unwrap_or("").to_string(),
        r#type: object.get("type").and_then(Value::as_str).unwrap_or("").to_string(),
        sourceKind: object.get("sourceKind").and_then(Value::as_str).unwrap_or("").to_string(),
        sourceId: object.get("sourceId").and_then(Value::as_str).unwrap_or("").to_string(),
        agentId: object.get("agentId").and_then(Value::as_str).unwrap_or("").to_string(),
        title: object.get("title").and_then(Value::as_str).unwrap_or("").to_string(),
        severity: object.get("severity").and_then(Value::as_str).unwrap_or("").to_string(),
        body: object.get("body").and_then(Value::as_str).unwrap_or("").to_string(),
        outputFile: output_file,
        outputPreview: output_preview,
        questionAnswer: question_answer,
        raw: object.get("raw").and_then(Value::as_str).unwrap_or("").to_string(),
        createdAt: object.get("createdAt").and_then(Value::as_str).unwrap_or("").to_string(),
    })
}

fn split_lines(text: &str) -> Vec<String> {
    text.split('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line).to_string())
        .collect()
}

pub fn is_subagent_notification(notification: &TaskNotification) -> bool {
    notification.sourceKind == "subagent" || !notification.agentId.is_empty()
}

pub fn is_question_receipt(notification: &TaskNotification) -> bool {
    notification.questionAnswer.is_some()
        || (notification.sourceId.starts_with("question-")
            && notification_status(&notification.r#type) == "killed")
}

pub fn leading_icon(notification: &TaskNotification) -> &'static str {
    if is_subagent_notification(notification) { "robot" } else { "terminal" }
}

pub fn sender_label(notification: &TaskNotification, locale: Locale) -> String {
    let key = if is_subagent_notification(notification) {
        "conversation.notification.sentBy.subagent"
    } else {
        "conversation.notification.sentBy.task"
    };
    t(locale, key).to_string()
}

pub fn sender_short_label(notification: &TaskNotification, locale: Locale) -> String {
    let key = if is_subagent_notification(notification) {
        "conversation.notification.senderShort.subagent"
    } else {
        "conversation.notification.senderShort.task"
    };
    t(locale, key).to_string()
}

pub fn variant_of(notification: &TaskNotification) -> &'static str {
    notification_variant(notification)
}

pub fn is_warning_notice(notification: &TaskNotification) -> bool {
    variant_of(notification) == "warn" && notification_status(&notification.r#type) != "killed"
}

pub fn tool_status_of(notification: &TaskNotification) -> &'static str {
    let status = notification_status(&notification.r#type);
    if status == "killed" {
        return "cancelled";
    }
    if variant_of(notification) == "err" {
        return "error";
    }
    "ok"
}

pub fn status_label(notification: &TaskNotification, locale: Locale) -> String {
    if let Some(stock) = stock_notification_display(&notification.title, &notification.body, &notification.r#type) {
        if stock.userStopped == Some(true) {
            return t(locale, "conversation.notification.userStopped").to_string();
        }
    }
    let key = format!(
        "conversation.notification.statusTitle.{}",
        notification_status(&notification.r#type)
    );
    t(locale, &key).to_string()
}

pub fn wall_time_ms_of(notification: &TaskNotification) -> Option<u64> {
    if let Some(stock) = stock_notification_display(&notification.title, &notification.body, &notification.r#type) {
        if let Some(wall) = stock.wallTimeMs {
            return Some(wall);
        }
    }
    split_notification_wall_time(&notification.body).wallTimeMs
}

pub fn duration_text(notification: &TaskNotification, locale: Locale) -> String {
    let ms = wall_time_ms_of(notification).map(|value| value as f64);
    format_notification_duration(ms, locale.as_str())
}

pub fn custom_title(notification: &TaskNotification) -> String {
    if crate::packages::app_core::src::client::task_notification::is_stock_notification_title(&notification.title) {
        String::new()
    } else {
        notification.title.trim().to_string()
    }
}

pub fn subject_text(notification: &TaskNotification) -> String {
    if let Some(stock) = stock_notification_display(&notification.title, &notification.body, &notification.r#type) {
        return stock.description;
    }
    let title = custom_title(notification);
    let content = split_notification_wall_time(&notification.body).content;
    let first_line = split_lines(content)
        .first()
        .map(|line| line.trim().to_string())
        .unwrap_or_default();
    if !title.is_empty() && !first_line.is_empty() && title != first_line {
        format!("{title} · {first_line}")
    } else if !title.is_empty() {
        title
    } else {
        first_line
    }
}

pub fn full_description_text(notification: &TaskNotification) -> String {
    if let Some(stock) = stock_notification_display(&notification.title, &notification.body, &notification.r#type) {
        let rest = clean_notification_rest(stock.rest.as_deref()).unwrap_or_default();
        return [stock.description, rest]
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join("\n");
    }
    let title = custom_title(notification);
    let content = split_notification_wall_time(&notification.body).content.trim().to_string();
    if !title.is_empty() && !content.is_empty() && title != content {
        format!("{title}\n{content}")
    } else if !title.is_empty() {
        title
    } else {
        content
    }
}

pub fn format_bytes(bytes: f64) -> String {
    if bytes < 1024.0 {
        format!("{bytes} B")
    } else if bytes < 1024.0 * 1024.0 {
        format!("{:.1} KB", bytes / 1024.0)
    } else {
        format!("{:.1} MB", bytes / 1024.0 / 1024.0)
    }
}

pub fn preview_caption(notification: &TaskNotification, locale: Locale) -> String {
    let Some(preview) = notification.outputPreview.as_ref() else {
        return String::new();
    };
    let mut parts = Vec::new();
    if preview.truncated {
        parts.push(t(locale, "conversation.notification.outputTruncated").to_string());
    }
    if let Some(bytes) = preview.bytes() {
        parts.push(format_bytes(bytes));
    }
    parts.join(" · ")
}

pub fn has_preview(notification: &TaskNotification, locale: Locale) -> bool {
    notification.outputPreview.as_ref().is_some_and(|preview| {
        !preview.text.is_empty() || !preview_caption(notification, locale).is_empty()
    })
}

pub fn preview_lines(notification: &TaskNotification) -> Vec<String> {
    match notification.outputPreview.as_ref() {
        Some(preview) if !preview.text.is_empty() => split_lines(&preview.text),
        _ => Vec::new(),
    }
}

pub fn detail_rows(notification: &TaskNotification, locale: Locale) -> Vec<DetailRow> {
    let mut rows = Vec::new();
    let stock = stock_notification_display(&notification.title, &notification.body, &notification.r#type);
    let full_desc = full_description_text(notification);
    let has_output_file = notification.outputFile.is_some();
    let preview_present = has_preview(notification, locale);
    let full_desc_len = full_desc.chars().count();
    if !full_desc.is_empty()
        && (stock.is_none()
            || full_desc.contains('\n')
            || full_desc_len > 48
            || (!has_output_file && !preview_present))
    {
        rows.push(DetailRow {
            key: "description".into(),
            label: t(locale, "tools.waitfor.field.description").to_string(),
            value: full_desc,
            mono: false,
        });
    }
    if let Some(stock) = stock.as_ref() {
        if let Some(reason) = stock.reason.as_ref().filter(|reason| !reason.is_empty()) {
            rows.push(DetailRow {
                key: "reason".into(),
                label: t(locale, "tools.bgTask.field.reason").to_string(),
                value: reason.clone(),
                mono: false,
            });
        }
    }
    if !notification.sourceId.is_empty() {
        rows.push(DetailRow {
            key: "sourceId".into(),
            label: t(locale, "conversation.notification.taskIdLabel").to_string(),
            value: notification.sourceId.clone(),
            mono: true,
        });
    }
    if let Some(wall_ms) = wall_time_ms_of(notification) {
        rows.push(DetailRow {
            key: "elapsed".into(),
            label: t(locale, "tools.browser.detail.facts.elapsed").to_string(),
            value: format!("{:.2}s", wall_ms as f64 / 1000.0),
            mono: true,
        });
    }
    if !notification.createdAt.is_empty() {
        rows.push(DetailRow {
            key: "createdAt".into(),
            label: t(locale, "conversation.notification.timeLabel").to_string(),
            value: notification.createdAt.clone(),
            mono: true,
        });
    }
    if let Some(file) = notification.outputFile.as_ref().filter(|file| !file.path.is_empty()) {
        let size = file.bytes().map(|bytes| format!(" ({})", format_bytes(bytes))).unwrap_or_default();
        rows.push(DetailRow {
            key: "outputPath".into(),
            label: t(locale, "tools.bgTask.field.output_path").to_string(),
            value: format!("{}{size}", file.path),
            mono: true,
        });
    }
    rows
}

pub fn detail_panel_title(notification: &TaskNotification, locale: Locale) -> String {
    if notification.outputFile.is_some() {
        t(locale, "conversation.notification.outputFileLabel").to_string()
    } else {
        sender_short_label(notification, locale)
    }
}

pub fn detail_panel_meta(notification: &TaskNotification) -> String {
    let Some(file) = notification.outputFile.as_ref() else {
        return String::new();
    };
    let mut parts = vec![compact_notification_output_path(&file.path)];
    if let Some(bytes) = file.bytes() {
        parts.push(format_bytes(bytes));
    }
    parts.join(" · ")
}

pub fn can_expand(notification: &TaskNotification, locale: Locale) -> bool {
    !detail_rows(notification, locale).is_empty()
        || notification.outputFile.is_some()
        || has_preview(notification, locale)
}

pub fn notification_classes(
    notification: &TaskNotification,
    index: usize,
    state: &NotificationOpenState,
) -> Vec<String> {
    let question = is_question_receipt(notification);
    let mut classes = vec!["ntn".to_string(), variant_of(notification).to_string()];
    if question {
        classes.push("question".to_string());
    }
    if !question && state.is_open(notification, index) {
        classes.push("open".to_string());
    }
    classes
}

impl Props {
    pub fn notifications(&self) -> Vec<TaskNotification> {
        self.items.iter().filter_map(notification_from_value).collect()
    }

    pub fn notification_card_el(&self, content: impl IntoElement) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(content)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn notification(source_kind: &str) -> TaskNotification {
        TaskNotification {
            id: "n1".into(),
            r#type: "task.completed".into(),
            sourceKind: source_kind.into(),
            sourceId: "task-1".into(),
            agentId: if source_kind == "subagent" { "agent-1".into() } else { String::new() },
            title: "Custom title".into(),
            severity: "info".into(),
            body: "Wall time: 1.5 seconds\nSecond line".into(),
            outputFile: Some(TaskNotificationOutputFile { path: "/tmp/a/b/output.log".into(), bytes: 2048.0 }),
            outputPreview: Some(TaskNotificationOutputPreview { text: "line1\nline2".into(), bytes: 512.0, truncated: true }),
            questionAnswer: None,
            raw: String::new(),
            createdAt: "2026-01-02T03:04:05Z".into(),
        }
    }

    #[core::prelude::v1::test]
    fn classifies_subagents_questions_and_variants() {
        let task = notification("task");
        assert!(!is_subagent_notification(&task));
        assert_eq!(leading_icon(&task), "terminal");
        let subagent = notification("subagent");
        assert!(is_subagent_notification(&subagent));
        assert_eq!(leading_icon(&subagent), "robot");
        assert!(!is_question_receipt(&task));
        let mut question = task.clone();
        question.questionAnswer = Some(TaskNotificationQuestionAnswer::default());
        assert!(is_question_receipt(&question));
        let mut killed = task.clone();
        killed.r#type = "question.killed".into();
        killed.sourceId = "question-1".into();
        assert!(is_question_receipt(&killed));
        assert_eq!(variant_of(&task), "ok");
        let mut failed = task.clone();
        failed.r#type = "task.failed".into();
        assert_eq!(variant_of(&failed), "err");
        assert_eq!(tool_status_of(&failed), "error");
        assert_eq!(tool_status_of(&task), "ok");
        let mut killed_task = task.clone();
        killed_task.r#type = "task.killed".into();
        assert_eq!(variant_of(&killed_task), "warn");
        assert!(!is_warning_notice(&killed_task));
        assert_eq!(tool_status_of(&killed_task), "cancelled");
        let mut warned = task.clone();
        warned.r#type = "task.info".into();
        warned.severity = "warning".into();
        assert_eq!(variant_of(&warned), "warn");
        assert!(is_warning_notice(&warned));
    }

    #[core::prelude::v1::test]
    fn formats_subjects_descriptions_and_durations() {
        let task = notification("task");
        assert_eq!(subject_text(&task), "Custom title · Second line");
        assert_eq!(full_description_text(&task), "Custom title\nSecond line");
        assert_eq!(duration_text(&task, Locale::En), "1s");
        assert_eq!(wall_time_ms_of(&task), Some(1500));
        assert_eq!(status_label(&task, Locale::En), "Completed");
        assert_eq!(sender_label(&task, Locale::En), "From background (Bash)");
        assert_eq!(sender_short_label(&task, Locale::Zh), "后台 Agent".replace("Agent", "Bash"));
        let stock = TaskNotification {
            title: "Background process completed".into(),
            body: "Wall time: 2 seconds\nBuild done completed. Reason: clean".into(),
            ..notification("task")
        };
        assert_eq!(custom_title(&stock), "");
        assert_eq!(subject_text(&stock), "Build done");
        assert_eq!(full_description_text(&stock), "Build done");
        assert_eq!(duration_text(&stock, Locale::En), "2s");
        assert_eq!(status_label(&stock, Locale::En), "Completed");
    }

    #[core::prelude::v1::test]
    fn formats_bytes_previews_and_detail_rows() {
        assert_eq!(format_bytes(512.0), "512 B");
        assert_eq!(format_bytes(1536.0), "1.5 KB");
        assert_eq!(format_bytes(2.0 * 1024.0 * 1024.0), "2.0 MB");
        let task = notification("task");
        assert_eq!(preview_caption(&task, Locale::En), format!("{} · 512 B", t(Locale::En, "conversation.notification.outputTruncated")));
        assert!(has_preview(&task, Locale::En));
        assert_eq!(preview_lines(&task), vec!["line1", "line2"]);
        let rows = detail_rows(&task, Locale::En);
        let keys: Vec<&str> = rows.iter().map(|row| row.key.as_str()).collect();
        assert_eq!(keys, vec!["description", "sourceId", "elapsed", "createdAt", "outputPath"]);
        assert_eq!(rows[2].value, "1.50s");
        assert_eq!(rows[4].value, "/tmp/a/b/output.log (2.0 KB)");
        assert_eq!(detail_panel_title(&task, Locale::En), "Output log");
        assert_eq!(detail_panel_meta(&task), "b/output.log · 2.0 KB");
        assert!(can_expand(&task, Locale::En));
        let empty = TaskNotification::default();
        assert_eq!(detail_panel_title(&empty, Locale::En), "Background Bash");
        assert_eq!(detail_panel_meta(&empty), "");
        assert!(!can_expand(&empty, Locale::En));
    }

    #[core::prelude::v1::test]
    fn tracks_open_keys_and_builds_card_classes() {
        let task = notification("task");
        let mut state = NotificationOpenState::new();
        assert!(!state.is_open(&task, 0));
        state.toggle_open(&task, 0);
        assert!(state.is_open(&task, 0));
        assert_eq!(notification_classes(&task, 0, &state), vec!["ntn", "ok", "open"]);
        state.toggle_open(&task, 0);
        assert!(!state.is_open(&task, 0));
        assert_eq!(key_of(&task, 0), "n1#0");
        let empty = TaskNotification::default();
        assert_eq!(key_of(&empty, 3), "ntf-3");
        let mut question = task.clone();
        question.questionAnswer = Some(TaskNotificationQuestionAnswer::default());
        state.toggle_open(&question, 1);
        assert_eq!(notification_classes(&question, 1, &state), vec!["ntn", "ok", "question"]);
    }

    #[core::prelude::v1::test]
    fn parses_json_notifications() {
        let props = Props {
            items: vec![json!({
                "id": "n9",
                "type": "task.completed",
                "sourceKind": "task",
                "sourceId": "s1",
                "title": "Done",
                "body": "All set",
                "outputFile": { "path": "/tmp/out.txt", "bytes": 10 },
                "outputPreview": { "text": "hi", "bytes": 2, "truncated": true }
            })],
        };
        let items = props.notifications();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].title, "Done");
        assert_eq!(items[0].outputFile.as_ref().unwrap().path, "/tmp/out.txt");
        assert!(items[0].outputPreview.as_ref().unwrap().truncated);
        assert_eq!(items[0].r#type, "task.completed");
    }
}
