//! Port of `packages/app-components/src/chat/tool-calls/McpAuthorizationTool.vue` (131 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_core::src::client::mcp_auth_card::is_mcp_authorization_url;
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/tool-calls/McpAuthorizationTool.vue";
pub const TS_LINES: usize = 131;

pub const TS_FUNCTIONS: &[&str] = &["serverLabel", "effectivePhase", "canOpenAuthUrl", "showErrorDetails"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub tool: Value,
}

pub fn copy_link(url: &str, copy: &mut impl FnMut(&str) -> bool) -> bool {
    copy(url)
}

pub fn open_page(url: &str, expires_at: f64, now_ms: f64, open: &mut impl FnMut(&str)) -> bool {
    if can_open_auth_url(url, expires_at, now_ms) {
        open(url);
        true
    } else {
        false
    }
}

pub fn server_label(server_name: &str) -> String {
    if let Some(rest) = server_name.strip_prefix("plugin-") {
        if let Some((_, after)) = rest.split_once(':') {
            return after.to_string();
        }
    }
    server_name.to_string()
}

pub fn effective_phase<'a>(card_phase: &'a str, expired: bool) -> &'a str {
    if expired {
        "expired"
    } else {
        card_phase
    }
}

pub fn can_open_auth_url(url: &str, expires_at: f64, now_ms: f64) -> bool {
    expires_at > now_ms && is_mcp_authorization_url(url)
}

pub fn show_error_details(phase: &str, has_output: bool) -> bool {
    has_output && matches!(phase, "failed" | "reconnectFailed")
}

pub fn mcp_authorization_tool_el(
    tool: &crate::packages::app_core::src::client::types::ToolCall,
    server_name: &str,
    phase: &str,
    expired: bool,
    th: Theme,
    actions: Vec<AnyElement>,
) -> Div {
    let label = server_label(server_name);
    let eff = effective_phase(phase, expired);
    let color = match eff {
        "failed" | "reconnectFailed" | "expired" => th.danger,
        "waiting" => th.warning,
        "authorized" | "ok" => th.success,
        _ => th.muted,
    };
    let mut card = div()
        .rounded(px(8.))
        .border(px(1.))
        .border_color(th.line)
        .bg(th.surface)
        .p(px(10.))
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .child(div().text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(th.text).child(label))
                .child(div().text_size(px(11.)).text_color(color).child(eff.to_string())),
        );
    if show_error_details(eff, !tool.output.is_empty()) {
        card = card.child(super::OutputPanel::output_panel_el(&tool.output, "", th));
    }
    if !actions.is_empty() {
        let mut foot = div().flex().flex_row().justify_end().gap(px(6.));
        for act in actions {
            foot = foot.child(act);
        }
        card = card.child(foot);
    }
    card
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn strips_plugin_prefix_and_gates_auth_url_expiry() {
        assert_eq!(server_label("plugin-foo:bar"), "bar");
        assert_eq!(server_label("github"), "github");
        assert_eq!(effective_phase("waiting", true), "expired");
        assert!(can_open_auth_url("https://example.com/oauth", 2000.0, 1000.0));
        assert!(!can_open_auth_url("https://example.com/oauth", 500.0, 1000.0));
        assert!(!can_open_auth_url("javascript:alert(1)", 2000.0, 1000.0));
        assert!(show_error_details("failed", true));
        assert!(!show_error_details("waiting", true));
    }
}
