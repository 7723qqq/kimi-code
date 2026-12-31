//! Port of `packages/app-components/src/settings/defaultToolsCatalog.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_core::src::api::types::AppToolCatalogEntry;

pub const TS_SOURCE: &str = "packages/app-components/src/settings/defaultToolsCatalog.ts";
pub const TS_LINES: usize = 109;

pub const TS_FUNCTIONS: &[&str] = &["defaultToolLabelKey", "groupDefaultTools"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DefaultToolGroup {
    pub id: &'static str,
    pub label_key: &'static str,
    pub tools: Vec<AppToolCatalogEntry>,
}

struct DefaultToolDefinition {
    name: &'static str,
    label_key: &'static str,
}

struct DefaultToolGroupDefinition {
    id: &'static str,
    label_key: &'static str,
    tools: &'static [DefaultToolDefinition],
}

const fn tool(name: &'static str, label_key: &'static str) -> DefaultToolDefinition {
    DefaultToolDefinition { name, label_key }
}

static DEFAULT_TOOL_GROUPS: &[DefaultToolGroupDefinition] = &[
    DefaultToolGroupDefinition {
        id: "file",
        label_key: "settings.defaultToolsGroupFile",
        tools: &[
            tool("Read", "settings.defaultToolsLabels.read"),
            tool("Write", "settings.defaultToolsLabels.write"),
            tool("Edit", "settings.defaultToolsLabels.edit"),
            tool("Glob", "settings.defaultToolsLabels.glob"),
            tool("Grep", "settings.defaultToolsLabels.grep"),
        ],
    },
    DefaultToolGroupDefinition {
        id: "shell",
        label_key: "settings.defaultToolsGroupShell",
        tools: &[
            tool("Bash", "settings.defaultToolsLabels.bash"),
            tool("TaskList", "settings.defaultToolsLabels.taskList"),
            tool("TaskOutput", "settings.defaultToolsLabels.taskOutput"),
            tool("TaskStop", "settings.defaultToolsLabels.taskStop"),
            tool("WaitFor", "settings.defaultToolsLabels.waitFor"),
        ],
    },
    DefaultToolGroupDefinition {
        id: "web",
        label_key: "settings.defaultToolsGroupWeb",
        tools: &[
            tool("WebSearch", "settings.defaultToolsLabels.webSearch"),
            tool("FetchURL", "settings.defaultToolsLabels.fetchUrl"),
        ],
    },
    DefaultToolGroupDefinition {
        id: "agent",
        label_key: "settings.defaultToolsGroupAgent",
        tools: &[
            tool("TodoList", "settings.defaultToolsLabels.todoList"),
            tool("ExitPlanMode", "settings.defaultToolsLabels.exitPlanMode"),
            tool("Agent", "settings.defaultToolsLabels.agent"),
            tool("AgentSwarm", "settings.defaultToolsLabels.agentSwarm"),
            tool("AskUserQuestion", "settings.defaultToolsLabels.askUserQuestion"),
            tool("Skill", "settings.defaultToolsLabels.skill"),
            tool("NotifyUser", "settings.defaultToolsLabels.notifyUser"),
        ],
    },
    DefaultToolGroupDefinition {
        id: "goal",
        label_key: "settings.defaultToolsGroupGoal",
        tools: &[
            tool("CreateGoal", "settings.defaultToolsLabels.createGoal"),
            tool("GetGoal", "settings.defaultToolsLabels.getGoal"),
            tool("SetGoalBudget", "settings.defaultToolsLabels.setGoalBudget"),
            tool("UpdateGoal", "settings.defaultToolsLabels.updateGoal"),
        ],
    },
    DefaultToolGroupDefinition {
        id: "cron",
        label_key: "settings.defaultToolsGroupCron",
        tools: &[
            tool("CronCreate", "settings.defaultToolsLabels.cronCreate"),
            tool("CronList", "settings.defaultToolsLabels.cronList"),
            tool("CronDelete", "settings.defaultToolsLabels.cronDelete"),
        ],
    },
    DefaultToolGroupDefinition {
        id: "tower",
        label_key: "settings.defaultToolsGroupTower",
        tools: &[tool("TowerExec", "settings.defaultToolsLabels.towerExec")],
    },
];

pub fn default_tool_label_key(name: &str) -> Option<&'static str> {
    DEFAULT_TOOL_GROUPS
        .iter()
        .flat_map(|group| group.tools.iter())
        .find(|tool| tool.name == name)
        .map(|tool| tool.label_key)
}

fn is_known_tool(name: &str) -> bool {
    default_tool_label_key(name).is_some()
}

pub fn group_default_tools(entries: &[AppToolCatalogEntry]) -> Vec<DefaultToolGroup> {
    let mut groups = Vec::new();
    for group in DEFAULT_TOOL_GROUPS {
        let tools: Vec<AppToolCatalogEntry> = group
            .tools
            .iter()
            .filter_map(|tool| {
                entries
                    .iter()
                    .find(|entry| entry.name == tool.name)
                    .cloned()
            })
            .collect();
        if !tools.is_empty() {
            groups.push(DefaultToolGroup { id: group.id, label_key: group.label_key, tools });
        }
    }
    let other: Vec<AppToolCatalogEntry> = entries
        .iter()
        .filter(|entry| !is_known_tool(&entry.name))
        .cloned()
        .collect();
    if !other.is_empty() {
        groups.push(DefaultToolGroup {
            id: "other",
            label_key: "settings.defaultToolsGroupOther",
            tools: other,
        });
    }
    groups
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str, source: &str) -> AppToolCatalogEntry {
        AppToolCatalogEntry { name: name.into(), source: source.into() }
    }

    #[core::prelude::v1::test]
    fn maps_label_keys_for_known_tools() {
        assert_eq!(default_tool_label_key("Read"), Some("settings.defaultToolsLabels.read"));
        assert_eq!(default_tool_label_key("TowerExec"), Some("settings.defaultToolsLabels.towerExec"));
        assert_eq!(default_tool_label_key("Unknown"), None);
    }

    #[core::prelude::v1::test]
    fn groups_entries_in_definition_order_and_collects_other() {
        let entries = vec![
            entry("Grep", "builtin"),
            entry("UnknownOne", "mcp"),
            entry("WebSearch", "builtin"),
            entry("Read", "builtin"),
            entry("TowerExec", "builtin"),
            entry("UnknownTwo", "skill"),
        ];
        let groups = group_default_tools(&entries);
        let ids: Vec<&str> = groups.iter().map(|group| group.id).collect();
        assert_eq!(ids, vec!["file", "web", "tower", "other"]);
        let file_names: Vec<&str> = groups[0].tools.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(file_names, vec!["Read", "Grep"]);
        assert_eq!(groups[1].label_key, "settings.defaultToolsGroupWeb");
        assert_eq!(groups[3].label_key, "settings.defaultToolsGroupOther");
        let other_names: Vec<&str> = groups[3].tools.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(other_names, vec!["UnknownOne", "UnknownTwo"]);
        assert!(group_default_tools(&[]).is_empty());
        let known_only = group_default_tools(&[entry("Bash", "builtin")]);
        assert_eq!(known_only.len(), 1);
        assert_eq!(known_only[0].id, "shell");
    }
}
