//! Port of `apps/desktop/src/renderer/components/chat/ChatHeader.vue` (578 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;
use crate::packages::app_i18n::src::i18n::{t, Locale};

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/components/chat/ChatHeader.vue";
pub const TS_LINES: usize = 578;

pub const TS_FUNCTIONS: &[&str] = &[
    "copyItem",
    "buildHeaderMenuItems",
    "sessionInfoTooltip",
    "commitRename",
    "onRenameEnter",
    "copyFeedback",
    "resetCopyFeedback",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("CopyAction", "type"),
];

pub type CopyAction = String;
pub const COPY_ACTION_VALUES: &[&str] = &["all", "summary", "id", "link"];

pub fn chat_header_el(title: &str, actions: Vec<AnyElement>, th: Theme) -> Div {
    let mut right = div().flex().flex_row().items_center().gap(px(6.));
    for act in actions {
        right = right.child(act);
    }
    div()
        .h(px(44.))
        .flex_none()
        .border_b(px(1.))
        .border_color(th.line)
        .bg(th.bg)
        .px(px(14.))
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(10.))
        .child(div().flex_1().min_w_0().truncate().text_size(px(13.)).font_weight(FontWeight::MEDIUM).text_color(th.text).child(title.to_string()))
        .child(right)
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub sessionInfoEnabled: bool,
    pub debugContextEnabled: bool,
    pub debugContextActive: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeaderMenuItemSpec {
    pub kind: &'static str,
    pub id: String,
    pub label: String,
    pub icon: &'static str,
    pub keep_open: bool,
    pub selected: bool,
}

#[derive(Clone, Debug, Default)]
pub struct HeaderCopyFeedback {
    pub copied_action: Option<String>,
    pub request_seq: u64,
}

impl HeaderCopyFeedback {
    pub fn reset(&mut self) {
        self.request_seq += 1;
        self.copied_action = None;
    }

    pub fn begin(&mut self) -> u64 {
        self.reset();
        self.request_seq
    }

    pub fn complete(&mut self, action: &str, request: u64, ok: bool, menu_open: bool) -> bool {
        if !ok || !menu_open || request != self.request_seq {
            return false;
        }
        self.copied_action = Some(action.to_string());
        true
    }

    pub fn copy_item(&self, action: &str, idle_label: &str, idle_icon: &'static str, locale: Locale) -> (String, &'static str) {
        if self.copied_action.as_deref() == Some(action) {
            (t(locale, "header.copied").to_string(), "check")
        } else {
            (idle_label.to_string(), idle_icon)
        }
    }
}

pub fn session_info_tooltip(session_info_enabled: bool, locale: Locale) -> &'static str {
    if session_info_enabled {
        t(locale, "header.hideSessionInfo")
    } else {
        t(locale, "header.showSessionInfo")
    }
}

pub fn resolved_rename_commit(draft: &str, current_title: &str) -> Option<String> {
    let trimmed = draft.trim();
    if trimmed.is_empty() || trimmed == current_title.trim() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

pub fn should_commit_rename_enter(is_ime: bool) -> bool {
    !is_ime
}

pub fn build_header_menu_items(
    menu_context: &str,
    has_session: bool,
    archived: bool,
    pinned: bool,
    sidebar_tabs: bool,
    session_link_copyable: bool,
    debug_context_enabled: bool,
    debug_context_active: bool,
    feedback: &HeaderCopyFeedback,
    locale: Locale,
) -> Vec<HeaderMenuItemSpec> {
    let mut items = Vec::new();
    let sep = |out: &mut Vec<HeaderMenuItemSpec>| {
        out.push(HeaderMenuItemSpec {
            kind: "separator",
            id: String::new(),
            label: String::new(),
            icon: "",
            keep_open: false,
            selected: false,
        });
    };
    let push = |out: &mut Vec<HeaderMenuItemSpec>, id: &str, label: String, icon: &'static str, keep_open: bool, selected: bool| {
        out.push(HeaderMenuItemSpec {
            kind: "item",
            id: format!("{menu_context}:{id}"),
            label,
            icon,
            keep_open,
            selected,
        });
    };
    if has_session {
        push(&mut items, "rename", t(locale, "header.renameSession").to_string(), "pencil", false, false);
        if !archived {
            push(
                &mut items,
                "pin",
                t(locale, if pinned { "header.unpinSession" } else { "header.pinSession" }).to_string(),
                if pinned { "unpin" } else { "pin" },
                false,
                false,
            );
        }
        push(&mut items, "fork", t(locale, "header.forkSession").to_string(), "git-fork", false, false);
        sep(&mut items);
    }
    let (all_label, all_icon) = feedback.copy_item("all", t(locale, "header.copyAll"), "copy", locale);
    push(&mut items, "copy-all", all_label, all_icon, true, false);
    let (sum_label, sum_icon) = feedback.copy_item("summary", t(locale, "header.copyFinalSummary"), "file-text", locale);
    push(&mut items, "copy-summary", sum_label, sum_icon, true, false);
    if has_session {
        let (id_label, id_icon) = feedback.copy_item("id", t(locale, "header.copySessionId"), "copy", locale);
        push(&mut items, "copy-id", id_label, id_icon, true, false);
        if session_link_copyable {
            let (link_label, link_icon) = feedback.copy_item("link", t(locale, "header.copySessionLink"), "link", locale);
            push(&mut items, "copy-link", link_label, link_icon, true, false);
        }
        push(&mut items, "export", t(locale, "header.exportSession").to_string(), "download", false, false);
        if !archived {
            push(&mut items, "reload", t(locale, "header.reloadSession").to_string(), "refresh", false, false);
        }
        if !archived || sidebar_tabs {
            sep(&mut items);
        }
        if archived && sidebar_tabs {
            push(&mut items, "restore", t(locale, "header.reopenSession").to_string(), "undo", false, false);
        }
        if !archived {
            push(
                &mut items,
                "archive",
                t(locale, if sidebar_tabs { "header.markSessionDone" } else { "header.archiveSession" }).to_string(),
                if sidebar_tabs { "state-done" } else { "archive" },
                false,
                false,
            );
        }
    }
    if debug_context_enabled {
        sep(&mut items);
        push(
            &mut items,
            "toggle-debug-context",
            t(locale, "header.debugContextMenu").to_string(),
            "microscope",
            false,
            debug_context_active,
        );
    }
    items
}

