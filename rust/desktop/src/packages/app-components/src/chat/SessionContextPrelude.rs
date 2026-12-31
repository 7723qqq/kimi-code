//! Port of `packages/app-components/src/chat/SessionContextPrelude.vue` (289 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::collections::BTreeSet;

use crate::packages::app_core::src::lib::formatTokens::format_tokens;
use crate::packages::app_i18n::src::i18n;

fn tr_en(key: &str) -> String {
    i18n::t(i18n::Locale::En, key).to_string()
}
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/SessionContextPrelude.vue";
pub const TS_LINES: usize = 289;

pub const TS_FUNCTIONS: &[&str] = &[
    "sections",
    "systemPreview",
    "toolsPreview",
    "filteredTools",
    "charsLabel",
    "toolSchema",
    "toggleSection",
    "toggleAllSections",
    "toggleTool",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PromptSection {
    pub index: usize,
    pub title: Option<String>,
    pub text: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ModelContextToolItem {
    pub name: String,
    pub description: String,
    pub raw: Value,
}

pub fn split_prompt_sections(system_prompt: &str) -> Vec<PromptSection> {
    let mut result = Vec::new();
    let mut title: Option<String> = None;
    let mut lines: Vec<&str> = Vec::new();
    let mut fenced = false;

    let push = |result: &mut Vec<PromptSection>, title: &Option<String>, lines: &[&str]| {
        let text = lines.join("\n").trim().to_string();
        if title.is_some() || !text.is_empty() {
            result.push(PromptSection { index: result.len(), title: title.clone(), text });
        }
    };

    for line in system_prompt.split('\n') {
        if line.trim_start().starts_with("```") {
            fenced = !fenced;
        }
        if !fenced && line.starts_with("# ") {
            push(&mut result, &title, &lines);
            title = Some(line[2..].trim().to_string());
            lines.clear();
        } else {
            lines.push(line);
        }
    }
    push(&mut result, &title, &lines);
    result
}

pub fn system_preview(sections: &[PromptSection]) -> String {
    sections
        .iter()
        .filter_map(|s| s.title.as_deref())
        .take(5)
        .collect::<Vec<_>>()
        .join(" · ")
}

pub fn tools_preview(tools: &[ModelContextToolItem]) -> String {
    let names: Vec<&str> = tools.iter().take(6).map(|t| t.name.as_str()).collect();
    if tools.len() > 6 {
        format!("{}, +{}", names.join(", "), tools.len() - 6)
    } else {
        names.join(", ")
    }
}

pub fn filter_tools<'a>(
    tools: &'a [ModelContextToolItem],
    query: &str,
) -> Vec<&'a ModelContextToolItem> {
    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return tools.iter().collect();
    }
    tools
        .iter()
        .filter(|tool| {
            tool.name.to_lowercase().contains(&needle)
                || tool.description.to_lowercase().contains(&needle)
        })
        .collect()
}

pub fn chars_label(count: usize) -> String {
    tr_en("inspector.debug.chars").replace("{n}", &format_tokens(count as u64))
}

pub fn tool_schema(tool: &ModelContextToolItem) -> String {
    serde_json::to_string_pretty(&tool.raw).unwrap_or_default()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionContextPreludeState {
    pub system_open: bool,
    pub tools_open: bool,
    pub open_sections: BTreeSet<usize>,
    pub open_tools: BTreeSet<String>,
    pub tool_query: String,
}

impl Default for SessionContextPreludeState {
    fn default() -> Self {
        let mut open_sections = BTreeSet::new();
        open_sections.insert(0);
        Self {
            system_open: false,
            tools_open: false,
            open_sections,
            open_tools: BTreeSet::new(),
            tool_query: String::new(),
        }
    }
}

impl SessionContextPreludeState {
    pub fn all_sections_open(&self, count: usize) -> bool {
        count > 0 && self.open_sections.len() >= count
    }

    pub fn toggle_section(&mut self, index: usize) {
        if !self.open_sections.remove(&index) {
            self.open_sections.insert(index);
        }
    }

    pub fn toggle_all_sections(&mut self, count: usize) {
        if self.all_sections_open(count) {
            self.open_sections.clear();
        } else {
            self.open_sections = (0..count).collect();
        }
    }

    pub fn toggle_tool(&mut self, name: &str) {
        if !self.open_tools.remove(name) {
            self.open_tools.insert(name.to_string());
        }
    }
}

pub fn session_context_prelude_el(
    system_prompt: &str,
    tools: &[ModelContextToolItem],
    locale: i18n::Locale,
    th: Theme,
) -> Div {
    let sections = split_prompt_sections(system_prompt);
    let sys_prev = system_preview(&sections);
    let tool_prev = tools_preview(tools);
    let chars = i18n::t(locale, "inspector.debug.chars")
        .replace("{n}", &format_tokens(system_prompt.len() as u64));
    div()
        .w_full()
        .max_w(px(READ_COL_W))
        .flex()
        .flex_col()
        .gap_1()
        .px(px(12.))
        .py(px(8.))
        .rounded(px(10.))
        .border(px(1.))
        .border_color(th.line)
        .bg(th.sidebar_bg)
        .text_size(px(12.))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_2()
                .child(div().flex_none().font_weight(FontWeight::MEDIUM).text_color(th.muted).child("System"))
                .child(div().flex_1().min_w_0().truncate().text_color(th.faint).child(sys_prev))
                .child(div().flex_none().text_color(th.faint).child(chars)),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_2()
                .child(div().flex_none().font_weight(FontWeight::MEDIUM).text_color(th.muted).child(format!("Tools ({})", tools.len())))
                .child(div().flex_1().min_w_0().truncate().text_color(th.faint).child(tool_prev)),
        )
}

pub fn filtered_tools<'a>(
    tools: &'a [ModelContextToolItem],
    query: &str,
) -> Vec<&'a ModelContextToolItem> {
    filter_tools(tools, query)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn splits_fenced_sections_and_filters_tools() {
        let prompt = "# Intro\nhello\n```md\n# NotHeading\n```\n# Rules\nkeep";
        let sections = split_prompt_sections(prompt);
        assert_eq!(sections.len(), 2);
        assert_eq!(sections[0].title.as_deref(), Some("Intro"));
        assert_eq!(sections[1].title.as_deref(), Some("Rules"));
        assert_eq!(system_preview(&sections), "Intro · Rules");

        let tools: Vec<ModelContextToolItem> = (0..8)
            .map(|i| ModelContextToolItem {
                name: format!("tool_{i}"),
                description: if i == 3 { "find files".into() } else { "other".into() },
                raw: json!({"name": format!("tool_{i}")}),
            })
            .collect();
        assert!(tools_preview(&tools).ends_with(", +2"));
        assert_eq!(filter_tools(&tools, "FILES").len(), 1);

        let mut state = SessionContextPreludeState::default();
        assert!(!state.all_sections_open(2));
        state.toggle_all_sections(2);
        assert!(state.all_sections_open(2));
        state.toggle_all_sections(2);
        assert!(state.open_sections.is_empty());
        assert_eq!(chars_label(12), "12 chars");
    }
}
