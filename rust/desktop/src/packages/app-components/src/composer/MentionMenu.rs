//! Mention menu component (renderer/composer/MentionMenu.vue).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

impl Desktop {
    pub fn composer_mention_menu_el(&self, th: Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        let menu_shadow = vec![BoxShadow {
            color: hsla(0.0, 0.0, 0.0, 0.08),
            offset: point(px(0.0), px(8.0)),
            blur_radius: px(24.0),
            spread_radius: px(-6.0),
            inset: false,
        }];
        let mut mention_menu: Option<AnyElement> = None;
        let mention_session_cands: Vec<(String, String)> = self
            .mention_query
            .as_deref()
            .map(|q| self.mention_session_candidates(q))
            .unwrap_or_default();
        if self.mention_query.is_some()
            && (!self.mention_results.is_empty() || !mention_session_cands.is_empty())
        {
            let mut menu = div()
                .id("mention-menu")
                .w(px(320.))
                .max_w(relative(0.9))
                .rounded(px(10.))
                .bg(th.bg)
                .border(px(1.))
                .border_color(th.line)
                .shadow(menu_shadow.clone())
                .flex()
                .flex_col()
                .py(px(4.));
            for (mix, rel) in self.mention_results.iter().enumerate() {
                let rel_owned = rel.clone();
                let (file_name, file_dir) = match rel.rsplit_once('/') {
                    Some((d, n)) if !n.is_empty() => (n.to_string(), d.to_string()),
                    _ => (rel.clone(), String::new()),
                };
                let file_is_sel = mix == self.mention_selected;
                menu = menu.child(
                    div()
                        .id(("mention-item", mix))
                        .px(px(12.))
                        .py(px(5.))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .cursor_pointer()
                        .when(file_is_sel, |d| d.bg(th.accent_soft))
                        .hover(|d| d.bg(th.hover))
                        .child(
                            div()
                                .flex_none()
                                .text_size(px(12.))
                                .text_color(th.text)
                                .child(file_name),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(px(12.))
                                .text_color(th.faint)
                                .child(file_dir),
                        )
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _ev, _w, cx| {
                                let value = this.input.read(cx).value().to_string();
                                if let Some(at) = value.rfind('@') {
                                    let pill = serialize_path_mention(&rel_owned, false);
                                    let new_text = format!("{}{pill} ", &value[..at]);
                                    this.input_refill_pending = Some(new_text);
                                }
                                this.mention_query = None;
                                this.mention_results.clear();
                                this.mention_for.clear();
                                cx.notify();
                            }),
                        ),
                );
            }
            if !mention_session_cands.is_empty() {
                menu = menu.child(
                    crate::packages::app_components::src::composer::ComposerMenuSectionLabel::composer_menu_section_label_el(
                        t(self.locale(), "composer.sessions_group"),
                        !self.mention_results.is_empty(),
                        th,
                    ),
                );
                let files_len = self.mention_results.len();
                for (six, (sid, stitle)) in mention_session_cands.iter().enumerate() {
                    let sid_owned = sid.clone();
                    let title_owned = stitle.clone();
                    let is_sel = self.mention_selected == files_len + six;
                    let when_text = self
                        .sessions
                        .iter()
                        .find(|s| &s.id == sid)
                        .map(|s| fmt_relative(&s.updated_at, self.locale()))
                        .unwrap_or_default();
                    menu = menu.child(
                        div()
                            .id(("mention-session", six))
                            .px(px(12.))
                            .py(px(5.))
                            .flex()
                            .flex_1()
                            .flex_row()
                            .items_center()
                            .gap_2()
                            .cursor_pointer()
                            .when(is_sel, |d| d.bg(th.accent_soft))
                            .hover(|d| d.bg(th.hover))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(12.))
                                    .text_color(th.text)
                                    .child(format!("@{stitle}")),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .text_size(px(11.))
                                    .text_color(th.faint)
                                    .child(when_text),
                            )
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _ev, _w, cx| {
                                    let value = this.input.read(cx).value().to_string();
                                    if let Some(at) = value.rfind('@') {
                                        let pill = format!(
                                            "[{}](kimi-code://sessions/{})",
                                            escape_link_text(&title_owned),
                                            encode_wire_component(&sid_owned)
                                        );
                                        let new_text =
                                            format!("{}{pill} ", &value[..at]);
                                        this.input_refill_pending = Some(new_text);
                                    }
                                    this.mention_query = None;
                                    this.mention_results.clear();
                                    this.mention_for.clear();
                                    cx.notify();
                                }),
                            ),
                    );
                }
            }
            menu = menu.child(
                crate::packages::app_components::src::composer::ComposerMenuHints::composer_menu_hints_el(
                    self.locale(),
                    th,
                ),
            );
            mention_menu = Some(menu.into_any_element());
        }
        mention_menu
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MentionMenuSpan {
    pub text: String,
    pub hit: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MentionMenuItem {
    pub kind: String,
    pub capture_id: Option<String>,
    pub att_id: Option<String>,
    pub attachment_kind: Option<String>,
    pub attachment_name: Option<String>,
    pub attachment_label: Option<String>,
    pub thumbnail_url: Option<String>,
    pub preview_url: Option<String>,
    pub file_id: Option<String>,
    pub session_id: Option<String>,
    pub session_title: Option<String>,
    pub session_workspace_name: Option<String>,
    pub session_time: Option<String>,
    pub skill_name: Option<String>,
    pub skill_source: Option<String>,
    pub source_kind: Option<String>,
    pub workspace_label: Option<String>,
    pub file_path: Option<String>,
    pub file_name: Option<String>,
    pub match_positions: Vec<usize>,
    pub label_match_positions: Vec<usize>,
    pub name_match_positions: Vec<usize>,
}

pub trait MentionMenuHost {
    fn translate(&self, key: &str) -> String {
        key.to_string()
    }
}

#[derive(Default)]
pub struct DesktopMentionMenuHost;

impl MentionMenuHost for DesktopMentionMenuHost {
    fn translate(&self, key: &str) -> String {
        let locale = crate::apps::desktop::src::main::app::ui_state::initial_locale();
        let app_locale = match locale.as_str() {
            "zh-CN" | "zh" => crate::packages::app_i18n::src::i18n::Locale::Zh,
            _ => crate::packages::app_i18n::src::i18n::Locale::En,
        };
        crate::packages::app_i18n::src::i18n::t(app_locale, key).to_string()
    }
}

pub struct MentionMenuController;

impl MentionMenuController {
    fn build_spans(text: &str, positions: &[usize], offset: usize) -> Vec<MentionMenuSpan> {
        if text.is_empty() {
            return Vec::new();
        }
        let hits: std::collections::HashSet<usize> = positions.iter().copied().collect();
        let mut spans = Vec::new();
        let mut cur = String::new();
        let mut cur_hit = false;
        let mut started = false;
        for (i, ch) in text.chars().enumerate() {
            let is_hit = hits.contains(&(offset + i));
            if !started {
                cur_hit = is_hit;
                started = true;
            } else if is_hit != cur_hit {
                spans.push(MentionMenuSpan {
                    text: std::mem::take(&mut cur),
                    hit: cur_hit,
                });
                cur_hit = is_hit;
            }
            cur.push(ch);
        }
        if !cur.is_empty() {
            spans.push(MentionMenuSpan { text: cur, hit: cur_hit });
        }
        spans
    }

    pub fn row_key(item: &MentionMenuItem) -> String {
        match item.kind.as_str() {
            "browser" => format!("browser:{}", item.capture_id.as_deref().unwrap_or("")),
            "attachment" => format!("attachment:{}", item.att_id.as_deref().unwrap_or("")),
            "session-group" => "session-group".to_string(),
            "session" => format!("session:{}", item.session_id.as_deref().unwrap_or("")),
            "skill" => format!(
                "skill:{}:{}",
                item.skill_source.as_deref().unwrap_or(""),
                item.skill_name.as_deref().unwrap_or("")
            ),
            _ => item.file_path.clone().unwrap_or_default(),
        }
    }

    pub fn row_section(item: &MentionMenuItem) -> &'static str {
        match item.kind.as_str() {
            "browser" => "browser",
            "attachment" => match item.attachment_kind.as_deref() {
                Some("image" | "video") => "media",
                _ => "file",
            },
            "skill" => "skill",
            "session-group" | "session" => "session",
            _ => "file",
        }
    }

    pub fn starts_section(items: &[MentionMenuItem], index: usize) -> bool {
        if index == 0 {
            return true;
        }
        let (Some(cur), Some(prev)) = (items.get(index), items.get(index - 1)) else {
            return false;
        };
        Self::row_section(cur) != Self::row_section(prev)
    }

    pub fn section_label(host: &dyn MentionMenuHost, item: &MentionMenuItem) -> String {
        if item.kind == "browser" {
            return host.translate("browserReference.group");
        }
        match Self::row_section(item) {
            "media" => host.translate("composer.imagesAndVideos"),
            "skill" => host.translate("mention.skills"),
            "session" => String::new(),
            _ => host.translate("composer.addFiles"),
        }
    }

    pub fn row_icon(item: &MentionMenuItem) -> &'static str {
        match item.kind.as_str() {
            "browser" => "browser",
            "attachment" => match item.attachment_kind.as_deref() {
                Some("image") => "image",
                Some("video") => "video",
                Some("folder") => "folder",
                _ => "file",
            },
            "skill" => "skill",
            "session-group" | "session" => "session",
            "folder" => "folder",
            _ => "file",
        }
    }

    pub fn session_spans(item: &MentionMenuItem) -> Vec<MentionMenuSpan> {
        Self::build_spans(item.session_title.as_deref().unwrap_or(""), &item.match_positions, 0)
    }

    pub fn session_meta(item: &MentionMenuItem) -> String {
        let mut parts = Vec::new();
        if let Some(ws) = item.session_workspace_name.as_deref().filter(|s| !s.is_empty()) {
            parts.push(ws);
        }
        if let Some(t) = item.session_time.as_deref().filter(|s| !s.is_empty()) {
            parts.push(t);
        }
        parts.join(" · ")
    }

    pub fn row_dir(path: &str) -> String {
        let trimmed = path.strip_suffix('/').unwrap_or(path);
        match trimmed.rfind('/') {
            Some(idx) => trimmed[..idx].to_string(),
            None => String::new(),
        }
    }

    pub fn skill_spans(item: &MentionMenuItem) -> Vec<MentionMenuSpan> {
        Self::build_spans(item.skill_name.as_deref().unwrap_or(""), &item.match_positions, 0)
    }

    pub fn skill_workspace_label(item: &MentionMenuItem) -> Option<String> {
        if let Some(ws) = item.workspace_label.as_deref().filter(|s| !s.is_empty()) {
            return Some(ws.to_string());
        }
        item.source_kind.clone().or_else(|| item.skill_source.clone())
    }

    pub fn attachment_label_spans(item: &MentionMenuItem) -> Vec<MentionMenuSpan> {
        Self::build_spans(
            item.attachment_label.as_deref().unwrap_or(""),
            &item.label_match_positions,
            0,
        )
    }

    pub fn attachment_name_spans(item: &MentionMenuItem) -> Vec<MentionMenuSpan> {
        Self::build_spans(
            item.attachment_name.as_deref().unwrap_or(""),
            &item.name_match_positions,
            0,
        )
    }

    pub fn attachment_has_preview(item: &MentionMenuItem) -> bool {
        let is_media = matches!(item.attachment_kind.as_deref(), Some("image" | "video"));
        is_media
            && (item.thumbnail_url.is_some()
                || item.preview_url.is_some()
                || item.file_id.is_some())
    }

    pub fn attachment_uses_local_preview(item: &MentionMenuItem) -> bool {
        item.preview_url
            .as_deref()
            .map(|u| u.starts_with("blob:") || u.starts_with("data:"))
            .unwrap_or(false)
    }

    pub fn name_spans(item: &MentionMenuItem) -> Vec<MentionMenuSpan> {
        let raw_path = item.file_path.as_deref().unwrap_or("");
        let path = raw_path.strip_suffix('/').unwrap_or(raw_path);
        let name = item.file_name.as_deref().unwrap_or("");
        let offset = path.chars().count().saturating_sub(name.chars().count());
        Self::build_spans(name, &item.match_positions, offset)
    }

    pub fn dir_spans(item: &MentionMenuItem) -> Vec<MentionMenuSpan> {
        let dir = Self::row_dir(item.file_path.as_deref().unwrap_or(""));
        Self::build_spans(&dir, &item.match_positions, 0)
    }
}