pub fn parse_header_menu_action<'a>(menu_context: &str, item_id: &'a str) -> Option<&'a str> {
    let (ctx, action) = item_id.split_once(':')?;
    if ctx == menu_context { Some(action) } else { None }
}


use crate::packages::app_components::src::composables::useAnchoredMenu::MenuRect;
use crate::packages::app_core::src::lib::session_route::sessionLink;

#[derive(Clone, Debug, PartialEq)]
pub enum ChatHeaderEvent {
    CopyAll,
    CopyFinalSummary,
    TogglePin(String),
    ToggleSessionInfo,
    ToggleDebugContext,
    CopySessionId(String),
    CopySessionLink(String),
    RenameSession { id: String, title: String },
    ForkSession(String),
    ExportSession(String),
    ReloadSession(String),
    ArchiveSession(String),
    RestoreSession(String),
    Track { name: String, payload: Value },
}

#[derive(Clone, Debug, PartialEq)]
pub struct HeaderMenuStyle {
    pub top: i64,
    pub left: i64,
    pub transform_origin: String,
    pub pop_shift: &'static str,
}

#[derive(Clone, Debug)]
pub struct ChatHeaderState {
    pub props: Props,
    pub locale: Locale,
    pub session_id: Option<String>,
    pub workspace_name: Option<String>,
    pub panel_root: Option<String>,
    pub session_title: String,
    pub archived: bool,
    pub pinned: bool,
    pub sidebar_tabs: bool,
    pub session_link_copyable: bool,
    pub menu_open: bool,
    pub menu_style: Option<HeaderMenuStyle>,
    pub listeners_attached: bool,
    pub feedback: HeaderCopyFeedback,
    pub copied_deadline: Option<f64>,
    pub renaming: bool,
    pub rename_value: String,
    pub focus_rename_requested: bool,
    pub menu_context: String,
    pub events: Vec<ChatHeaderEvent>,
}

impl Default for ChatHeaderState {
    fn default() -> Self {
        Self {
            props: Props {
                sessionInfoEnabled: true,
                ..Props::default()
            },
            locale: Locale::En,
            session_id: None,
            workspace_name: None,
            panel_root: None,
            session_title: String::new(),
            archived: false,
            pinned: false,
            sidebar_tabs: false,
            session_link_copyable: false,
            menu_open: false,
            menu_style: None,
            listeners_attached: false,
            feedback: HeaderCopyFeedback::default(),
            copied_deadline: None,
            renaming: false,
            rename_value: String::new(),
            focus_rename_requested: false,
            menu_context: "ctx".into(),
            events: Vec::new(),
        }
    }
}

