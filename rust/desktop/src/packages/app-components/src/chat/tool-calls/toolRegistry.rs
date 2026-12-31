//! Port of `packages/app-components/src/chat/tool-calls/toolRegistry.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use crate::packages::app_core::src::client::types::ToolCall;
use crate::packages::app_core::src::lib::normalize_tool_name::{normalizeToolName, BROWSER_TOOL_NAME};
use serde_json::Value;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/tool-calls/toolRegistry.ts";
pub const TS_LINES: usize = 86;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ToolRenderer {
    Agent, Advisor, AskUser, Bash, Edit, Generic, Browser, Cron, Glob, Goal, Grep, McpAuthorization,
    NotifyUser, Plan, Read, Skill, Swarm, Todo, WaitFor, BackgroundTask, WebFetch, SelectTools,
}

impl ToolRenderer {
    pub fn component_name(self) -> &'static str {
        match self {
            Self::Agent => "AgentTool", Self::Advisor => "AdvisorTool", Self::AskUser => "AskUserTool", Self::Bash => "BashTool",
            Self::Edit => "EditTool", Self::Generic => "GenericTool", Self::Browser => "BrowserTool", Self::Cron => "CronTool",
            Self::Glob => "GlobTool", Self::Goal => "GoalTool", Self::Grep => "GrepTool", Self::McpAuthorization => "McpAuthorizationTool",
            Self::NotifyUser => "NotifyUserTool", Self::Plan => "PlanTool", Self::Read => "ReadTool", Self::Skill => "SkillTool",
            Self::Swarm => "SwarmTool", Self::Todo => "TodoTool", Self::WaitFor => "WaitForTool", Self::BackgroundTask => "BackgroundTaskTool",
            Self::WebFetch => "WebFetchTool", Self::SelectTools => "SelectToolsTool",
        }
    }
}

fn is_truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().map(|v| v != 0.0 && !v.is_nan()).unwrap_or(true),
        Value::String(s) => !s.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

pub fn is_browser_tool(tool: &ToolCall) -> bool {
    tool.name == BROWSER_TOOL_NAME
}

pub fn resolve_tool_renderer(tool: &ToolCall, notify_user_enabled: Option<bool>) -> ToolRenderer {
    if tool.mcpAuth.is_some() {
        return ToolRenderer::McpAuthorization;
    }
    if is_browser_tool(tool) {
        return ToolRenderer::Browser;
    }
    match normalizeToolName(&tool.name).as_str() {
        "bash" => ToolRenderer::Bash,
        "read" => ToolRenderer::Read,
        "edit" | "write" | "multi_edit" => ToolRenderer::Edit,
        "grep" | "search" => ToolRenderer::Grep,
        "glob" | "ls" => ToolRenderer::Glob,
        "web_fetch" => ToolRenderer::WebFetch,
        "todo" => ToolRenderer::Todo,
        "task" => ToolRenderer::Agent,
        "agentswarm" => ToolRenderer::Swarm,
        "askuserquestion" => ToolRenderer::AskUser,
        "exitplanmode" => ToolRenderer::Plan,
        "creategoal" | "getgoal" | "setgoalbudget" | "updategoal" => ToolRenderer::Goal,
        "waitfor" => ToolRenderer::WaitFor,
        "tasklist" | "taskoutput" | "taskstop" => ToolRenderer::BackgroundTask,
        "croncreate" | "cronlist" | "crondelete" => ToolRenderer::Cron,
        "notifyuser" => if tool.status == "error" || notify_user_enabled == Some(false) { ToolRenderer::Generic } else { ToolRenderer::NotifyUser },
        "skill" => ToolRenderer::Skill,
        "advisor" => ToolRenderer::Advisor,
        "select_tools" => ToolRenderer::SelectTools,
        _ => ToolRenderer::Generic,
    }
}

