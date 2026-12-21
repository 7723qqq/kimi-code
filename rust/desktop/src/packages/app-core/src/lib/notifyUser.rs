use super::normalize_tool_name::normalizeToolName;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NotifyUserUpdate {
    pub title: String,
    pub message: String,
}

pub fn is_notify_user_tool(name: &str) -> bool {
    normalizeToolName(name) == "notifyuser"
}

fn strip_leading_markdown(line: &str) -> String {
    let trimmed = line.trim_start_matches(|ch: char| {
        ch.is_whitespace() || matches!(ch, '#' | '>' | '*' | '-')
    });
    trimmed.replace("**", "").trim().to_string()
}

pub fn parse_notify_user_args(arg: &str) -> NotifyUserUpdate {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(arg) else {
        return NotifyUserUpdate::default();
    };
    let Some(record) = value.as_object() else {
        return NotifyUserUpdate::default();
    };
    let message = record
        .get("message")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
    let title = record
        .get("title")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
    if !title.is_empty() {
        return NotifyUserUpdate { title, message };
    }
    let lines: Vec<&str> = message.split('\n').collect();
    let Some(first_index) = lines.iter().position(|line| !strip_leading_markdown(line).is_empty()) else {
        return NotifyUserUpdate::default();
    };
    let rest = lines[first_index + 1..].join("\n").trim().to_string();
    NotifyUserUpdate {
        title: strip_leading_markdown(lines[first_index]),
        message: if rest.is_empty() { message } else { rest },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn recognizes_notify_user_tool_names() {
        assert!(is_notify_user_tool("NotifyUser"));
        assert!(is_notify_user_tool("notifyuser"));
        assert!(!is_notify_user_tool("notify_user"));
        assert!(!is_notify_user_tool("bash"));
    }

    #[core::prelude::v1::test]
    fn prefers_explicit_title_and_derives_title_from_markdown_message() {
        let explicit = parse_notify_user_args(r#"{"title":"Done","message":" body "}"#);
        assert_eq!(explicit.title, "Done");
        assert_eq!(explicit.message, "body");

        let derived = parse_notify_user_args(r#"{"message":"\n## **Build** ok\n\nall **green**"}"#);
        assert_eq!(derived.title, "Build ok");
        assert_eq!(derived.message, "all **green**");

        let single = parse_notify_user_args(r#"{"message":"**Only title**"}"#);
        assert_eq!(single.title, "Only title");
        assert_eq!(single.message, "**Only title**");
        assert_eq!(parse_notify_user_args("not json").title, "");
        assert_eq!(parse_notify_user_args("[1,2]").message, "");
    }
}