impl ChatHeaderState {
    pub fn session_info_tooltip(&self) -> &'static str {
        session_info_tooltip(self.props.sessionInfoEnabled, self.locale)
    }

    pub fn menu_items(&self) -> Vec<HeaderMenuItemSpec> {
        build_header_menu_items(
            &self.menu_context,
            self.session_id.is_some(),
            self.archived,
            self.pinned,
            self.sidebar_tabs,
            self.session_link_copyable,
            self.props.debugContextEnabled,
            self.props.debugContextActive,
            &self.feedback,
            self.locale,
        )
    }

    pub fn toggle_menu(
        &mut self,
        trigger: Option<MenuRect>,
        menu_width: f64,
        menu_height: f64,
        viewport_width: f64,
        viewport_height: f64,
    ) -> bool {
        if self.menu_open {
            self.close_menu();
            return false;
        }
        self.menu_open = true;
        self.listeners_attached = true;
        if let Some(rect) = trigger {
            let gap = 4.0;
            let margin = 8.0;
            let mut top = rect.bottom + gap;
            let mut flipped = false;
            if top + menu_height > viewport_height - margin {
                top = margin.max(rect.top - menu_height - gap);
                flipped = true;
            }
            let mut left = rect.left;
            let mut align_right = false;
            if left + menu_width > viewport_width - margin {
                left = margin.max(rect.right - menu_width);
                align_right = true;
            }
            self.menu_style = Some(HeaderMenuStyle {
                top: top.round() as i64,
                left: left.round() as i64,
                transform_origin: format!(
                    "{} {}",
                    if flipped { "bottom" } else { "top" },
                    if align_right { "right" } else { "left" }
                ),
                pop_shift: if flipped { "2px" } else { "-2px" },
            });
        }
        true
    }

    pub fn close_menu(&mut self) -> bool {
        let was_open = self.menu_open;
        self.menu_open = false;
        self.listeners_attached = false;
        self.reset_copy_feedback();
        was_open
    }

    pub fn on_doc_click(&mut self, inside_menu: bool, inside_trigger: bool) -> bool {
        if inside_menu || inside_trigger {
            return false;
        }
        self.close_menu()
    }

    pub fn on_resize(&mut self) -> bool {
        self.close_menu()
    }

    pub fn on_menu_keydown(&mut self, key: &str) -> bool {
        if key != "Escape" || !self.menu_open {
            return false;
        }
        self.close_menu()
    }

    pub fn reset_copy_feedback(&mut self) {
        self.feedback.reset();
        self.copied_deadline = None;
    }

    pub fn bind_dom_menu(&mut self) {
        self.listeners_attached = true;
    }

    pub fn unbind_dom_menu(&mut self) {
        self.listeners_attached = false;
    }

    pub fn copy_feedback(&mut self, action: &str, request: u64, ok: bool) -> bool {
        self.complete_copy_feedback(action, request, ok)
    }

    pub fn complete_copy_feedback(&mut self, action: &str, request: u64, ok: bool) -> bool {
        let applied = self
            .feedback
            .complete(action, request, ok, self.menu_open);
        if applied {
            self.copied_deadline = Some(0.0);
        }
        applied
    }

    pub fn on_copy_all(&mut self) {
        self.reset_copy_feedback();
        self.track("copyAll");
        self.events.push(ChatHeaderEvent::CopyAll);
    }

    pub fn on_copy_final_summary(&mut self) {
        self.reset_copy_feedback();
        self.track("copyFinalSummary");
        self.events.push(ChatHeaderEvent::CopyFinalSummary);
    }

    pub fn copy_session_id(&mut self, ok: bool, now_ms: f64) -> Option<String> {
        let id = self.session_id.clone()?;
        self.track_clipboard_action("copySessionId");
        self.events.push(ChatHeaderEvent::CopySessionId(id.clone()));
        if ok {
            let request = self.feedback.begin();
            if self.complete_copy_feedback("id", request, true) {
                self.copied_deadline = Some(now_ms + 2000.0);
            }
        }
        Some(id)
    }

    pub fn copy_session_link(&mut self, ok: bool, now_ms: f64) -> Option<String> {
        let id = self.session_id.clone()?;
        let link = sessionLink(&id);
        self.track_clipboard_action("copySessionLink");
        self.events.push(ChatHeaderEvent::CopySessionLink(link.clone()));
        if ok {
            let request = self.feedback.begin();
            if self.complete_copy_feedback("link", request, true) {
                self.copied_deadline = Some(now_ms + 2000.0);
            }
        }
        Some(link)
    }

    pub fn tick(&mut self, now_ms: f64) -> bool {
        if self
            .copied_deadline
            .is_some_and(|deadline| deadline > 0.0 && deadline <= now_ms)
        {
            self.reset_copy_feedback();
            return true;
        }
        false
    }

    pub fn start_rename(&mut self) -> bool {
        self.close_menu();
        if self.session_id.is_none() {
            return false;
        }
        self.track("rename");
        self.renaming = true;
        self.rename_value = self.session_title.clone();
        self.focus_rename_requested = true;
        true
    }

    pub fn commit_rename(&mut self) -> Option<String> {
        let new_title = resolved_rename_commit(&self.rename_value, &self.session_title);
        self.renaming = false;
        let id = self.session_id.clone()?;
        let title = new_title?;
        self.events.push(ChatHeaderEvent::RenameSession {
            id,
            title: title.clone(),
        });
        Some(title)
    }

    pub fn on_rename_enter(&mut self, is_ime: bool) -> Option<String> {
        if !should_commit_rename_enter(is_ime) {
            return None;
        }
        self.commit_rename()
    }

    pub fn cancel_rename(&mut self) {
        self.renaming = false;
    }

    pub fn toggle_pin(&mut self) -> bool {
        let Some(id) = self.session_id.clone() else {
            return false;
        };
        self.track(if self.pinned { "unpin" } else { "pin" });
        self.close_menu();
        self.events.push(ChatHeaderEvent::TogglePin(id));
        true
    }

    pub fn fork_session(&mut self) -> bool {
        let Some(id) = self.session_id.clone() else {
            return false;
        };
        self.track("fork");
        self.close_menu();
        self.events.push(ChatHeaderEvent::ForkSession(id));
        true
    }

    pub fn export_session(&mut self) -> bool {
        let Some(id) = self.session_id.clone() else {
            return false;
        };
        self.track("export");
        self.close_menu();
        self.events.push(ChatHeaderEvent::ExportSession(id));
        true
    }

    pub fn reload_session(&mut self) -> bool {
        let Some(id) = self.session_id.clone() else {
            return false;
        };
        self.track("reload");
        self.close_menu();
        self.events.push(ChatHeaderEvent::ReloadSession(id));
        true
    }

    pub fn start_archive(&mut self) -> bool {
        let Some(id) = self.session_id.clone() else {
            return false;
        };
        self.track("archive");
        self.close_menu();
        self.events.push(ChatHeaderEvent::ArchiveSession(id));
        true
    }

    pub fn start_restore(&mut self) -> bool {
        let Some(id) = self.session_id.clone() else {
            return false;
        };
        self.track("restore");
        self.close_menu();
        self.events.push(ChatHeaderEvent::RestoreSession(id));
        true
    }

    pub fn on_toggle_debug_context(&mut self) {
        self.close_menu();
        self.events.push(ChatHeaderEvent::ToggleDebugContext);
    }

    pub fn toggle_session_info(&mut self) {
        self.events.push(ChatHeaderEvent::ToggleSessionInfo);
    }

    pub fn on_session_or_panel_change(&mut self) {
        self.menu_context = format!("ctx-{}", self.session_id.as_deref().unwrap_or(""));
        self.close_menu();
    }

    fn track(&mut self, action: &str) {
        self.events.push(ChatHeaderEvent::Track {
            name: "session_menu_action".into(),
            payload: json!({ "action": action }),
        });
    }

    fn track_clipboard_action(&mut self, action: &str) {
        self.track(action);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn builds_menu_and_validates_context_prefix_and_copy_feedback() {
        let mut fb = HeaderCopyFeedback::default();
        let req = fb.begin();
        assert!(!fb.complete("all", req - 1, true, true));
        assert!(!fb.complete("all", req, false, true));
        assert!(!fb.complete("all", req, true, false));
        assert!(fb.complete("all", req, true, true));

        let items = build_header_menu_items("ctx1", true, false, true, true, true, true, true, &fb, Locale::En);
        assert!(items.iter().any(|i| i.id == "ctx1:copy-all" && i.icon == "check" && i.keep_open));
        assert!(items.iter().any(|i| i.id == "ctx1:pin" && i.icon == "unpin"));
        assert!(items.iter().any(|i| i.id == "ctx1:archive" && i.icon == "state-done"));
        assert!(items.iter().any(|i| i.id == "ctx1:toggle-debug-context" && i.selected));
        assert_eq!(parse_header_menu_action("ctx1", "ctx1:fork"), Some("fork"));
        assert_eq!(parse_header_menu_action("ctx2", "ctx1:fork"), None);
        assert_eq!(resolved_rename_commit("  New Title ", "Old"), Some("New Title".into()));
        assert_eq!(resolved_rename_commit("Old", "Old"), None);
        assert_eq!(resolved_rename_commit("   ", "Old"), None);
        assert!(!should_commit_rename_enter(true));
        assert!(should_commit_rename_enter(false));
    }
}