pub fn render_tool_call_el(
    tool: &ToolCall,
    open: bool,
    notify_user_enabled: Option<bool>,
    locale: crate::packages::app_i18n::src::i18n::Locale,
    th: crate::prelude::Theme,
    toggle_btn: Option<crate::prelude::AnyElement>,
) -> crate::prelude::Div {
    if !tool.media.path.is_empty() || !tool.media.url.is_empty() {
        return super::MediaTool::media_tool_el(tool, open, th, toggle_btn);
    }
    match resolve_tool_renderer(tool, notify_user_enabled) {
        ToolRenderer::Agent => super::AgentTool::agent_tool_el(tool, open, None, th, toggle_btn),
        ToolRenderer::Advisor => super::AdvisorTool::advisor_tool_el(tool, open, th, toggle_btn),
        ToolRenderer::AskUser => super::AskUserTool::ask_user_tool_el(tool, open, locale, th, toggle_btn),
        ToolRenderer::Bash => super::BashTool::bash_tool_el(tool, open, th, toggle_btn),
        ToolRenderer::Edit => super::EditTool::edit_tool_el(tool, open, th, toggle_btn),
        ToolRenderer::Browser => super::BrowserTool::browser_tool_el(tool, open, None, th, toggle_btn),
        ToolRenderer::Cron => super::CronTool::cron_tool_el(tool, open, locale, th, toggle_btn),
        ToolRenderer::Glob => super::GlobTool::glob_tool_el(tool, open, th, toggle_btn),
        ToolRenderer::Goal => super::GoalTool::goal_tool_el(tool, open, th, toggle_btn),
        ToolRenderer::Grep => super::GrepTool::grep_tool_el(tool, open, th, toggle_btn),
        ToolRenderer::McpAuthorization => {
            let server = tool
                .mcpAuth
                .as_ref()
                .map(|m| m.server_name())
                .unwrap_or(tool.name.as_str());
            super::McpAuthorizationTool::mcp_authorization_tool_el(tool, server, &tool.status, false, th, Vec::new())
        }
        ToolRenderer::NotifyUser => super::NotifyUserTool::notify_user_tool_el(tool, open, th, toggle_btn),
        ToolRenderer::Plan => super::PlanTool::plan_tool_el(tool, open, locale, th, toggle_btn),
        ToolRenderer::Read => super::ReadTool::read_tool_el(tool, open, th, toggle_btn),
        ToolRenderer::Skill => super::SkillTool::skill_tool_el(tool, open, th, toggle_btn),
        ToolRenderer::Swarm => super::SwarmTool::swarm_tool_el(tool, open, th, toggle_btn),
        ToolRenderer::Todo => super::TodoTool::todo_tool_el(tool, open, th, toggle_btn),
        ToolRenderer::WaitFor => super::WaitForTool::wait_for_tool_el(tool, open, locale, th, toggle_btn),
        ToolRenderer::BackgroundTask => super::BackgroundTaskTool::background_task_tool_el(tool, open, th, toggle_btn),
        ToolRenderer::WebFetch => super::WebFetchTool::web_fetch_tool_el(tool, open, th, toggle_btn),
        ToolRenderer::SelectTools => super::SelectToolsTool::select_tools_tool_el(tool, open, locale, th, toggle_btn),
        ToolRenderer::Generic => super::GenericTool::generic_tool_el(tool, open, locale, th, toggle_btn),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::app_core::src::client::types::{McpAuthCard, McpAuthRequest};

    fn tool(name: &str) -> ToolCall {
        let mut t = ToolCall::default();
        t.name = name.into();
        t
    }

    #[core::prelude::v1::test]
    fn resolves_renderer_for_tool_names_and_flags() {
        assert_eq!(resolve_tool_renderer(&tool("shell"), None), ToolRenderer::Bash);
        assert_eq!(resolve_tool_renderer(&tool("edit"), None), ToolRenderer::Edit);
        assert_eq!(resolve_tool_renderer(&tool("multi_edit"), None), ToolRenderer::Edit);
        assert_eq!(resolve_tool_renderer(&tool("rg"), None), ToolRenderer::Grep);
        assert_eq!(resolve_tool_renderer(&tool("find"), None), ToolRenderer::Glob);
        assert_eq!(resolve_tool_renderer(&tool("task"), None), ToolRenderer::Agent);
        assert_eq!(resolve_tool_renderer(&tool("mcp__desktop_browser__run"), None), ToolRenderer::Browser);
        assert_eq!(resolve_tool_renderer(&tool("random"), None), ToolRenderer::Generic);
        let mut notify = tool("notifyuser");
        assert_eq!(resolve_tool_renderer(&notify, None), ToolRenderer::NotifyUser);
        assert_eq!(resolve_tool_renderer(&notify, Some(false)), ToolRenderer::Generic);
        notify.status = "error".into();
        assert_eq!(resolve_tool_renderer(&notify, None), ToolRenderer::Generic);
        let mut auth = tool("read");
        auth.mcpAuth = Some(McpAuthCard::Waiting {
            serverName: "srv".into(),
            request: McpAuthRequest {
                serverName: "srv".into(),
                waitId: "w1".into(),
                authorizationUrl: "https://auth.example.com/x".into(),
                expiresAt: 1_700_000_000_000.0,
            },
        });
        assert_eq!(resolve_tool_renderer(&auth, None), ToolRenderer::McpAuthorization);
        assert_eq!(ToolRenderer::SelectTools.component_name(), "SelectToolsTool");
    }
}