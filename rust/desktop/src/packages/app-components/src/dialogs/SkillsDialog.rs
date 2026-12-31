//! Port of `packages/app-components/src/dialogs/SkillsDialog.vue` (168 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_core::src::api::types::AppSkill;
use crate::packages::app_core::src::lib::slash_commands::{
    format_skill_source_label, skill_directory_name, skill_source_kind, SKILL_COMMAND_PREFIX,
};
use crate::packages::app_i18n::src::i18n::{t, Locale};
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/dialogs/SkillsDialog.vue";
pub const TS_LINES: usize = 168;

pub const TS_FUNCTIONS: &[&str] = &[
    "skillCommand",
    "canRevealSkill",
    "matchesQuery",
    "entries",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub fn skill_command(source: &str, name: &str) -> String {
    if source == "builtin" {
        format!("/{name}")
    } else {
        format!("/{SKILL_COMMAND_PREFIX}{name}")
    }
}

pub fn can_reveal_skill(source: &str, path: &str) -> bool {
    !path.is_empty() && source != "builtin"
}

pub fn matches_query(
    query: &str,
    name: &str,
    command: &str,
    description: &str,
    source_label: &str,
) -> bool {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return true;
    }
    [name, command, description, source_label]
        .iter()
        .any(|val| val.to_lowercase().contains(&q))
}

pub fn has_known_source_kind(source: &str) -> bool {
    skill_source_kind(Some(source)).is_some()
}

pub fn skills_dialog_el(entries: &[SkillEntry], query: &str, th: Theme) -> Div {
    let mut dialog = div()
        .rounded(px(18.))
        .shadow(crate::packages::app_ui::src::theme::sheet_shadow())
        .border(px(1.))
        .border_color(th.line)
        .bg(th.surface)
        .p(px(16.))
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(
            div()
                .rounded(px(8.))
                .bg(th.sunken)
                .px(px(10.))
                .py(px(6.))
                .text_size(px(12.))
                .text_color(if query.is_empty() { th.faint } else { th.text })
                .child(if query.is_empty() { "Search skills…" } else { query }.to_string()),
        );
    for entry in entries {
        dialog = dialog.child(
            div()
                .rounded(px(8.))
                .border(px(1.))
                .border_color(th.line)
                .bg(th.surface)
                .px(px(10.))
                .py(px(6.))
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(div().text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(th.text).child(entry.command.clone()))
                .child(div().text_size(px(11.)).text_color(th.muted).truncate().child(entry.skill.description.clone())),
        );
    }
    dialog
}

