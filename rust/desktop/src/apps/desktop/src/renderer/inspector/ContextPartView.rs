//! Port of `apps/desktop/src/renderer/inspector/ContextPartView.vue` (130 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;
use crate::apps::desktop::src::renderer::inspector::ContextItemDialog::{
    extract_tool_definition, ToolDefinitionView,
};

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/inspector/ContextPartView.vue";
pub const TS_LINES: usize = 130;

pub const TS_FUNCTIONS: &[&str] = &["copyLabelKey", "partToolDefinition", "textPartHeaderKey"];
pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub part: Value,
    pub role: Option<String>,
}

pub fn as_obj(value: &Value) -> Option<&serde_json::Map<String, Value>> {
    value.as_object()
}

pub fn copy(text: &str) -> String {
    text.to_string()
}

pub fn copy_label_key(copy_state: &str) -> &'static str {
    match copy_state {
        "copied" => "inspector.copied",
        "failed" => "inspector.copyFailed",
        _ => "inspector.copyPart",
    }
}

pub fn text_part_header_key(role: Option<&str>) -> &'static str {
    if role == Some("system") {
        "inspector.promptText"
    } else {
        "inspector.messageText"
    }
}

pub fn part_tool_definition(kind: &str, data: &Value) -> Option<(String, ToolDefinitionView)> {
    if kind != "definition" {
        return None;
    }
    let view = extract_tool_definition("definition", data)?;
    let name = data
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    Some((name, view))
}

pub fn context_part_view_el(props: &Props, copy_state: &str) -> gpui::AnyElement {
    use gpui::{div, prelude::*, px};
    let th = crate::packages::app_ui::src::theme::theme();
    let header = text_part_header_key(props.role.as_deref());
    div()
        .p(px(10.0))
        .rounded(px(8.0))
        .border_1()
        .border_color(th.line)
        .bg(th.bg)
        .flex()
        .flex_col()
        .gap(px(6.0))
        .child(
            div()
                .flex()
                .justify_between()
                .text_xs()
                .child(div().text_color(th.muted).child(header))
                .child(div().text_color(th.link).child(copy_label_key(copy_state))),
        )
        .child(
            div()
                .text_xs()
                .text_color(th.text)
                .child(props.part.to_string()),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn resolves_part_labels_and_definition_view() {
        assert_eq!(copy_label_key("idle"), "inspector.copyPart");
        assert_eq!(copy_label_key("copied"), "inspector.copied");
        assert_eq!(text_part_header_key(Some("system")), "inspector.promptText");
        assert_eq!(text_part_header_key(Some("user")), "inspector.messageText");
        let data = json!({ "name": "grep", "description": "search", "parameters": { "type": "object", "properties": {} } });
        let (name, view) = part_tool_definition("definition", &data).unwrap();
        assert_eq!(name, "grep");
        assert_eq!(view.description, "search");
        assert!(part_tool_definition("text", &data).is_none());
    }
}
