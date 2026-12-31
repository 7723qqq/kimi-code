//! Port of `packages/app-client/src/composables/useMentionMenu.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_client::src::lib::session_references::SessionMentionCandidate;
use crate::packages::app_composer::src::features::attachment::entry::{AttachmentEntry, AttachmentKind};
use crate::packages::app_core::src::api::types::AppSkill;
use crate::packages::app_core::src::client::types::FileItem;
use crate::packages::app_core::src::lib::slash_commands::{
    skill_directory_name, skill_identity, skill_source_kind, SkillRef,
};
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useMentionMenu.ts";
pub const TS_LINES: usize = 722;

pub const TS_FUNCTIONS: &[&str] = &["useMentionMenu"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("AttachmentMentionCandidate", "interface"),
    ("BrowserMentionCandidate", "interface"),
    ("FileSearchOptions", "interface"),
    ("MentionMenuDeps", "interface"),
    ("MentionItem", "type"),
    ("MentionEntry", "type"),
    ("FileSearch", "type"),
    ("SessionSearch", "type"),
    ("useMentionMenu", "function"),
];

pub const SESSION_MENU_LIMIT: usize = 50;
pub const FILE_SEARCH_DELAY_MS: u64 = 70;
pub const SESSION_SEARCH_DELAY_MS: u64 = 150;

#[derive(Clone, Debug, PartialEq)]
pub struct AttachmentMentionCandidate {
    pub entry: AttachmentEntry,
    pub label: String,
}

