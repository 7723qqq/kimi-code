//! Port of `packages/app-core/src/lib/slashCommands.ts`.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

pub const SLASH_DEFS: &[(&str, &str, bool, bool, Option<&str>)] = &[
    ("/new", "commands.new.desc", false, true, None),
    ("/clear", "commands.clear.desc", false, true, None),
    ("/reset", "commands.clear.desc", false, true, None),
    ("/sessions", "commands.sessions.desc", false, true, None),
    ("/worktree", "commands.worktree.desc", false, false, None),
    ("/login", "commands.login.desc", false, true, None),
    ("/logout", "commands.logout.desc", false, true, None),
    ("/plan", "commands.plan.desc", false, false, None),
    ("/spec", "commands.spec.desc", false, false, None),
    ("/hello-world", "commands.helloWorld.desc", false, false, None),
    ("/swarm", "commands.swarm.desc", false, false, None),
    ("/tower", "commands.tower.desc", false, false, None),
    ("/goal", "commands.goal.desc", false, false, None),
    ("/btw", "commands.btw.desc", true, false, Some("commands.btw.argHint")),
    ("/compact", "commands.compact.desc", true, false, Some("commands.compact.argHint")),
    ("/undo", "commands.undo.desc", false, true, None),
    ("/stop", "commands.stop.desc", false, true, None),
    ("/fork", "commands.fork.desc", false, true, None),
    ("/reload", "commands.reload.desc", false, true, None),
    ("/export", "commands.export.desc", false, true, None),
    ("/export-md", "commands.exportMd.desc", false, true, None),
    ("/status", "commands.status.desc", false, true, None),
    ("/init", "commands.init.desc", false, true, None),
    ("/operation", "commands.operation.desc", true, false, Some("commands.operation.argHint")),
    ("/op", "commands.operation.desc", true, false, Some("commands.operation.argHint")),
    ("/title", "commands.title.desc", true, false, Some("commands.title.argHint")),
    ("/add-dir", "commands.addDir.desc", true, false, Some("commands.addDir.argHint")),
    ("/optimize", "commands.optimize.desc", true, false, None),
    ("/mcp", "commands.mcp.desc", false, true, None),
    ("/cron", "commands.cron.desc", false, true, None),
    ("/superagent", "commands.superagent.desc", false, true, None),
    ("/tasks", "commands.tasks.desc", false, true, None),
    ("/workflow", "commands.workflow.desc", true, false, Some("commands.workflow.argHint")),
    ("/import-sessions", "commands.importSessions.desc", false, true, None),
    ("/experiments", "commands.experiments.desc", false, true, None),
    ("/usage", "commands.usage.desc", false, true, None),
    ("/model", "commands.model.desc", false, true, None),
    ("/secondary-model", "commands.secondaryModel.desc", false, true, None),
    ("/advisor", "commands.advisor.desc", true, false, Some("commands.advisor.argHint")),
    ("/effort", "commands.effort.desc", false, false, None),
    ("/provider", "commands.provider.desc", false, true, None),
    ("/permission", "commands.permission.desc", false, false, None),
    ("/yolo", "commands.yolo.desc", false, true, None),
    ("/auto", "commands.auto.desc", false, true, None),
    ("/theme", "commands.theme.desc", false, false, None),
    ("/plugins", "commands.plugins.desc", true, false, None),
    ("/skills", "commands.skills.desc", false, true, None),
    ("/remote-control", "commands.remoteControl.desc", false, true, None),
    ("/settings", "commands.settings.desc", false, true, None),
    ("/feedback", "commands.feedback.desc", false, true, None),
    ("/copy", "commands.copy.desc", false, true, None),
    ("/help", "commands.help.desc", false, true, None),
    ("/version", "commands.version.desc", false, true, None),
];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SkillRef {
    pub name: String,
    pub path: Option<String>,
}

pub fn skill_identity(skill: &SkillRef) -> String {
    format!("{}\0{}", skill.name.to_lowercase(), skill.path.as_deref().unwrap_or(""))
}