#[derive(Clone, Debug, PartialEq)]
pub struct SkillEntry {
    pub skill: AppSkill,
    pub command: String,
    pub source_label: Option<String>,
    pub can_reveal: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum SkillsDialogEvent {
    Close,
    SelectSkill { cmd: String, skill: AppSkill },
}

pub trait SkillsDialogHost {
    fn reveal_in_folder(&mut self, path: &str);
}

#[derive(Clone, Debug, Default)]
pub struct DesktopSkillsDialogHost {
    pub last_revealed: Option<String>,
}

impl SkillsDialogHost for DesktopSkillsDialogHost {
    fn reveal_in_folder(&mut self, path: &str) {
        self.last_revealed = Some(path.to_string());
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SkillsDialogState {
    pub open: bool,
    pub skills: Vec<AppSkill>,
    pub locale: Locale,
    pub query: String,
    pub events: Vec<SkillsDialogEvent>,
}

impl Default for SkillsDialogState {
    fn default() -> Self {
        Self {
            open: false,
            skills: Vec::new(),
            locale: Locale::En,
            query: String::new(),
            events: Vec::new(),
        }
    }
}

impl SkillsDialogState {
    pub fn new(open: bool, skills: Vec<AppSkill>, locale: Locale) -> Self {
        Self {
            open,
            skills,
            locale,
            query: String::new(),
            events: Vec::new(),
        }
    }

    pub fn sync_props(&mut self, open: bool, skills: Vec<AppSkill>, locale: Locale) {
        let was_open = self.open;
        self.open = open;
        self.skills = skills;
        self.locale = locale;
        if open && !was_open {
            self.query.clear();
        }
    }

    pub fn entries(&self) -> Vec<SkillEntry> {
        let mut entries: Vec<SkillEntry> = self
            .skills
            .iter()
            .map(|skill| {
                let kind = skill_source_kind(Some(&skill.source));
                let workspace_label = skill_directory_name(
                    (!skill.workspaceDir.is_empty()).then_some(skill.workspaceDir.as_str()),
                );
                let translate = |key: &str| t(self.locale, key).to_string();
                let source_label =
                    format_skill_source_label(kind, workspace_label.as_deref(), &translate);
                let command = skill_command(&skill.source, &skill.name);
                SkillEntry {
                    skill: skill.clone(),
                    command,
                    source_label,
                    can_reveal: can_reveal_skill(&skill.source, &skill.path),
                }
            })
            .collect();
        let q = self.query.trim().to_lowercase();
        if !q.is_empty() {
            entries.retain(|entry| {
                matches_query(
                    &q,
                    &entry.skill.name,
                    &entry.command,
                    &entry.skill.description,
                    entry.source_label.as_deref().unwrap_or(""),
                )
            });
        }
        entries
    }

    pub fn select_skill(&mut self, entry: &SkillEntry) {
        self.events.push(SkillsDialogEvent::SelectSkill {
            cmd: entry.command.clone(),
            skill: entry.skill.clone(),
        });
    }

    pub fn reveal_skill(&mut self, host: &mut dyn SkillsDialogHost, entry: &SkillEntry) -> bool {
        if !can_reveal_skill(&entry.skill.source, &entry.skill.path) {
            return false;
        }
        host.reveal_in_folder(&entry.skill.path);
        true
    }

    pub fn close(&mut self) {
        self.events.push(SkillsDialogEvent::Close);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Host {
        revealed: Vec<String>,
    }

    impl SkillsDialogHost for Host {
        fn reveal_in_folder(&mut self, path: &str) {
            self.revealed.push(path.to_string());
        }
    }

    fn skill(name: &str, source: &str, path: &str, desc: &str) -> AppSkill {
        AppSkill {
            name: name.into(),
            description: desc.into(),
            path: path.into(),
            source: source.into(),
            workspaceDir: "/work/app".into(),
        }
    }

    #[core::prelude::v1::test]
    fn builds_skill_command_and_filters_case_insensitively() {
        assert_eq!(skill_command("builtin", "help"), "/help");
        assert_eq!(skill_command("user", "review"), "/skill:review");
        assert!(!can_reveal_skill("builtin", "/x"));
        assert!(can_reveal_skill("user", "/x"));
        assert!(matches_query("REV", "review", "/skill:review", "", ""));
        assert!(!matches_query("zzz", "review", "/skill:review", "desc", "user"));
    }

    #[core::prelude::v1::test]
    fn builds_filters_selects_and_reveals_skill_entries() {
        let mut state = SkillsDialogState::new(
            true,
            vec![
                skill("help", "builtin", "", "Help text"),
                skill("review", "user", "/skills/review/SKILL.md", "Review changes"),
            ],
            Locale::En,
        );
        let entries = state.entries();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].command, "/help");
        assert!(!entries[0].can_reveal);
        assert_eq!(entries[1].command, "/skill:review");
        assert!(entries[1].can_reveal);
        assert!(entries[1].source_label.is_some());
        state.query = "REVIEW".into();
        let filtered = state.entries();
        assert_eq!(filtered.len(), 1);
        state.select_skill(&filtered[0]);
        assert!(matches!(state.events.last(), Some(SkillsDialogEvent::SelectSkill { cmd, .. }) if cmd == "/skill:review"));

        let mut host = Host { revealed: Vec::new() };
        assert!(state.reveal_skill(&mut host, &filtered[0]));
        assert_eq!(host.revealed, vec!["/skills/review/SKILL.md".to_string()]);
        assert!(!state.reveal_skill(&mut host, &entries[0]));

        state.sync_props(false, Vec::new(), Locale::Zh);
        assert!(!state.open);
        state.sync_props(true, Vec::new(), Locale::Zh);
        assert_eq!(state.query, "");
        state.close();
        assert_eq!(state.events.last(), Some(&SkillsDialogEvent::Close));
    }
}