impl Default for AttachmentMentionCandidate {
    fn default() -> Self {
        Self {
            entry: AttachmentEntry::new("", "", AttachmentKind::File, ""),
            label: String::new(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserMentionCandidate {
    pub captureId: String,
    pub label: String,
    pub title: String,
    pub url: String,
    pub thumbnail: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FileSearchOptions {
    pub root: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum MentionItem {
    Browser {
        browser: BrowserMentionCandidate,
    },
    Attachment {
        attachment: AttachmentMentionCandidate,
        labelMatchPositions: Option<Vec<usize>>,
        nameMatchPositions: Option<Vec<usize>>,
    },
    File {
        file: FileItem,
    },
    Folder {
        file: FileItem,
    },
    Skill {
        skill: AppSkill,
        matchPositions: Option<Vec<usize>>,
        sourceKind: Option<String>,
        workspaceLabel: Option<String>,
    },
    SessionGroup,
    Session {
        session: SessionMentionCandidate,
        matchPositions: Option<Vec<usize>>,
    },
}

impl MentionItem {
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Browser { .. } => "browser",
            Self::Attachment { .. } => "attachment",
            Self::File { .. } => "file",
            Self::Folder { .. } => "folder",
            Self::Skill { .. } => "skill",
            Self::SessionGroup => "session-group",
            Self::Session { .. } => "session",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum MentionEntry {
    Browser {
        captureId: String,
        name: String,
    },
    Attachment {
        attId: String,
        name: String,
        attachmentKind: String,
    },
    File {
        path: String,
        name: String,
    },
    Folder {
        path: String,
        name: String,
    },
    Skill {
        name: String,
        path: String,
    },
    Session {
        name: String,
        path: String,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MentionToken {
    pub token: String,
    pub start: usize,
    pub end: usize,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RankedSkill {
    pub skill: AppSkill,
    pub tier: u8,
    pub positions: Vec<usize>,
}

pub struct MentionMenuDeps {
    pub text: String,
    pub selection_start: Option<usize>,
    pub inline_text_run_start: Option<usize>,
    pub search_files: Option<Box<dyn Fn(&str) -> Vec<FileItem>>>,
    pub skills: Option<Box<dyn Fn() -> Vec<AppSkill>>>,
    pub attachments: Option<Box<dyn Fn() -> Vec<AttachmentMentionCandidate>>>,
    pub browsers: Option<Box<dyn Fn() -> Vec<BrowserMentionCandidate>>>,
    pub sessions: Option<Box<dyn Fn() -> Vec<SessionMentionCandidate>>>,
    pub search_sessions: Option<Box<dyn Fn(&str) -> Vec<SessionMentionCandidate>>>,
    pub insert_mention: Option<Box<dyn FnMut(&MentionEntry, usize, usize)>>,
    pub complete_mention: Option<Box<dyn FnMut(&str, usize, usize)>>,
}

impl MentionMenuDeps {
    pub fn new(text: &str) -> Self {
        Self {
            text: text.to_string(),
            selection_start: None,
            inline_text_run_start: None,
            search_files: None,
            skills: None,
            attachments: None,
            browsers: None,
            sessions: None,
            search_sessions: None,
            insert_mention: None,
            complete_mention: None,
        }
    }
}

fn utf16_units(value: &str) -> Vec<u16> {
    value.encode_utf16().collect()
}

fn from_utf16(units: &[u16]) -> String {
    String::from_utf16_lossy(units)
}

fn splice_utf16(value: &str, start: usize, end: usize, replacement: &str) -> String {
    let units = utf16_units(value);
    let total = units.len();
    let start = start.min(total);
    let end = end.max(start).min(total);
    let mut out: Vec<u16> = Vec::with_capacity(total);
    out.extend_from_slice(&units[..start]);
    out.extend(replacement.encode_utf16());
    out.extend_from_slice(&units[end..]);
    from_utf16(&out)
}

fn js_whitespace(ch: char) -> bool {
    ch.is_whitespace() || ch == '\u{FEFF}'
}

pub fn lower_with_map(name: &str) -> (String, Vec<usize>) {
    let mut lower = String::new();
    let mut map = Vec::new();
    let mut unit = 0usize;
    for ch in name.chars() {
        let lowered: String = ch.to_lowercase().collect();
        let width = lowered.encode_utf16().count();
        let char_width = ch.len_utf16();
        for i in 0..width {
            map.push(unit + i.min(char_width.saturating_sub(1)));
        }
        lower.push_str(&lowered);
        unit += char_width;
    }
    (lower, map)
}

pub fn subsequence_positions(name_lower: &str, query_lower: &str) -> Option<Vec<usize>> {
    let name_chars: Vec<char> = name_lower.chars().collect();
    let mut starts: Vec<usize> = Vec::with_capacity(name_chars.len() + 1);
    let mut offset = 0usize;
    for ch in &name_chars {
        starts.push(offset);
        offset += ch.len_utf16();
    }
    starts.push(offset);
    let mut positions = Vec::new();
    let mut idx = 0usize;
    for ch in query_lower.chars() {
        let found = name_chars[idx..].iter().position(|candidate| *candidate == ch)? + idx;
        let found_start = starts[found];
        for unit in 0..ch.len_utf16() {
            positions.push(found_start + unit);
        }
        idx = found + 1;
    }
    Some(positions)
}

pub fn skill_match_tier(name_lower: &str, token_lower: &str) -> u8 {
    if name_lower == token_lower {
        return 4;
    }
    if name_lower.starts_with(token_lower) {
        return 3;
    }
    if name_lower.contains(token_lower) {
        return 2;
    }
    if token_lower.chars().count() >= 3 && subsequence_positions(name_lower, token_lower).is_some() {
        return 1;
    }
    0
}

pub fn rank_skills(skills: &[AppSkill], token: &str) -> Vec<RankedSkill> {
    let query = token.to_lowercase();
    let mut out = Vec::new();
    for skill in skills {
        let (lower, map) = lower_with_map(&skill.name);
        let tier = skill_match_tier(&lower, &query);
        if tier == 0 {
            continue;
        }
        let lowered_positions: Vec<usize> = if tier >= 2 {
            let base = lower.find(&query).unwrap_or(0);
            let base_units = lower[..base].encode_utf16().count();
            let query_units = query.encode_utf16().count();
            (0..query_units).map(|i| base_units + i).collect()
        } else {
            subsequence_positions(&lower, &query).unwrap_or_default()
        };
        let positions = lowered_positions
            .into_iter()
            .filter_map(|index| map.get(index).copied())
            .collect();
        out.push(RankedSkill {
            skill: skill.clone(),
            tier,
            positions,
        });
    }
    out
}

pub fn file_is_strong(file: &FileItem, token_lower: &str) -> bool {
    if token_lower.contains('/') {
        return true;
    }
    let name_lower = file.name.to_lowercase();
    let name_chars: Vec<char> = name_lower.chars().collect();
    let mut index = 0usize;
    for ch in token_lower.chars() {
        let Some(rel) = name_chars[index..].iter().position(|candidate| *candidate == ch) else {
            return false;
        };
        index += rel + 1;
    }
    true
}

pub fn file_kind(file: &FileItem) -> &'static str {
    if file.kind == "directory" || file.path.ends_with('/') {
        "folder"
    } else {
        "file"
    }
}

pub fn contiguous_match_positions(value: &str, token: &str) -> Option<Vec<usize>> {
    if token.is_empty() {
        return None;
    }
    let lowered_value = value.to_lowercase();
    let lowered_token = token.to_lowercase();
    let byte_index = lowered_value.find(&lowered_token)?;
    let unit_index = lowered_value[..byte_index].encode_utf16().count();
    let token_units = lowered_token.encode_utf16().count();
    Some((0..token_units).map(|offset| unit_index + offset).collect())
}

pub fn compact_search_value(value: &str) -> String {
    value
        .to_lowercase()
        .chars()
        .filter(|ch| !(js_whitespace(*ch) || *ch == '_' || *ch == '-'))
        .collect()
}

pub fn attachment_match_tier(candidate: &AttachmentMentionCandidate, token: &str) -> u8 {
    if token.is_empty() {
        return 1;
    }
    let query = token.to_lowercase();
    let compact_query = compact_search_value(token);
    let mut tier = 0u8;
    for value in [&candidate.label, &candidate.entry.name] {
        let lower = value.to_lowercase();
        if lower == query {
            tier = tier.max(5);
        } else if lower.starts_with(&query) {
            tier = tier.max(4);
        } else if lower.contains(&query) {
            tier = tier.max(3);
        } else if !compact_query.is_empty() && compact_search_value(value).contains(&compact_query) {
            tier = tier.max(2);
        }
    }
    tier
}

pub fn rank_attachments(
    attachments: &[AttachmentMentionCandidate],
    token: &str,
) -> Vec<MentionItem> {
    let mut ranked: Vec<(usize, u8, &AttachmentMentionCandidate)> = attachments
        .iter()
        .enumerate()
        .map(|(index, attachment)| (index, attachment_match_tier(attachment, token), attachment))
        .filter(|(_, tier, _)| *tier > 0)
        .collect();
    ranked.sort_by(|left, right| right.1.cmp(&left.1).then(left.0.cmp(&right.0)));
    ranked
        .into_iter()
        .map(|(_, _, attachment)| MentionItem::Attachment {
            attachment: attachment.clone(),
            labelMatchPositions: contiguous_match_positions(&attachment.label, token),
            nameMatchPositions: contiguous_match_positions(&attachment.entry.name, token),
        })
        .collect()
}

fn is_cjk_text_char(ch: char) -> bool {
    let code = ch as u32;
    matches!(
        code,
        0x1100..=0x11FF
            | 0x2E80..=0x2EFF
            | 0x3000..=0x303F
            | 0x3040..=0x309F
            | 0x30A0..=0x30FF
            | 0x3130..=0x318F
            | 0x31F0..=0x31FF
            | 0x3400..=0x4DBF
            | 0x4E00..=0x9FFF
            | 0xAC00..=0xD7AF
            | 0xF900..=0xFAFF
            | 0xFF00..=0xFFEF
            | 0x20000..=0x2FA1F
    )
}

pub fn is_mention_trigger(ch: Option<char>) -> bool {
    matches!(ch, Some('@') | Some('＠'))
}

pub fn trigger_index_after_cjk(word: &str) -> Option<usize> {
    let chars: Vec<(usize, char)> = word.char_indices().collect();
    let mut utf16_offsets = Vec::with_capacity(chars.len());
    let mut offset = 0usize;
    for (_, ch) in &chars {
        utf16_offsets.push(offset);
        offset += ch.len_utf16();
    }
    for i in (1..chars.len()).rev() {
        let (_, ch) = chars[i];
        if is_mention_trigger(Some(ch)) && is_cjk_text_char(chars[i - 1].1) {
            return Some(utf16_offsets[i]);
        }
    }
    None
}

pub fn session_match_tier(session: &SessionMentionCandidate, query: &str) -> u8 {
    let title = session.title.to_lowercase();
    if session.id.to_lowercase() == query {
        return 5;
    }
    if title.starts_with(query) {
        return 4;
    }
    if title.contains(query) {
        return 3;
    }
    if session
        .lastPrompt
        .as_ref()
        .map(|value| value.to_lowercase().contains(query))
        .unwrap_or(false)
    {
        return 2;
    }
    if session
        .workspaceName
        .as_ref()
        .map(|value| value.to_lowercase().contains(query))
        .unwrap_or(false)
    {
        1
    } else {
        0
    }
}

pub fn merge_sessions(
    loaded: &[SessionMentionCandidate],
    found: &[SessionMentionCandidate],
) -> Vec<SessionMentionCandidate> {
    let mut out = loaded.to_vec();
    for session in found {
        if !loaded.iter().any(|existing| existing.id == session.id) {
            out.push(session.clone());
        }
    }
    out
}

pub fn rank_sessions(sessions: &[SessionMentionCandidate], token: &str) -> Vec<MentionItem> {
    let query = token.to_lowercase();
    let mut ranked: Vec<(usize, u8, &SessionMentionCandidate)> = sessions
        .iter()
        .enumerate()
        .map(|(index, session)| (index, session_match_tier(session, &query), session))
        .filter(|(_, tier, _)| *tier > 0)
        .collect();
    ranked.sort_by(|left, right| right.1.cmp(&left.1).then(left.0.cmp(&right.0)));
    ranked.truncate(SESSION_MENU_LIMIT);
    ranked
        .into_iter()
        .map(|(_, _, session)| MentionItem::Session {
            session: session.clone(),
            matchPositions: contiguous_match_positions(&session.title, token),
        })
        .collect()
}

pub fn mention_item_key(item: &MentionItem) -> String {
    match item {
        MentionItem::Browser { browser } => format!("browser:{}", browser.captureId),
        MentionItem::Attachment { attachment, .. } => {
            format!("attachment:{}", attachment.entry.att_id)
        }
        MentionItem::SessionGroup => "session-group".to_string(),
        MentionItem::Session { session, .. } => format!("session:{}", session.id),
        MentionItem::Skill { skill, .. } => format!(
            "skill:{}",
            skill_identity(&SkillRef {
                name: skill.name.clone(),
                path: Some(skill.path.clone()),
            })
        ),
        MentionItem::File { file } | MentionItem::Folder { file } => {
            format!("{}:{}", file_kind(file), file.path)
        }
    }
}

pub fn mention_entry_of(item: &MentionItem) -> Option<MentionEntry> {
    match item {
        MentionItem::Browser { browser } => Some(MentionEntry::Browser {
            captureId: browser.captureId.clone(),
            name: browser.label.clone(),
        }),
        MentionItem::Session { session, .. } => Some(MentionEntry::Session {
            name: session.title.clone(),
            path: session.id.clone(),
        }),
        MentionItem::Attachment { attachment, .. } => Some(MentionEntry::Attachment {
            attId: attachment.entry.att_id.clone(),
            name: attachment.label.clone(),
            attachmentKind: attachment.entry.kind.as_str().to_string(),
        }),
        MentionItem::Skill { skill, .. } => Some(MentionEntry::Skill {
            name: skill.name.clone(),
            path: skill.path.clone(),
        }),
        MentionItem::File { file } | MentionItem::Folder { file } => {
            let path = file.path.clone();
            let name = if !file.name.is_empty() {
                file.name.clone()
            } else {
                path.split('/')
                    .filter(|segment| !segment.is_empty())
                    .last()
                    .map(|segment| segment.to_string())
                    .unwrap_or_else(|| path.clone())
            };
            if file_kind(file) == "folder" {
                Some(MentionEntry::Folder { path, name })
            } else {
                Some(MentionEntry::File { path, name })
            }
        }
        MentionItem::SessionGroup => None,
    }
}

pub fn mention_already_completed(item: &MentionItem, token_query: &str) -> bool {
    match item {
        MentionItem::Skill { skill, .. } => skill.name == token_query,
        MentionItem::File { file } | MentionItem::Folder { file } => {
            let path = file.path.trim_end_matches('/');
            let query = token_query.trim_end_matches('/');
            if path != query {
                return false;
            }
            if file_kind(file) == "folder" {
                token_query.ends_with('/')
            } else {
                true
            }
        }
        _ => false,
    }
}

pub fn item_key(item: &MentionItem) -> String {
    mention_item_key(item)
}

pub fn to_entry(item: &MentionItem) -> Option<MentionEntry> {
    mention_entry_of(item)
}

pub fn already_completed(item: &MentionItem, token_query: &str) -> bool {
    mention_already_completed(item, token_query)
}

pub struct MentionMenu {
    pub deps: MentionMenuDeps,
    pub open: bool,
    pub file_items: Vec<FileItem>,
    pub file_query: String,
    pub query: String,
    pub skill_items: Vec<RankedSkill>,
    pub active: usize,
    pub loading: bool,
    pub local_items_enabled: bool,
    pub session_menu_open: bool,
    pub found_sessions: Vec<SessionMentionCandidate>,
    pub session_searching: bool,
    pub dismissed: bool,
    pub dismissed_start: Option<usize>,
    pub user_navigated: bool,
    pub last_token: Option<String>,
    pub session_search_token: Option<String>,
    pub pending_file_search: Option<String>,
    /// TS `searchSeq`: bumped whenever a file search is superseded.
    pub search_seq: u64,
    /// The sequence captured when the pending search was scheduled.
    pub pending_file_search_seq: u64,
    pub pending_session_search: Option<String>,
    pub pending_selection: Option<(usize, usize)>,
}

pub fn use_mention_menu(deps: MentionMenuDeps) -> MentionMenu {
    MentionMenu {
        deps,
        open: false,
        file_items: Vec::new(),
        file_query: String::new(),
        query: String::new(),
        skill_items: Vec::new(),
        active: 0,
        loading: false,
        local_items_enabled: false,
        session_menu_open: false,
        found_sessions: Vec::new(),
        session_searching: false,
        dismissed: false,
        dismissed_start: None,
        user_navigated: false,
        last_token: None,
        session_search_token: None,
        pending_file_search: None,
        search_seq: 0,
        pending_file_search_seq: 0,
        pending_session_search: None,
        pending_selection: None,
    }
}

impl MentionMenu {
    fn skills_list(&self) -> Vec<AppSkill> {
        self.deps.skills.as_ref().map(|call| call()).unwrap_or_default()
    }

    fn attachments_list(&self) -> Vec<AttachmentMentionCandidate> {
        self.deps
            .attachments
            .as_ref()
            .map(|call| call())
            .unwrap_or_default()
    }

    fn browsers_list(&self) -> Vec<BrowserMentionCandidate> {
        self.deps.browsers.as_ref().map(|call| call()).unwrap_or_default()
    }

    fn sessions_list(&self) -> Vec<SessionMentionCandidate> {
        self.deps.sessions.as_ref().map(|call| call()).unwrap_or_default()
    }

    pub fn attachment_items(&self) -> Vec<MentionItem> {
        if self.local_items_enabled {
            rank_attachments(&self.attachments_list(), &self.query)
        } else {
            Vec::new()
        }
    }

    pub fn session_items(&self) -> Vec<MentionItem> {
        if !self.local_items_enabled {
            return Vec::new();
        }
        let merged = merge_sessions(&self.sessions_list(), &self.found_sessions);
        rank_sessions(&merged, &self.query)
    }

    pub fn menu_loading(&self) -> bool {
        if self.session_menu_open {
            self.session_searching
        } else {
            self.loading
        }
    }

    pub fn items(&self) -> Vec<MentionItem> {
        if self.session_menu_open {
            return self.session_items();
        }
        let q = self.file_query.clone();
        let mut strong_files: Vec<MentionItem> = Vec::new();
        let mut weak_files: Vec<MentionItem> = Vec::new();
        for file in &self.file_items {
            let item = if file_kind(file) == "folder" {
                MentionItem::Folder { file: file.clone() }
            } else {
                MentionItem::File { file: file.clone() }
            };
            if file_is_strong(file, &q) {
                strong_files.push(item);
            } else {
                weak_files.push(item);
            }
        }
        let mut exact_skills = Vec::new();
        let mut prefix_skills = Vec::new();
        let mut substring_skills = Vec::new();
        let mut subsequence_skills = Vec::new();
        for ranked in &self.skill_items {
            let item = MentionItem::Skill {
                skill: ranked.skill.clone(),
                matchPositions: Some(ranked.positions.clone()),
                sourceKind: skill_source_kind(if ranked.skill.source.is_empty() {
                    None
                } else {
                    Some(ranked.skill.source.as_str())
                })
                .map(|kind| kind.as_str().to_string()),
                workspaceLabel: skill_directory_name(if ranked.skill.workspaceDir.is_empty() {
                    None
                } else {
                    Some(ranked.skill.workspaceDir.as_str())
                }),
            };
            match ranked.tier {
                4 => exact_skills.push(item),
                3 => prefix_skills.push(item),
                2 => substring_skills.push(item),
                _ => subsequence_skills.push(item),
            }
        }
        let mut ranked_local_items = Vec::new();
        ranked_local_items.extend(exact_skills.clone());
        ranked_local_items.extend(prefix_skills.clone());
        ranked_local_items.extend(strong_files.clone());
        ranked_local_items.extend(substring_skills.clone());
        ranked_local_items.extend(subsequence_skills.clone());
        ranked_local_items.extend(weak_files.clone());

        let attachment_items = self.attachment_items();
        let media_attachments: Vec<MentionItem> = attachment_items
            .iter()
            .filter(|item| {
                matches!(
                    item,
                    MentionItem::Attachment { attachment, .. }
                        if attachment.entry.kind.is_media()
                )
            })
            .cloned()
            .collect();
        let attached_files: Vec<MentionItem> = attachment_items
            .iter()
            .filter(|item| {
                matches!(
                    item,
                    MentionItem::Attachment { attachment, .. }
                        if !attachment.entry.kind.is_media()
                )
            })
            .cloned()
            .collect();
        let mut files = Vec::new();
        files.extend(attached_files.clone());
        files.extend(strong_files.clone());
        files.extend(weak_files.clone());
        let mut skill_results = Vec::new();
        skill_results.extend(exact_skills.clone());
        skill_results.extend(prefix_skills.clone());
        skill_results.extend(substring_skills.clone());
        skill_results.extend(subsequence_skills.clone());
        let grouped_local_items = if attached_files.is_empty()
            && ranked_local_items
                .first()
                .map(|item| item.kind() == "skill")
                .unwrap_or(false)
        {
            let mut grouped = skill_results.clone();
            grouped.extend(files.clone());
            grouped
        } else {
            let mut grouped = files.clone();
            grouped.extend(skill_results.clone());
            grouped
        };
        let query_lower = self.query.to_lowercase();
        let browser_items: Vec<MentionItem> = if self.local_items_enabled {
            self.browsers_list()
                .into_iter()
                .filter(|browser| {
                    [&browser.label, &browser.title, &browser.url]
                        .iter()
                        .any(|value| value.to_lowercase().contains(&query_lower))
                })
                .map(|browser| MentionItem::Browser { browser })
                .collect()
        } else {
            Vec::new()
        };
        let session_items = self.session_items();
        let session_group: Vec<MentionItem> = if session_items.is_empty() {
            Vec::new()
        } else {
            vec![MentionItem::SessionGroup]
        };
        if self.query.is_empty() {
            let mut out = media_attachments;
            out.extend(browser_items);
            out.extend(session_group);
            out.extend(grouped_local_items);
            out
        } else {
            let mut out = media_attachments;
            out.extend(browser_items);
            out.extend(grouped_local_items);
            out.extend(session_group);
            out
        }
    }

    pub fn get_mention_token(&self) -> Option<MentionToken> {
        let value = &self.deps.text;
        let units = utf16_units(value);
        let pos = self
            .deps
            .selection_start
            .unwrap_or(units.len())
            .min(units.len());
        let lower_bound = self
            .deps
            .inline_text_run_start
            .unwrap_or(0)
            .min(units.len());
        let mut start = pos;
        while start > lower_bound && !js_whitespace(from_utf16(&units[start - 1..start]).chars().next().unwrap_or('\0')) {
            start -= 1;
        }
        start = start.max(lower_bound);
        let word = from_utf16(&units[start..pos]);
        let word_chars: Vec<char> = word.chars().collect();
        let trigger_units = if is_mention_trigger(word_chars.first().copied()) {
            Some(0usize)
        } else {
            trigger_index_after_cjk(&word)
        };
        let trigger = trigger_units?;
        let token = from_utf16(&word.encode_utf16().into_iter().skip(trigger + 1).collect::<Vec<_>>());
        Some(MentionToken {
            token,
            start: start + trigger,
            end: pos,
        })
    }

    fn stop_file_search(&mut self) {
        self.pending_file_search = None;
        self.search_seq += 1;
        self.loading = false;
    }

    /// TS `stillCurrent`: the search is the latest one, the live token is
    /// unchanged and the menu is still open.
    fn search_still_current(&self, seq: u64, token: &str) -> bool {
        if seq != self.search_seq || !self.open {
            return false;
        }
        self.get_mention_token().map(|live| live.token == token).unwrap_or(false)
    }

    fn apply_file_items(&mut self, next: Vec<FileItem>, token: &str) {
        let key = self.items().get(self.active).map(mention_item_key);
        self.file_query = token.to_lowercase();
        self.file_items = next;
        self.restore_active(key.as_deref());
    }

    fn apply_search_results(&mut self, results: Vec<FileItem>, token: &str) {
        self.apply_file_items(results, token);
        self.loading = false;
    }

    pub fn run_pending_file_search(&mut self) -> bool {
        let Some(token) = self.pending_file_search.take() else {
            return false;
        };
        if self.pending_file_search_seq != self.search_seq || self.dismissed || self.session_menu_open {
            self.loading = false;
            return false;
        }
        // A new run bumps the sequence and supersedes any earlier run.
        self.search_seq += 1;
        let run_seq = self.search_seq;
        self.loading = true;
        self.open = true;
        let results = match self.deps.search_files.as_ref() {
            Some(search) => search(&token),
            None => Vec::new(),
        };
        if !self.search_still_current(run_seq, &token) {
            return false;
        }
        self.apply_search_results(results, &token);
        self.loading = false;
        true
    }

    pub fn run_search(&mut self, token: String) -> bool {
        self.search_seq += 1;
        let run_seq = self.search_seq;
        self.loading = true;
        self.open = true;
        let results = match self.deps.search_files.as_ref() {
            Some(search) => search(&token),
            None => Vec::new(),
        };
        if !self.search_still_current(run_seq, &token) {
            return false;
        }
        self.apply_search_results(results, &token);
        self.loading = false;
        true
    }

    fn set_active(&mut self, index: usize) {
        self.active = index;
    }

    pub fn navigate(&mut self, index: usize) {
        self.user_navigated = true;
        self.set_active(index);
    }

    fn restore_active(&mut self, key: Option<&str>) {
        let Some(key) = key else {
            self.set_active(0);
            return;
        };
        if !self.user_navigated {
            self.set_active(0);
            return;
        }
        let index = self
            .items()
            .iter()
            .position(|item| mention_item_key(item) == key);
        self.set_active(index.unwrap_or(0));
    }

    fn schedule_file_search(&mut self, token: String) {
        self.stop_file_search();
        self.loading = true;
        self.open = true;
        self.pending_file_search_seq = self.search_seq;
        self.pending_file_search = Some(token);
    }

    pub fn update(&mut self) {
        let mt = self.get_mention_token();
        if let Some(token) = &mt {
            if self.dismissed_start == Some(token.start) {
                self.close();
                self.dismissed_start = Some(token.start);
                return;
            }
        }
        self.dismissed = false;
        self.user_navigated = false;
        let Some(mt) = mt else {
            self.stop_file_search();
            self.last_token = None;
            self.local_items_enabled = false;
            self.session_menu_open = false;
            self.query.clear();
            self.open = false;
            self.reset_session_search();
            return;
        };
        let token = mt.token;
        self.local_items_enabled = true;
        self.query = token.clone();
        self.schedule_session_search(token.clone());
        if self.session_menu_open {
            self.stop_file_search();
            self.set_active(0);
            self.open = true;
            return;
        }
        if self.last_token.as_deref() != Some(token.as_str()) {
            self.file_items.clear();
        }
        self.last_token = Some(token.clone());
        let skill_list = self.skills_list();
        self.skill_items = if token.is_empty() {
            Vec::new()
        } else {
            rank_skills(&skill_list, &token)
        };
        self.set_active(0);
        if self.deps.search_files.is_none() {
            self.stop_file_search();
            self.file_items.clear();
            self.file_query = token.to_lowercase();
            self.open = !self.items().is_empty();
            return;
        }
        if token.is_empty() {
            self.stop_file_search();
            let results = match self.deps.search_files.as_ref() {
                Some(search) => search(&token),
                None => Vec::new(),
            };
            self.apply_search_results(results, &token);
            return;
        }
        if !self.attachment_items().is_empty() || !self.skill_items.is_empty() {
            self.open = true;
        }
        self.schedule_file_search(token);
    }

    fn stop_session_search(&mut self) {
        self.pending_session_search = None;
        self.session_searching = false;
    }

    fn reset_session_search(&mut self) {
        self.stop_session_search();
        self.session_search_token = None;
        self.found_sessions.clear();
    }

    fn schedule_session_search(&mut self, token: String) {
        if self.session_search_token.as_deref() == Some(token.as_str()) {
            return;
        }
        self.stop_session_search();
        self.session_search_token = Some(token.clone());
        if self.deps.search_sessions.is_none() || token.is_empty() {
            self.found_sessions.clear();
            return;
        }
        self.session_searching = true;
        self.pending_session_search = Some(token);
    }

    pub fn run_pending_session_search(&mut self) -> bool {
        let Some(token) = self.pending_session_search.take() else {
            return false;
        };
        let found = match self.deps.search_sessions.as_ref() {
            Some(search) => search(&token),
            None => Vec::new(),
        };
        self.session_searching = false;
        let key = self.items().get(self.active).map(mention_item_key);
        self.found_sessions = found;
        self.restore_active(key.as_deref());
        if !self.dismissed && !self.items().is_empty() {
            self.open = true;
        }
        true
    }

    pub fn run_session_search(&mut self, token: String) -> bool {
        self.pending_session_search = Some(token);
        self.run_pending_session_search()
    }

    pub fn open_session_menu(&mut self) {
        self.session_menu_open = true;
        self.stop_file_search();
        self.user_navigated = false;
        self.set_active(0);
        self.open = true;
    }

    pub fn leave_session_menu(&mut self) {
        if !self.session_menu_open {
            return;
        }
        self.session_menu_open = false;
        self.update();
    }

    pub fn refresh_skill_items(&mut self) {
        let Some(mt) = self.get_mention_token() else {
            return;
        };
        let key = self.items().get(self.active).map(mention_item_key);
        let skill_list = self.skills_list();
        self.skill_items = if mt.token.is_empty() {
            Vec::new()
        } else {
            rank_skills(&skill_list, &mt.token)
        };
        self.restore_active(key.as_deref());
    }

    pub fn close(&mut self) {
        self.dismissed_start = None;
        self.dismissed = true;
        self.user_navigated = false;
        self.open = false;
        self.file_items.clear();
        self.file_query.clear();
        self.query.clear();
        self.local_items_enabled = false;
        self.session_menu_open = false;
        self.skill_items.clear();
        self.last_token = None;
        self.stop_file_search();
        self.reset_session_search();
    }

    pub fn dismiss(&mut self) {
        let start = self.get_mention_token().map(|token| token.start);
        self.close();
        self.dismissed_start = start;
    }

    pub fn select(&mut self, item: &MentionItem) {
        let Some(mt) = self.get_mention_token() else {
            return;
        };
        if matches!(item, MentionItem::SessionGroup) {
            self.open_session_menu();
            return;
        }
        self.close();
        if let Some(insert) = self.deps.insert_mention.as_mut() {
            if let Some(entry) = mention_entry_of(item) {
                insert(&entry, mt.start, mt.end);
            }
            return;
        }
        let path = match item {
            MentionItem::File { file } | MentionItem::Folder { file } => file.path.clone(),
            _ => return,
        };
        self.deps.text = splice_utf16(&self.deps.text, mt.start, mt.end, &path);
        let new_pos = mt.start + path.encode_utf16().count();
        self.pending_selection = Some((new_pos, new_pos));
    }

    fn completion_needs_quote(completion: &str) -> bool {
        completion
            .chars()
            .any(|ch| js_whitespace(ch) || matches!(ch, '[' | ']' | '\\'))
    }

    pub fn complete(&mut self, item: &MentionItem) {
        let Some(mt) = self.get_mention_token() else {
            return;
        };
        if matches!(
            item,
            MentionItem::Attachment { .. }
                | MentionItem::Browser { .. }
                | MentionItem::SessionGroup
                | MentionItem::Session { .. }
        ) {
            self.select(item);
            return;
        }
        let completion = match item {
            MentionItem::Skill { skill, .. } => skill.name.clone(),
            MentionItem::File { file } | MentionItem::Folder { file } => {
                let trimmed = file.path.trim_end_matches('/').to_string();
                if file_kind(file) == "folder" {
                    format!("{trimmed}/")
                } else {
                    trimmed
                }
            }
            _ => return,
        };
        if Self::completion_needs_quote(&completion) {
            self.select(item);
            return;
        }
        if mention_already_completed(item, &mt.token) {
            return;
        }
        let start = mt.start + 1;
        let end = mt.end;
        if let Some(complete) = self.deps.complete_mention.as_mut() {
            complete(&completion, start, end);
            return;
        }
        self.deps.text = splice_utf16(&self.deps.text, start, end, &completion);
        let new_pos = start + completion.encode_utf16().count();
        self.pending_selection = Some((new_pos, new_pos));
        self.update();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(path: &str, name: &str, kind: &str) -> FileItem {
        FileItem {
            path: path.to_string(),
            name: name.to_string(),
            kind: kind.to_string(),
            matchPositions: Vec::new(),
        }
    }

    fn skill(name: &str, source: &str) -> AppSkill {
        AppSkill {
            name: name.to_string(),
            description: String::new(),
            path: format!("/skills/{name}"),
            source: source.to_string(),
            workspaceDir: "/workspace/project".to_string(),
        }
    }

    fn attachment(att_id: &str, name: &str, kind: AttachmentKind, label: &str) -> AttachmentMentionCandidate {
        AttachmentMentionCandidate {
            entry: AttachmentEntry::new(att_id, att_id, kind, name),
            label: label.to_string(),
        }
    }

    fn session(id: &str, title: &str) -> SessionMentionCandidate {
        SessionMentionCandidate {
            id: id.to_string(),
            workspaceId: "ws".to_string(),
            title: title.to_string(),
            lastPrompt: None,
            workspaceName: None,
            time: String::new(),
        }
    }

    #[core::prelude::v1::test]
    fn ranks_skills_with_tiers_and_source_metadata() {
        let skills = vec![
            skill("deploy", "project"),
            skill("deployment", "user"),
            skill("deploy-helper", "plugin"),
            skill("dpl", "builtin"),
        ];
        let ranked = rank_skills(&skills, "deploy");
        assert_eq!(ranked[0].skill.name, "deploy");
        assert_eq!(ranked[0].tier, 4);
        assert_eq!(ranked[0].positions, vec![0, 1, 2, 3, 4, 5]);
        assert_eq!(ranked[1].tier, 3);
        assert_eq!(ranked[2].tier, 3);
        assert!(rank_skills(&skills, "dpl").iter().any(|entry| entry.tier == 4));
        assert_eq!(skill_match_tier("abcdef", "ace"), 1);
        assert_eq!(skill_match_tier("abcdef", "ac"), 0);
    }

    #[core::prelude::v1::test]
    fn ranks_attachments_and_sessions_with_stable_ties() {
        let attachments = vec![
            attachment("a1", "report-final.pdf", AttachmentKind::File, "Q1"),
            attachment("a2", "report.pdf", AttachmentKind::File, "report"),
            attachment("a3", "notes.txt", AttachmentKind::File, "misc"),
        ];
        let ranked = rank_attachments(&attachments, "report");
        assert_eq!(ranked.len(), 2);
        match &ranked[0] {
            MentionItem::Attachment { attachment, labelMatchPositions, .. } => {
                assert_eq!(attachment.entry.att_id, "a2");
                assert_eq!(labelMatchPositions, &Some(vec![0, 1, 2, 3, 4, 5]));
            }
            _ => panic!("expected attachment"),
        }
        let sessions = vec![
            session("s1", "Report review"),
            session("report", "Other"),
            session("s3", "Unrelated"),
        ];
        let ranked_sessions = rank_sessions(&sessions, "report");
        assert_eq!(ranked_sessions.len(), 2);
        assert_eq!(mention_item_key(&ranked_sessions[0]), "session:report");
        assert_eq!(mention_item_key(&ranked_sessions[1]), "session:s1");
    }

    #[core::prelude::v1::test]
    fn detects_mention_tokens_for_ascii_and_cjk_triggers() {
        let mut menu = use_mention_menu(MentionMenuDeps::new("hello @dep"));
        assert_eq!(
            menu.get_mention_token(),
            Some(MentionToken { token: "dep".into(), start: 6, end: 10 })
        );
        menu.deps.text = "你好＠报告".into();
        assert_eq!(
            menu.get_mention_token(),
            Some(MentionToken { token: "报告".into(), start: 2, end: 5 })
        );
        menu.deps.text = "hello".into();
        assert!(menu.get_mention_token().is_none());
    }

    #[core::prelude::v1::test]
    fn update_builds_ordered_items_and_runs_pending_searches() {
        let mut deps = MentionMenuDeps::new("@re");
        deps.search_files = Some(Box::new(|token| {
            if token == "re" {
                vec![file("src/report.ts", "report.ts", "file"), file("src/report/", "report", "directory")]
            } else {
                Vec::new()
            }
        }));
        deps.skills = Some(Box::new(|| vec![skill("release", "project")]));
        deps.attachments = Some(Box::new(|| {
            vec![attachment("a1", "report.png", AttachmentKind::Image, "report")]
        }));
        deps.search_sessions = Some(Box::new(|token| {
            if token == "re" {
                vec![session("s1", "Release notes")]
            } else {
                Vec::new()
            }
        }));
        let mut menu = use_mention_menu(deps);
        menu.update();
        assert!(menu.open);
        assert_eq!(menu.pending_file_search.as_deref(), Some("re"));
        assert_eq!(menu.pending_session_search.as_deref(), Some("re"));
        let before = menu.items().iter().map(MentionItem::kind).collect::<Vec<_>>();
        assert_eq!(before, vec!["attachment", "skill"]);
        assert!(menu.run_pending_file_search());
        assert!(menu.run_pending_session_search());
        let kinds = menu.items().iter().map(MentionItem::kind).collect::<Vec<_>>();
        assert!(kinds.contains(&"file"));
        assert!(kinds.contains(&"folder"));
        assert!(kinds.contains(&"session-group"));
        assert!(!menu.loading);
    }

    #[core::prelude::v1::test]
    fn select_and_complete_mutate_text_and_keep_dismissal() {
        let mut deps = MentionMenuDeps::new("@rep");
        deps.search_files = Some(Box::new(|_| vec![file("src/report.ts", "report.ts", "file")]));
        let mut menu = use_mention_menu(deps);
        menu.update();
        menu.run_pending_file_search();
        let item = menu.items().into_iter().find(|item| item.kind() == "file").unwrap();
        menu.complete(&item);
        assert_eq!(menu.deps.text, "@src/report.ts");
        assert_eq!(menu.pending_selection, Some((14, 14)));
        menu.deps.text = "@rep".into();
        menu.update();
        menu.run_pending_file_search();
        let item = menu.items().into_iter().find(|item| item.kind() == "file").unwrap();
        menu.select(&item);
        assert_eq!(menu.deps.text, "src/report.ts");
        assert!(menu.dismissed);
        menu.deps.text = "@rep".into();
        menu.update();
        assert!(menu.open);
    }

    #[core::prelude::v1::test]
    fn session_menu_shows_only_session_items_until_left() {
        let mut deps = MentionMenuDeps::new("@s");
        deps.sessions = Some(Box::new(|| vec![session("s1", "Session one")]));
        let mut menu = use_mention_menu(deps);
        menu.update();
        assert_eq!(menu.items(), vec![MentionItem::SessionGroup]);
        menu.select(&MentionItem::SessionGroup);
        assert!(menu.session_menu_open);
        assert_eq!(menu.items().len(), 1);
        assert_eq!(menu.items()[0].kind(), "session");
        menu.leave_session_menu();
        assert!(!menu.session_menu_open);
    }
}