pub fn default_skill_path(skills: &[SkillRef], name: &str) -> Option<String> {
    let normalized = name.to_lowercase();
    skills
        .iter()
        .find(|skill| skill.name.to_lowercase() == normalized)
        .and_then(|skill| skill.path.clone())
}

pub fn skill_ref_matches(skill: &SkillRef, reference: &SkillRef) -> bool {
    skill.name.to_lowercase() == reference.name.to_lowercase()
        && (reference.path.is_none() || skill.path == reference.path)
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ParsedSlash {
    pub cmd: String,
    pub arg: String,
}

pub fn parse_slash(input: &str) -> Option<ParsedSlash> {
    if !input.starts_with('/') {
        return None;
    }
    match input.find(' ') {
        None => Some(ParsedSlash { cmd: input.to_string(), arg: String::new() }),
        Some(space) => Some(ParsedSlash {
            cmd: input[..space].to_string(),
            arg: input[space + 1..].to_string(),
        }),
    }
}

#[derive(Clone, Debug)]
pub enum ModeConfirm {
    Swarm(String),
    Goal(String, Option<String>),
    Hello(String),
}

pub enum RatingPhase {
    Open { appearance_id: String, survey: String },
    Pending { appearance_id: String, response: String, gen: u64, survey: String },
    Thanks { appearance_id: String, gen: u64 },
}

pub const SKILL_COMMAND_PREFIX: &str = "skill:";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SkillSourceKind {
    Project,
    Global,
    Builtin,
    Plugin,
}

impl SkillSourceKind {
    pub fn as_str(self) -> &'static str {
        match self {
            SkillSourceKind::Project => "project",
            SkillSourceKind::Global => "global",
            SkillSourceKind::Builtin => "builtin",
            SkillSourceKind::Plugin => "plugin",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SlashCommand {
    pub name: String,
    pub desc: String,
    pub is_skill: bool,
    pub is_plugin_command: bool,
    pub plugin_id: Option<String>,
    pub command_name: Option<String>,
    pub skill_path: Option<String>,
    pub source_kind: Option<SkillSourceKind>,
    pub workspace_label: Option<String>,
    pub accepts_input: Option<bool>,
    pub arg_hint: Option<String>,
    pub no_args: bool,
}

impl SlashCommand {
    pub fn new(name: &str, desc: &str) -> Self {
        Self { name: name.to_string(), desc: desc.to_string(), ..Self::default() }
    }
}

pub type SlashModeCommand = &'static str;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlashSkillInput {
    pub name: String,
    pub description: String,
    pub source: Option<String>,
    pub path: Option<String>,
    pub workspace_dir: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SlashPluginCommand {
    pub plugin_id: String,
    pub name: String,
    pub description: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SlashBuildOptions {
    pub tower_enabled: bool,
    pub extra_builtins: Vec<SlashCommand>,
    pub plugin_commands: Vec<SlashPluginCommand>,
}

pub fn normalize_slash_alias(cmd: &str) -> String {
    match cmd {
        "/reset" => "/clear",
        "/yes" => "/yolo",
        "/config" => "/settings",
        "/subagent-model" => "/secondary-model",
        "/thinking" => "/effort",
        "/providers" => "/provider",
        "/h" | "/?" => "/help",
        "/resume" => "/sessions",
        "/task" => "/tasks",
        "/experimental" => "/experiments",
        "/rename" => "/title",
        "/bug" => "/feedback",
        "/disconnect" => "/logout",
        "/rc" => "/remote-control",
        "/clipboard" => "/copy",
        _ => cmd,
    }.to_string()
}

pub fn mode_command_for(bare: &str) -> Option<SlashModeCommand> {
    match bare {
        "/plan" => Some("plan"),
        "/goal" => Some("goal"),
        "/swarm" => Some("swarm"),
        _ => None,
    }
}

static SLASH_COMMAND_SPECS: &[(&str, &str, Option<bool>, Option<&str>, bool)] = &[
    ("/new", "commands.new.desc", None, None, true),
    ("/clear", "commands.clear.desc", None, None, true),
    ("/reset", "commands.clear.desc", None, None, true),
    ("/sessions", "commands.sessions.desc", None, None, true),
    ("/worktree", "commands.worktree.desc", Some(false), None, false),
    ("/login", "commands.login.desc", None, None, true),
    ("/logout", "commands.logout.desc", None, None, true),
    ("/plan", "commands.plan.desc", None, None, false),
    ("/spec", "commands.spec.desc", None, None, false),
    ("/hello-world", "commands.helloWorld.desc", None, None, false),
    ("/swarm", "commands.swarm.desc", None, None, false),
    ("/tower", "commands.tower.desc", None, None, false),
    ("/goal", "commands.goal.desc", None, None, false),
    ("/btw", "commands.btw.desc", Some(true), Some("commands.btw.argHint"), false),
    ("/compact", "commands.compact.desc", Some(true), Some("commands.compact.argHint"), false),
    ("/undo", "commands.undo.desc", Some(true), Some("commands.undo.argHint"), false),
    ("/stop", "commands.stop.desc", None, None, true),
    ("/fork", "commands.fork.desc", None, None, true),
    ("/reload", "commands.reload.desc", None, None, true),
    ("/export", "commands.export.desc", None, None, true),
    ("/export-md", "commands.exportMd.desc", None, None, true),
    ("/status", "commands.status.desc", None, None, true),
    ("/init", "commands.init.desc", None, None, true),
    ("/operation", "commands.operation.desc", Some(true), Some("commands.operation.argHint"), false),
    ("/op", "commands.operation.desc", Some(true), Some("commands.operation.argHint"), false),
    ("/title", "commands.title.desc", Some(true), Some("commands.title.argHint"), false),
    ("/add-dir", "commands.addDir.desc", Some(true), Some("commands.addDir.argHint"), false),
    ("/optimize", "commands.optimize.desc", Some(true), None, false),
    ("/mcp", "commands.mcp.desc", None, None, true),
    ("/cron", "commands.cron.desc", None, None, true),
    ("/superagent", "commands.superagent.desc", None, None, true),
    ("/tasks", "commands.tasks.desc", None, None, true),
    ("/workflow", "commands.workflow.desc", Some(true), Some("commands.workflow.argHint"), false),
    ("/import-sessions", "commands.importSessions.desc", None, None, true),
    ("/experiments", "commands.experiments.desc", None, None, true),
    ("/usage", "commands.usage.desc", None, None, true),
    ("/model", "commands.model.desc", Some(true), Some("commands.model.argHint"), false),
    ("/secondary-model", "commands.secondaryModel.desc", Some(true), Some("commands.secondaryModel.argHint"), false),
    ("/advisor", "commands.advisor.desc", Some(true), Some("commands.advisor.argHint"), false),
    ("/effort", "commands.effort.desc", None, None, false),
    ("/provider", "commands.provider.desc", Some(true), Some("commands.provider.argHint"), false),
    ("/permission", "commands.permission.desc", None, None, false),
    ("/yolo", "commands.yolo.desc", None, None, true),
    ("/auto", "commands.auto.desc", None, None, true),
    ("/unrestricted", "commands.unrestricted.desc", None, None, true),
    ("/theme", "commands.theme.desc", None, None, false),
    ("/plugins", "commands.plugins.desc", Some(true), None, false),
    ("/skills", "commands.skills.desc", None, None, true),
    ("/remote-control", "commands.remoteControl.desc", None, None, true),
    ("/settings", "commands.settings.desc", None, None, true),
    ("/feedback", "commands.feedback.desc", None, None, true),
    ("/copy", "commands.copy.desc", None, None, true),
    ("/help", "commands.help.desc", None, None, true),
    ("/version", "commands.version.desc", None, None, true),];

pub fn slash_commands() -> Vec<SlashCommand> {
    SLASH_COMMAND_SPECS
        .iter()
        .map(|(name, desc, accepts_input, arg_hint, no_args)| SlashCommand {
            name: name.to_string(),
            desc: desc.to_string(),
            accepts_input: *accepts_input,
            arg_hint: arg_hint.map(str::to_string),
            no_args: *no_args,
            ..SlashCommand::default()
        })
        .collect()
}

pub fn match_slash_item(items: &[SlashCommand], cmd: &str) -> Option<SlashCommand> {
    let canonical = normalize_slash_alias(cmd);
    if let Some(exact) = items.iter().find(|item| item.name == canonical) {
        return Some(exact.clone());
    }
    let prefixed = format!("/{}{}", SKILL_COMMAND_PREFIX, cmd.strip_prefix('/').unwrap_or(cmd));
    if let Some(bare_skill) = items.iter().find(|item| item.name == prefixed) {
        return Some(bare_skill.clone());
    }
    let prefix = format!("/{}", SKILL_COMMAND_PREFIX);
    let Some(rest) = cmd.strip_prefix(&prefix) else { return None };
    if rest.is_empty() || rest.contains(' ') {
        return None;
    }
    items
        .iter()
        .find(|item| item.is_skill && strip_skill_prefix(&item.name) == rest)
        .cloned()
}

pub fn strip_skill_prefix(name: &str) -> String {
    let bare = name.strip_prefix('/').unwrap_or(name);
    bare.strip_prefix(SKILL_COMMAND_PREFIX).unwrap_or(bare).to_string()
}

pub fn skill_source_kind(source: Option<&str>) -> Option<SkillSourceKind> {
    match source {
        Some("project") => Some(SkillSourceKind::Project),
        Some("builtin") => Some(SkillSourceKind::Builtin),
        Some("plugin") => Some(SkillSourceKind::Plugin),
        Some("user") | Some("extra") => Some(SkillSourceKind::Global),
        _ => None,
    }
}

pub fn skill_directory_name(workspace_dir: Option<&str>) -> Option<String> {
    let workspace_dir = workspace_dir?;
    if workspace_dir.is_empty() {
        return None;
    }
    let trimmed = workspace_dir.trim_end_matches(|c| c == '/' || c == '\\');
    if trimmed.is_empty() {
        return Some(workspace_dir.to_string());
    }
    let index = trimmed.rfind(|c| c == '/' || c == '\\');
    let name = match index {
        None => trimmed,
        Some(index) => &trimmed[index + 1..],
    };
    if name.is_empty() {
        Some(workspace_dir.to_string())
    } else {
        Some(name.to_string())
    }
}

pub fn format_skill_source_label(
    source_kind: Option<SkillSourceKind>,
    workspace_label: Option<&str>,
    translate: &dyn Fn(&str) -> String,
) -> Option<String> {
    let source_kind = source_kind?;
    if source_kind == SkillSourceKind::Project {
        if let Some(workspace_label) = workspace_label {
            return Some(workspace_label.to_string());
        }
    }
    Some(translate(&format!("mention.{}", source_kind.as_str())))
}

pub fn skill_command_args(cmd: &str, skill_name: &str, restore_text: Option<&str>) -> Option<String> {
    for head in [format!("/{}{}", SKILL_COMMAND_PREFIX, skill_name), format!("/{}", skill_name)] {
        if cmd == head {
            return None;
        }
        if let Some(rest) = cmd.strip_prefix(&(head + " ")) {
            let trimmed = rest.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
    }
    let restored = restore_text.unwrap_or("").trim();
    if restored.is_empty() { None } else { Some(restored.to_string()) }
}

pub fn build_slash_items(skills: &[SlashSkillInput], opts: &SlashBuildOptions) -> Vec<SlashCommand> {
    let mut items: Vec<SlashCommand> = slash_commands()
        .into_iter()
        .filter(|item| opts.tower_enabled || item.name != "/tower")
        .collect();
    let _ = &opts.extra_builtins;
    let plugin_items: Vec<SlashCommand> = opts
        .plugin_commands
        .iter()
        .map(|command| SlashCommand {
            name: format!("/{}:{}", command.plugin_id, command.name),
            desc: command.description.clone(),
            is_plugin_command: true,
            plugin_id: Some(command.plugin_id.clone()),
            command_name: Some(command.name.clone()),
            source_kind: Some(SkillSourceKind::Plugin),
            accepts_input: Some(true),
            ..SlashCommand::default()
        })
        .collect();
    let skill_items: Vec<SlashCommand> = skills
        .iter()
        .map(|skill| SlashCommand {
            name: if skill.source.as_deref() == Some("builtin") {
                format!("/{}", skill.name)
            } else {
                format!("/{}{}", SKILL_COMMAND_PREFIX, skill.name)
            },
            desc: skill.description.clone(),
            is_skill: true,
            skill_path: skill.path.clone(),
            source_kind: skill_source_kind(skill.source.as_deref()),
            workspace_label: skill_directory_name(skill.workspace_dir.as_deref()),
            accepts_input: Some(true),
            ..SlashCommand::default()
        })
        .collect();
    items.extend(plugin_items);
    items.extend(skill_items);
    items
}

pub fn skill_command_needs_project_trust(command: &str) -> bool {
    let Some(parsed) = parse_slash(command) else { return false };
    let leaves = parsed.cmd == "/new" || parsed.cmd == "/clear";
    leaves
        || parsed.cmd == "/compact"
        || (parsed.cmd == "/tower" && matches!(parsed.arg.trim(), "status" | "teardown"))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlashCharRange {
    pub start: usize,
    pub end: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeadingSlashCommandMatch {
    pub item: SlashCommand,
    pub command_range: SlashCharRange,
    pub argument_range: SlashCharRange,
    pub needs_argument_separator: bool,
}

/// TS `buildSlashItems` with explicit `/plan`, `/swarm`, `/goal` toggles.
pub fn build_slash_items_with_modes(
    skills: &[SlashSkillInput],
    opts: &SlashBuildOptions,
    plan_enabled: bool,
    swarm_enabled: bool,
    goal_enabled: bool,
) -> Vec<SlashCommand> {
    build_slash_items(skills, opts)
        .into_iter()
        .filter(|item| match item.name.as_str() {
            "/plan" => plan_enabled,
            "/swarm" => swarm_enabled,
            "/goal" => goal_enabled,
            _ => true,
        })
        .collect()
}

/// TS `analyzeLeadingSlashCommand` for plain string inputs (UTF-16 offsets).
pub fn analyze_leading_slash_command(
    input: &str,
    items: &[SlashCommand],
) -> Option<LeadingSlashCommandMatch> {
    let trimmed_start = input.trim_start();
    let lead_u16 = input.encode_utf16().count() - trimmed_start.encode_utf16().count();
    let trimmed_both = trimmed_start.trim_end();
    let (cmd, arg, start_u16) = if mode_command_for(trimmed_both).is_some() {
        (trimmed_both.to_string(), String::new(), lead_u16)
    } else {
        let parsed = parse_slash(trimmed_start)?;
        (parsed.cmd, parsed.arg, lead_u16)
    };
    let canonical = normalize_slash_alias(&cmd);
    let item = items
        .iter()
        .find(|candidate| !candidate.is_skill && candidate.name == canonical)?
        .clone();
    if item.no_args && !arg.trim().is_empty() {
        return None;
    }
    let command_start = start_u16;
    let command_end = command_start + cmd.encode_utf16().count();
    let total_u16 = input.encode_utf16().count();
    let mut arg_start = command_end;
    let after_cmd = input
        .encode_utf16()
        .skip(command_end)
        .take_while(|&u| u == b' ' as u16)
        .count();
    arg_start += after_cmd;
    Some(LeadingSlashCommandMatch {
        item,
        command_range: SlashCharRange { start: command_start, end: command_end },
        argument_range: SlashCharRange { start: arg_start, end: total_u16 },
        needs_argument_separator: arg_start == command_end,
    })
}

fn find_ci_u16_range(haystack: &str, needle: &str) -> Option<(usize, usize)> {
    if needle.is_empty() {
        return None;
    }
    let h_lower = haystack.to_lowercase();
    let n_lower = needle.to_lowercase();
    let pos = h_lower.find(&n_lower)?;
    let start = h_lower[..pos].encode_utf16().count();
    let end = start + n_lower.encode_utf16().count();
    Some((start, end))
}

/// TS `matchRanges` substring highlights for slash menu rows.
pub fn match_ranges(query: &str, name: &str, desc: &str) -> (Vec<(usize, usize)>, Vec<(usize, usize)>) {
    let q = query.trim().trim_start_matches('/');
    if q.is_empty() {
        return (Vec::new(), Vec::new());
    }
    let name_ranges = find_ci_u16_range(name, q).into_iter().collect();
    let desc_ranges = find_ci_u16_range(desc, q).into_iter().collect();
    (name_ranges, desc_ranges)
}

/// TS `filterCommandMatches` baseline filter returning items ordered by name prefix then substring.
pub fn filter_command_matches(items: &[SlashCommand], query: &str) -> Vec<SlashCommand> {
    let q = query.trim().trim_start_matches('/').to_lowercase();
    if q.is_empty() {
        return items.to_vec();
    }
    let mut prefix = Vec::new();
    let mut name_sub = Vec::new();
    let mut desc_sub = Vec::new();
    for item in items {
        let name = item.name.trim_start_matches('/').to_lowercase();
        let desc = item.desc.to_lowercase();
        if name.starts_with(&q) {
            prefix.push(item.clone());
        } else if name.contains(&q) {
            name_sub.push(item.clone());
        } else if desc.contains(&q) {
            desc_sub.push(item.clone());
        }
    }
    prefix.extend(name_sub);
    prefix.extend(desc_sub);
    prefix
}

#[cfg(test)]
mod slash_parity_tests {
    use super::*;

    #[core::prelude::v1::test]
    fn analyzes_leading_commands_filters_modes_and_matches() {
        let items = build_slash_items_with_modes(&[], &SlashBuildOptions::default(), false, true, false);
        assert!(!items.iter().any(|i| i.name == "/plan"));
        assert!(!items.iter().any(|i| i.name == "/goal"));
        assert!(items.iter().any(|i| i.name == "/swarm"));

        let matched = analyze_leading_slash_command("  /swarm build it", &items).unwrap();
        assert_eq!(matched.item.name, "/swarm");
        assert_eq!(matched.command_range, SlashCharRange { start: 2, end: 8 });
        assert_eq!(matched.argument_range, SlashCharRange { start: 9, end: 17 });
        assert!(!matched.needs_argument_separator);

        let (nr, dr) = match_ranges("swa", "/swarm", "Multi-agent swarm");
        assert_eq!(nr, vec![(1, 4)]);
        assert_eq!(dr, vec![(12, 15)]);
        assert_eq!(filter_command_matches(&items, "swa")[0].name, "/swarm");
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DescPinyin {
    pub full: String,
    pub first: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DescPinyinUnits {
    pub full: Vec<String>,
    pub first: Vec<String>,
    pub offsets: Vec<usize>,
    pub literal: Vec<bool>,
}

pub fn default_highlight_commands() -> Vec<SlashCommand> {
    slash_commands()
}

pub fn find_leading_command(input: &str, items: &[SlashCommand]) -> Option<LeadingSlashCommandMatch> {
    analyze_leading_slash_command(input, items)
}

pub fn build_units(text: &str, full: &[String], first: &[String]) -> DescPinyinUnits {
    if full.len() != first.len() {
        return DescPinyinUnits::default();
    }
    let mut offsets = Vec::with_capacity(full.len() + 1);
    let mut literal = Vec::with_capacity(full.len());
    let mut pos = 0usize;
    for item in full {
        offsets.push(pos);
        let rest = text.get(pos..).unwrap_or("");
        if !item.is_empty() && rest.to_lowercase().starts_with(&item.to_lowercase()) {
            literal.push(true);
            pos += item.len();
        } else {
            literal.push(false);
            pos += rest.chars().next().map(|c| c.len_utf8()).unwrap_or(0);
        }
    }
    offsets.push(pos);
    if pos != text.len() {
        return DescPinyinUnits::default();
    }
    DescPinyinUnits {
        full: full.to_vec(),
        first: first.to_vec(),
        offsets,
        literal,
    }
}

pub fn desc_pinyin_units(text: &str) -> DescPinyinUnits {
    let full: Vec<String> = text.chars().map(|c| c.to_lowercase().to_string()).collect();
    let first: Vec<String> = full.clone();
    build_units(text, &full, &first)
}

pub fn desc_pinyin(text: &str) -> DescPinyin {
    let lower = text.to_lowercase();
    DescPinyin {
        full: lower.clone(),
        first: lower,
    }
}

pub fn pinyin_span_to_text(units: &DescPinyinUnits, which_first: bool, start: usize, end_exclusive: usize) -> Option<(usize, usize)> {
    let arr = if which_first { &units.first } else { &units.full };
    let mut offset = 0usize;
    let mut start_unit: Option<(usize, usize)> = None;
    let mut end_unit: Option<(usize, usize)> = None;
    for (i, item) in arr.iter().enumerate() {
        let next = offset + item.len();
        if start_unit.is_none() && start < next {
            start_unit = Some((i, offset));
        }
        if end_exclusive <= next {
            end_unit = Some((i, offset));
            break;
        }
        offset = next;
    }
    let (su, su_begin) = start_unit?;
    let (eu, eu_begin) = end_unit?;
    let from = if *units.literal.get(su)? {
        units.offsets.get(su)? + (start - su_begin)
    } else {
        *units.offsets.get(su)?
    };
    let to = if *units.literal.get(eu)? {
        units.offsets.get(eu)? + (end_exclusive - eu_begin)
    } else {
        *units.offsets.get(eu + 1)?
    };
    Some((from, to))
}

pub fn literal_range(text: &str, q: &str) -> Option<(usize, usize)> {
    let idx = text.to_lowercase().find(&q.to_lowercase())?;
    Some((idx, idx + q.len()))
}

pub fn subsequence_range(text: &str, q: &str) -> Option<(usize, usize)> {
    let lower = text.to_lowercase();
    let q_chars: Vec<char> = q.to_lowercase().chars().collect();
    if q_chars.is_empty() {
        return None;
    }
    let mut qi = 0usize;
    let mut start = None;
    for (i, ch) in lower.chars().enumerate() {
        if ch == q_chars[qi] {
            if start.is_none() {
                start = Some(i);
            }
            qi += 1;
            if qi == q_chars.len() {
                return Some((start?, i + 1));
            }
        }
    }
    None
}

pub fn name_match_range(name: &str, q: &str) -> Option<(usize, usize)> {
    literal_range(name, q).or_else(|| subsequence_range(name, q))
}

pub fn desc_match_range(desc: &str, q: &str) -> Option<(usize, usize)> {
    if let Some(r) = literal_range(desc, q) {
        return Some(r);
    }
    let units = desc_pinyin_units(desc);
    let first_joined = units.first.join("");
    if let Some(ii) = first_joined.find(q) {
        return pinyin_span_to_text(&units, true, ii, ii + q.len());
    }
    let full_joined = units.full.join("");
    let si = full_joined.find(q)?;
    pinyin_span_to_text(&units, false, si, si + q.len())
}

pub fn name_rank(name: &str, q: &str) -> u8 {
    let n = name.to_lowercase();
    let query = q.to_lowercase();
    if n == query {
        0
    } else if n.starts_with(&query) {
        1
    } else {
        2
    }
}

pub fn merge_ranges(ranges: &[(usize, usize)]) -> Vec<(usize, usize)> {
    let mut sorted = ranges.to_vec();
    sorted.sort_by_key(|r| r.0);
    let mut out: Vec<(usize, usize)> = Vec::new();
    for r in sorted {
        if let Some(last) = out.last_mut() {
            if r.0 <= last.1 {
                last.1 = last.1.max(r.1);
                continue;
            }
        }
        out.push(r);
    }
    out
}

pub fn collect_ranges(name: &str, desc: &str, query: &str) -> (Vec<(usize, usize)>, Vec<(usize, usize)>) {
    let q = query.trim().trim_start_matches('/').to_lowercase();
    if q.is_empty() {
        return (Vec::new(), Vec::new());
    }
    let name_r = name_match_range(name, &q).map(|r| vec![r]).unwrap_or_default();
    let desc_r = desc_match_range(desc, &q).map(|r| vec![r]).unwrap_or_default();
    (merge_ranges(&name_r), merge_ranges(&desc_r))
}
