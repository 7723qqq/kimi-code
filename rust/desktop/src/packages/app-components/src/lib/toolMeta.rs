//! Port of packages/app-components/src/lib/toolMeta.ts.
//! Label/summary/chip helpers live in app-core `toolText`; this module mirrors
//! the icon glyph mapping and icon-name resolution.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::packages::app_core::src::lib::computer_use_tool_name::computerUseToolName;
use crate::packages::app_core::src::lib::normalize_tool_name::normalizeToolName;

const TOOL_GLYPH: &[(&str, &str)] = &[
    ("read", "file-text"),
    ("bash", "terminal"),
    ("edit", "pencil"),
    ("multi_edit", "pencil"),
    ("write", "file-plus"),
    ("grep", "search"),
    ("search", "search"),
    ("glob", "glob"),
    ("ls", "folder"),
    ("web_fetch", "globe"),
    ("todo", "check-list"),
    ("task", "sparkles"),
    ("agentswarm", "sparkles"),
    ("askuserquestion", "help-circle"),
    ("exitplanmode", "file-text"),
    ("creategoal", "target"),
    ("getgoal", "target"),
    ("setgoalbudget", "target"),
    ("updategoal", "target"),
    ("waitfor", "clock"),
    ("tasklist", "list"),
    ("taskoutput", "file-text"),
    ("taskstop", "stop"),
    ("croncreate", "calendar-schedule"),
    ("cronlist", "calendar-todo"),
    ("crondelete", "calendar-close"),
    ("notifyuser", "bell"),
    ("skill", "bolt"),
];

pub fn tool_icon_name(name: &str) -> &'static str {
    if computerUseToolName(name).is_some() {
        return "device-desktop";
    }
    let key = normalizeToolName(name);
    if let Some((_, icon)) = TOOL_GLYPH.iter().find(|(tool, _)| *tool == key) {
        return icon;
    }
    if name.trim().to_lowercase().contains("skill") {
        return "bolt";
    }
    "tool"
}

#[cfg(test)]
mod tests {
    use super::tool_icon_name;

    #[core::prelude::v1::test]
    fn maps_known_tools_and_fallbacks() {
        assert_eq!(tool_icon_name("read"), "file-text");
        assert_eq!(tool_icon_name("MultiEdit"), "pencil");
        assert_eq!(tool_icon_name("web_fetch"), "globe");
        assert_eq!(tool_icon_name("mcp__custom_skill_runner"), "bolt");
        assert_eq!(tool_icon_name("something_else"), "tool");
    }

    #[core::prelude::v1::test]
    fn uses_desktop_glyph_for_computer_use_tools() {
        assert_eq!(tool_icon_name("mcp__kimi-cu__click"), "device-desktop");
        assert_eq!(tool_icon_name("mcp__plugin-kimi-cu_mac__scroll"), "device-desktop");
        assert_eq!(tool_icon_name("mcp__kimi-cu__"), "tool");
    }
}