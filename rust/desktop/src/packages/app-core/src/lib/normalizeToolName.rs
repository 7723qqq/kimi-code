//! Port of `packages/app-core/src/lib/normalizeToolName.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

pub const TS_SOURCE: &str = "packages/app-core/src/lib/normalizeToolName.ts";
pub const TS_LINES: usize = 42;
pub const BROWSER_TOOL_NAME: &str = "mcp__desktop_browser__run";

pub const NAME_ALIASES: &[(&str, &str)] = &[
    ("multiedit", "multi_edit"),
    ("multiedits", "multi_edit"),
    ("shell", "bash"),
    ("run", "bash"),
    ("exec", "bash"),
    ("ripgrep", "grep"),
    ("rg", "grep"),
    ("find", "glob"),
    ("fetch", "web_fetch"),
    ("fetchurl", "web_fetch"),
    ("fetch_url", "web_fetch"),
    ("webfetch", "web_fetch"),
    ("url_fetch", "web_fetch"),
    ("urlfetch", "web_fetch"),
    ("list", "ls"),
    ("listdir", "ls"),
    ("list_dir", "ls"),
    ("todowrite", "todo"),
    ("todo_write", "todo"),
    ("todoread", "todo"),
    ("todolist", "todo"),
    ("todo_list", "todo"),
    ("agent", "task"),
    ("subagent", "task"),
    ("websearch", "search"),
    ("web_search", "search"),
    ("create_goal", "creategoal"),
    ("get_goal", "getgoal"),
    ("set_goal_budget", "setgoalbudget"),
    ("update_goal", "updategoal"),
    ("wait_for", "waitfor"),
    ("task_list", "tasklist"),
    ("task_output", "taskoutput"),
    ("task_stop", "taskstop"),
];

pub fn normalize_tool_name(name: &str) -> String {
    let trimmed = name.trim().to_lowercase();
    let mut lower = String::with_capacity(trimmed.len());
    let mut last_sep = false;
    for c in trimmed.chars() {
        if c.is_whitespace() || c == '-' {
            if !last_sep {
                lower.push('_');
                last_sep = true;
            }
        } else {
            lower.push(c);
            last_sep = false;
        }
    }
    NAME_ALIASES
        .iter()
        .find(|(k, _)| *k == lower)
        .map(|(_, v)| (*v).to_string())
        .unwrap_or(lower)
}

pub fn normalizeToolName(name: &str) -> String {
    normalize_tool_name(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn normalizes_names_and_aliases() {
        assert_eq!(normalize_tool_name("  Shell "), "bash");
        assert_eq!(normalize_tool_name("Multi-Edit"), "multi_edit");
        assert_eq!(normalize_tool_name("Task\tList"), "tasklist");
        assert_eq!(normalize_tool_name("cron_create"), "cron_create");
        assert_eq!(normalize_tool_name("cron-create"), "cron_create");
    }
}