//! Port of `packages/app-client/src/lib/composerSubmit.ts` (460 lines).
//!
//! Complete submit-plan classifier and composer submit decision builder,
//! mirroring every slash/skill/plugin/builtin/prompt branch of the TS module.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

use crate::packages::app_client::src::client::attachments_to_content::PromptAttachment;
use crate::packages::app_client::src::lib::quoteSelection::rewrite_inline_links_for_submit;
use crate::packages::app_composer::src::model::inlineLinks::{
    remove_attachment_links, strip_attachment_links,
};
use crate::packages::app_composer::src::model::positionMapping::SkillMentionRef;
use crate::packages::app_core::src::lib::slash_commands::{
    build_slash_items_with_modes, default_skill_path, match_slash_item, mode_command_for,
    normalize_slash_alias, parse_slash, skill_identity, skill_ref_matches, strip_skill_prefix,
    SlashBuildOptions, SlashCommand, SlashPluginCommand, SlashSkillInput, SkillRef,
    SKILL_COMMAND_PREFIX,
};

pub const TS_SOURCE: &str = "packages/app-client/src/lib/composerSubmit.ts";
pub const TS_LINES: usize = 460;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SubmitAssembly {
    pub prompt_attachments: Vec<PromptAttachment>,
    pub file_att_ids: Vec<String>,
    pub media_att_ids: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SubmitSkill {
    pub name: String,
    pub description: String,
    pub source: Option<String>,
    pub path: Option<String>,
}

impl SubmitSkill {
    pub fn as_ref(&self) -> SkillRef {
        SkillRef { name: self.name.clone(), path: self.path.clone() }
    }
    pub fn as_slash_skill(&self) -> SlashSkillInput {
        SlashSkillInput {
            name: self.name.clone(),
            description: self.description.clone(),
            source: self.source.clone(),
            path: self.path.clone(),
            workspace_dir: None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SubmitKindInput {
    pub text: String,
    pub blocked: bool,
    pub assembly: SubmitAssembly,
    pub skill_mentions: Vec<SkillMentionRef>,
    pub skills: Vec<SubmitSkill>,
    pub skills_loaded: bool,
    pub working: bool,
    pub running: bool,
    pub queue_length: f64,
    pub goal_mode: bool,
    pub tower_enabled: bool,
    pub tower_available: Option<bool>,
    pub tower_active: Option<bool>,
    pub extra_builtins: Vec<SlashCommand>,
    pub plugin_commands: Vec<SlashPluginCommand>,
    pub plan_enabled: Option<bool>,
    pub swarm_enabled: Option<bool>,
    pub goal_enabled: Option<bool>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SubmitDecisionInput {
    pub base: SubmitKindInput,
    pub rewritten: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum SubmitKind {
    Noop,
    Mode { mode: String, bare_mode_command: String },
    MultiSkillActivation { skills: Vec<SkillRef> },
    SkillActivation { skill_name: String, skill_path: Option<String> },
    SkillCommand { cmd_token: String, matched: SlashCommand },
    PluginCommand { cmd_token: String, plugin_id: String, command_name: String },
    InvalidCommand { cmd_token: String },
    DisabledCommand { cmd_token: String },
    BuiltinCommand { cmd_token: String, raw_length: Option<usize>, no_args: bool },
    PromptCommand { cmd_token: String, raw_length: Option<usize>, target: String },
    UnresolvedSkillCommand { cmd_token: String },
    Submit,
}

#[derive(Clone, Debug, PartialEq)]
pub enum SubmitDecision {
    Noop,
    Mode {
        mode: String,
        history_text: String,
    },
    SkillActivation {
        cmd: String,
        skill_name: String,
        skill_path: Option<String>,
        restore_text: String,
        attachments: Vec<PromptAttachment>,
        history_text: String,
    },
    SkillCommand {
        cmd: String,
        skill_name: String,
        restore_text: String,
        attachments: Vec<PromptAttachment>,
        history_text: String,
    },
    PluginCommand {
        cmd: String,
        plugin_id: String,
        command_name: String,
        args: Option<String>,
        restore_text: String,
        history_text: String,
    },
    PromptCommand {
        cmd: String,
        target: String,
        attachments: Vec<PromptAttachment>,
        restore_text: String,
        history_text: String,
        edit_text: String,
    },
    BuiltinCommand {
        cmd: String,
        leave: bool,
        history_text: String,
        restore_text: String,
        edit_text: Option<String>,
    },
    InvalidCommand {
        cmd: String,
    },
    DisabledCommand {
        cmd: String,
    },
    UnresolvedSkillCommand {
        cmd: String,
        restore_text: String,
        attachments: Vec<PromptAttachment>,
        history_text: String,
    },
    MultiSkillActivation {
        text: String,
        skills: Vec<SkillRef>,
        restore_text: String,
        edit_text: String,
        attachments: Vec<PromptAttachment>,
        history_text: String,
    },
    Submit {
        text: String,
        restore_text: String,
        edit_text: String,
        attachments: Vec<PromptAttachment>,
        history_text: String,
    },
}

const COMMAND_CONTROLS: &[(&str, &[&str])] = &[
    ("/plan", &["on", "off", "clear"]),
    ("/swarm", &["on", "off"]),
    ("/goal", &["pause", "resume", "cancel", "status"]),
    ("/btw", &[]),
];

fn leaves(cmd_token: &str) -> bool {
    cmd_token == "/new" || cmd_token == "/clear"
}

fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}

fn slice_utf16(text: &str, start: usize) -> String {
    let units: Vec<u16> = text.encode_utf16().collect();
    if start >= units.len() {
        return String::new();
    }
    String::from_utf16_lossy(&units[start..])
}

pub fn command_needs_project_trust(command: &str) -> bool {
    let Some(parsed) = parse_slash(command) else { return false };
    leaves(&parsed.cmd)
        || parsed.cmd == "/compact"
        || (parsed.cmd == "/tower"
            && matches!(parsed.arg.trim(), "status" | "teardown"))
}

pub fn is_session_bound_submit(decision: &SubmitDecision) -> bool {
    matches!(
        decision,
        SubmitDecision::Submit { .. }
            | SubmitDecision::MultiSkillActivation { .. }
            | SubmitDecision::SkillActivation { .. }
            | SubmitDecision::SkillCommand { .. }
            | SubmitDecision::UnresolvedSkillCommand { .. }
            | SubmitDecision::PromptCommand { .. }
            | SubmitDecision::BuiltinCommand { leave: true, .. }
    )
}

fn command_controls(cmd: &str) -> Option<&'static [&'static str]> {
    COMMAND_CONTROLS
        .iter()
        .find(|(name, _)| *name == cmd)
        .map(|(_, controls)| *controls)
}

pub fn decide_submit_kind(input: &SubmitKindInput) -> SubmitKind {
    let trimmed = input.text.as_str();
    if trimmed.is_empty() && input.assembly.prompt_attachments.is_empty() {
        return SubmitKind::Noop;
    }

    let bare_text = remove_attachment_links(trimmed);
    let bare_mode_command = bare_text.trim().to_string();

    let raw_command = parse_slash(&bare_text).map(|parsed| parsed.cmd);
    let command = raw_command.as_deref().map(normalize_slash_alias);
    let control_arg = match raw_command.as_deref() {
        Some(raw) => bare_text
            .trim()
            .get(raw.len()..)
            .unwrap_or("")
            .trim()
            .to_string(),
        None => String::new(),
    };
    let plan_control_allowed =
        command.as_deref() == Some("/plan") && matches!(control_arg.as_str(), "off" | "clear");
    let swarm_control_allowed = command.as_deref() == Some("/swarm") && control_arg == "off";
    let goal_control_allowed = command.as_deref() == Some("/goal")
        && (matches!(control_arg.as_str(), "pause" | "cancel" | "status" | "replace" | "next")
            || control_arg.starts_with("replace ")
            || control_arg.starts_with("next "));
    let tower_exit_allowed = command.as_deref() == Some("/tower") && control_arg == "off";
    let tower_command_allowed = tower_exit_allowed
        || (command.as_deref() == Some("/tower")
            && ((control_arg.is_empty() && input.tower_active == Some(true))
                || matches!(control_arg.as_str(), "status" | "teardown")));
    if (command.as_deref() == Some("/plan")
        && input.plan_enabled == Some(false)
        && !plan_control_allowed)
        || (command.as_deref() == Some("/swarm")
            && input.swarm_enabled == Some(false)
            && !swarm_control_allowed)
        || (command.as_deref() == Some("/goal")
            && input.goal_enabled == Some(false)
            && !goal_control_allowed)
        || (command.as_deref() == Some("/tower")
            && input.tower_enabled
            && input.tower_available == Some(false)
            && !tower_command_allowed)
    {
        return SubmitKind::DisabledCommand { cmd_token: command.unwrap() };
    }

    if let Some(bare_mode) = mode_command_for(&bare_mode_command) {
        return SubmitKind::Mode {
            mode: bare_mode.to_string(),
            bare_mode_command,
        };
    }

    if !trimmed.is_empty() {
        let extra_token: Option<&str> = bare_mode_command
            .split_whitespace()
            .next()
            .filter(|token| token.starts_with('/') && token.len() > 1);
        let extra = extra_token.and_then(|token| {
            input
                .extra_builtins
                .iter()
                .find(|item| item.name == token)
                .cloned()
        });
        let raw_cmd_token: Option<String> = extra
            .as_ref()
            .map(|item| item.name.clone())
            .or_else(|| parse_slash(&bare_text).map(|parsed| parsed.cmd));
        let cmd_token: Option<String> = raw_cmd_token.as_deref().map(normalize_slash_alias);
        let matched: Option<SlashCommand> = extra.clone().or_else(|| {
            cmd_token.as_deref().and_then(|cmd_token| {
                let skills: Vec<SlashSkillInput> =
                    input.skills.iter().map(SubmitSkill::as_slash_skill).collect();
                let items = build_slash_items_with_modes(
                    &skills,
                    &SlashBuildOptions {
                        tower_enabled: input.tower_enabled || tower_exit_allowed,
                        extra_builtins: input.extra_builtins.clone(),
                        plugin_commands: input.plugin_commands.clone(),
                    },
                    input.plan_enabled != Some(false) || plan_control_allowed,
                    input.swarm_enabled != Some(false) || swarm_control_allowed,
                    input.goal_enabled != Some(false) || goal_control_allowed,
                );
                match_slash_item(&items, cmd_token)
            })
        });
        let stale_skill_pill = input.skill_mentions.len() == 1
            && input.skills_loaded
            && !input.skills.iter().any(|skill| {
                let mention = &input.skill_mentions[0];
                skill_ref_matches(
                    &skill.as_ref(),
                    &SkillRef {
                        name: mention.name.clone(),
                        path: if mention.path.is_empty() {
                            None
                        } else {
                            Some(mention.path.clone())
                        },
                    },
                )
            });
        let multi_activatable = input.skill_mentions.len() >= 2
            && (!input.skills_loaded
                || input.skill_mentions.iter().all(|mention| {
                    input.skills.iter().any(|skill| {
                        skill_ref_matches(
                            &skill.as_ref(),
                            &SkillRef {
                                name: mention.name.clone(),
                                path: if mention.path.is_empty() {
                                    None
                                } else {
                                    Some(mention.path.clone())
                                },
                            },
                        )
                    })
                }));
        let skill_prefix = format!("/{}", SKILL_COMMAND_PREFIX);
        let cmd_has_skill_prefix = cmd_token
            .as_deref()
            .map(|token| token.starts_with(&skill_prefix))
            .unwrap_or(false);
        if multi_activatable && matched.is_none() && !cmd_has_skill_prefix {
            if input.blocked {
                return SubmitKind::Noop;
            }
            let skill_refs: Vec<SkillRef> = input.skills.iter().map(SubmitSkill::as_ref).collect();
            let mut seen: Vec<String> = Vec::new();
            let mut activated: Vec<SkillRef> = Vec::new();
            for mention in &input.skill_mentions {
                let path = if !mention.path.is_empty() {
                    Some(mention.path.clone())
                } else {
                    default_skill_path(&skill_refs, &mention.name)
                };
                let candidate = SkillRef { name: mention.name.clone(), path };
                let key = skill_identity(&candidate);
                if seen.contains(&key) {
                    continue;
                }
                seen.push(key);
                activated.push(candidate);
            }
            return SubmitKind::MultiSkillActivation { skills: activated };
        }
        if input.skill_mentions.len() == 1
            && !stale_skill_pill
            && !input.working
            && !input.running
            && input.queue_length == 0.0
            && matched.is_none()
            && !input.goal_mode
        {
            if input.blocked {
                return SubmitKind::Noop;
            }
            let mention = &input.skill_mentions[0];
            return SubmitKind::SkillActivation {
                skill_name: mention.name.clone(),
                skill_path: if mention.path.is_empty() {
                    None
                } else {
                    Some(mention.path.clone())
                },
            };
        }

        if let (Some(raw_cmd_token), Some(cmd_token), Some(matched)) =
            (raw_cmd_token.as_deref(), cmd_token.as_deref(), matched.as_ref())
        {
            if matched.is_plugin_command && matched.plugin_id.is_some() && matched.command_name.is_some() {
                if input.blocked {
                    return SubmitKind::Noop;
                }
                return SubmitKind::PluginCommand {
                    cmd_token: cmd_token.to_string(),
                    plugin_id: matched.plugin_id.clone().unwrap(),
                    command_name: matched.command_name.clone().unwrap(),
                };
            }
            if matched.is_skill {
                if input.blocked {
                    return SubmitKind::Noop;
                }
                return SubmitKind::SkillCommand {
                    cmd_token: cmd_token.to_string(),
                    matched: matched.clone(),
                };
            }
            let raw_length = utf16_len(raw_cmd_token);
            if matched.no_args {
                if !slice_utf16(&bare_mode_command, raw_length).trim().is_empty() {
                    return SubmitKind::InvalidCommand { cmd_token: cmd_token.to_string() };
                }
                return SubmitKind::BuiltinCommand {
                    cmd_token: cmd_token.to_string(),
                    raw_length: Some(raw_length),
                    no_args: true,
                };
            }
            let argument = slice_utf16(trimmed, raw_length).trim().to_string();
            let is_goal_prefix_control = cmd_token == "/goal"
                && (argument == "replace"
                    || argument.starts_with("replace ")
                    || argument == "next"
                    || argument.starts_with("next "));
            if !argument.is_empty()
                && !is_goal_prefix_control
                && command_controls(cmd_token).is_some()
                && !command_controls(cmd_token).unwrap().contains(&argument.as_str())
            {
                if input.blocked {
                    return SubmitKind::Noop;
                }
                return SubmitKind::PromptCommand {
                    cmd_token: cmd_token.to_string(),
                    raw_length: Some(raw_length),
                    target: if cmd_token == "/btw" { "side" } else { "main" }.to_string(),
                };
            }
            return SubmitKind::BuiltinCommand {
                cmd_token: cmd_token.to_string(),
                raw_length: Some(raw_length),
                no_args: false,
            };
        }

        if cmd_has_skill_prefix {
            if input.blocked {
                return SubmitKind::Noop;
            }
            return SubmitKind::UnresolvedSkillCommand {
                cmd_token: cmd_token.unwrap(),
            };
        }
    }

    if input.blocked {
        return SubmitKind::Noop;
    }
    SubmitKind::Submit
}

pub fn decide_composer_submit(input: &SubmitDecisionInput) -> SubmitDecision {
    let plan = decide_submit_kind(&input.base);
    let trimmed = input.base.text.as_str();
    let rewritten = input.rewritten.as_str();
    let attachments = input.base.assembly.prompt_attachments.clone();
    let history_text = |trimmed: &str, rewritten: &str| -> String {
        if !trimmed.is_empty() && remove_attachment_links(trimmed).trim().is_empty() {
            String::new()
        } else {
            strip_attachment_links(rewritten, None)
        }
    };
    match plan {
        SubmitKind::Noop => SubmitDecision::Noop,
        SubmitKind::Mode { mode, bare_mode_command } => {
            SubmitDecision::Mode { mode, history_text: bare_mode_command }
        }
        SubmitKind::MultiSkillActivation { skills } => SubmitDecision::MultiSkillActivation {
            text: rewrite_inline_links_for_submit(rewritten).trim().to_string(),
            skills,
            restore_text: trimmed.to_string(),
            edit_text: rewritten.to_string(),
            attachments,
            history_text: history_text(trimmed, rewritten),
        },
        SubmitKind::SkillActivation { skill_name, skill_path } => SubmitDecision::SkillActivation {
            cmd: format!(
                "/{}{} {}",
                SKILL_COMMAND_PREFIX,
                skill_name,
                rewrite_inline_links_for_submit(rewritten).trim()
            ),
            skill_name,
            skill_path,
            restore_text: trimmed.to_string(),
            attachments,
            history_text: history_text(trimmed, rewritten),
        },
        SubmitKind::SkillCommand { cmd_token, matched } => {
            let arg = rewrite_inline_links_for_submit(&slice_utf16(rewritten, cmd_token.len()))
                .trim()
                .to_string();
            SubmitDecision::SkillCommand {
                cmd: if arg.is_empty() {
                    cmd_token.clone()
                } else {
                    format!("{} {}", cmd_token, arg)
                },
                skill_name: strip_skill_prefix(&matched.name),
                restore_text: trimmed.to_string(),
                attachments,
                history_text: history_text(trimmed, rewritten),
            }
        }
        SubmitKind::PluginCommand { cmd_token, plugin_id, command_name } => {
            let arg = rewrite_inline_links_for_submit(&slice_utf16(rewritten, cmd_token.len()))
                .trim()
                .to_string();
            SubmitDecision::PluginCommand {
                cmd: if arg.is_empty() {
                    cmd_token.clone()
                } else {
                    format!("{} {}", cmd_token, arg)
                },
                plugin_id,
                command_name,
                args: if arg.is_empty() { None } else { Some(arg) },
                restore_text: trimmed.to_string(),
                history_text: history_text(trimmed, rewritten),
            }
        }
        SubmitKind::InvalidCommand { cmd_token } => {
            SubmitDecision::InvalidCommand { cmd: cmd_token }
        }
        SubmitKind::DisabledCommand { cmd_token } => {
            SubmitDecision::DisabledCommand { cmd: cmd_token }
        }
        SubmitKind::BuiltinCommand { cmd_token, raw_length, no_args } => {
            if no_args {
                return SubmitDecision::BuiltinCommand {
                    cmd: cmd_token.clone(),
                    leave: leaves(&cmd_token),
                    history_text: cmd_token,
                    restore_text: trimmed.to_string(),
                    edit_text: None,
                };
            }
            let slice_len = raw_length.unwrap_or(cmd_token.len());
            let raw_arg = rewrite_inline_links_for_submit(&slice_utf16(trimmed, slice_len))
                .trim()
                .to_string();
            let cmd = strip_attachment_links(
                &if raw_arg.is_empty() {
                    cmd_token.clone()
                } else {
                    format!("{} {}", cmd_token, raw_arg)
                },
                None,
            );
            SubmitDecision::BuiltinCommand {
                cmd,
                leave: leaves(&cmd_token),
                history_text: strip_attachment_links(trimmed, None),
                restore_text: trimmed.to_string(),
                edit_text: Some(
                    strip_attachment_links(&slice_utf16(trimmed, slice_len), None)
                        .trim()
                        .to_string(),
                ),
            }
        }
        SubmitKind::PromptCommand { cmd_token, raw_length, target } => {
            let slice_len = raw_length.unwrap_or(cmd_token.len());
            let prompt_text = rewrite_inline_links_for_submit(&slice_utf16(rewritten, slice_len))
                .trim()
                .to_string();
            SubmitDecision::PromptCommand {
                cmd: format!("{} {}", cmd_token, prompt_text),
                target,
                attachments,
                restore_text: trimmed.to_string(),
                history_text: history_text(trimmed, rewritten),
                edit_text: slice_utf16(rewritten, slice_len).trim().to_string(),
            }
        }
        SubmitKind::UnresolvedSkillCommand { cmd_token } => {
            let arg = rewrite_inline_links_for_submit(&slice_utf16(rewritten, cmd_token.len()))
                .trim()
                .to_string();
            SubmitDecision::UnresolvedSkillCommand {
                cmd: if arg.is_empty() {
                    cmd_token.clone()
                } else {
                    format!("{} {}", cmd_token, arg)
                },
                restore_text: trimmed.to_string(),
                attachments,
                history_text: history_text(trimmed, rewritten),
            }
        }
        SubmitKind::Submit => SubmitDecision::Submit {
            text: rewrite_inline_links_for_submit(rewritten).trim().to_string(),
            restore_text: trimmed.to_string(),
            edit_text: rewritten.to_string(),
            attachments,
            history_text: history_text(trimmed, rewritten),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base(text: &str) -> SubmitKindInput {
        SubmitKindInput { text: text.to_string(), ..SubmitKindInput::default() }
    }

    #[core::prelude::v1::test]
    fn classifies_commands_modes_and_skills() {
        assert_eq!(decide_submit_kind(&base("")), SubmitKind::Noop);
        assert_eq!(decide_submit_kind(&base("/plan")), SubmitKind::Mode {
            mode: "plan".to_string(),
            bare_mode_command: "/plan".to_string(),
        });
        let builtin = decide_submit_kind(&base("/compact now"));
        assert!(
            matches!(&builtin, SubmitKind::BuiltinCommand { ref cmd_token, no_args: false, .. } if cmd_token == "/compact"),
            "unexpected kind: {:?}",
            builtin
        );
        assert_eq!(decide_submit_kind(&base("/new extra")), SubmitKind::InvalidCommand { cmd_token: "/new".to_string() });
        assert!(matches!(decide_submit_kind(&base("/reset")), SubmitKind::BuiltinCommand { ref cmd_token, .. } if cmd_token == "/clear"));
        let prompt_cmd = decide_submit_kind(&base("/plan make a plan"));
        assert!(matches!(prompt_cmd, SubmitKind::PromptCommand { target, .. } if target == "main"));
        let skill = SkillMentionRef { name: "demo".to_string(), path: String::new() };
        let mut input = base("do it");
        input.skill_mentions = vec![skill];
        assert!(matches!(decide_submit_kind(&input), SubmitKind::SkillActivation { skill_name, .. } if skill_name == "demo"));
        assert!(command_needs_project_trust("/compact"));
        assert!(command_needs_project_trust("/tower status"));
        assert!(!command_needs_project_trust("/tower start"));
    }

    #[core::prelude::v1::test]
    fn builds_submit_decisions_for_skill_and_builtin_commands() {
        let text = "hello";
        let mut input = SubmitDecisionInput {
            base: base(text),
            rewritten: "hello".to_string(),
        };
        assert_eq!(decide_composer_submit(&input), SubmitDecision::Submit {
            text: "hello".to_string(),
            restore_text: "hello".to_string(),
            edit_text: "hello".to_string(),
            attachments: Vec::new(),
            history_text: "hello".to_string(),
        });
        input.base = base("/skill:demo arg");
        input.rewritten = "/skill:demo arg".to_string();
        let decision = decide_composer_submit(&input);
        assert!(matches!(decision, SubmitDecision::UnresolvedSkillCommand { ref cmd, .. } if cmd == "/skill:demo arg"));
        assert!(is_session_bound_submit(&decision));
        input.base = base("/btw something");
        input.rewritten = "/btw something".to_string();
        let decision = decide_composer_submit(&input);
        assert!(matches!(decision, SubmitDecision::PromptCommand { ref cmd, ref target, .. } if cmd == "/btw something" && target == "side"));
    }

    #[core::prelude::v1::test]
    fn classifies_disabled_commands_and_control_escapes() {
        let mut plan_off = base("/plan");
        plan_off.plan_enabled = Some(false);
        assert_eq!(
            decide_submit_kind(&plan_off),
            SubmitKind::DisabledCommand { cmd_token: "/plan".to_string() }
        );
        let mut plan_exit = base("/plan off");
        plan_exit.plan_enabled = Some(false);
        assert!(matches!(decide_submit_kind(&plan_exit), SubmitKind::BuiltinCommand { ref cmd_token, .. } if cmd_token == "/plan"));

        let mut goal_off = base("/goal ship it");
        goal_off.goal_enabled = Some(false);
        assert_eq!(
            decide_submit_kind(&goal_off),
            SubmitKind::DisabledCommand { cmd_token: "/goal".to_string() }
        );
        let mut goal_cancel = base("/goal cancel");
        goal_cancel.goal_enabled = Some(false);
        assert!(matches!(decide_submit_kind(&goal_cancel), SubmitKind::BuiltinCommand { ref cmd_token, .. } if cmd_token == "/goal"));

        let mut tower_unavail = base("/tower");
        tower_unavail.tower_enabled = true;
        tower_unavail.tower_available = Some(false);
        assert_eq!(
            decide_submit_kind(&tower_unavail),
            SubmitKind::DisabledCommand { cmd_token: "/tower".to_string() }
        );
        tower_unavail.tower_active = Some(true);
        assert!(matches!(decide_submit_kind(&tower_unavail), SubmitKind::BuiltinCommand { ref cmd_token, .. } if cmd_token == "/tower"));
    }
}
