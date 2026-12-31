//! Port of `packages/app-components/src/chat/FileContextMenuHost.vue` (336 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;
use crate::packages::app_client::src::contracts::OpenInService;
use crate::packages::app_client::src::stores::warnings::WarningNotice;
use crate::packages::app_components::src::chat::fileContextMenu::{
    close_file_context_menu, is_absolute_file_path, resolve_file_menu_path,
    use_file_context_menu_state, FileContextMenuState,
};
use crate::packages::app_i18n::src::i18n::{t, Locale};

pub const TS_SOURCE: &str = "packages/app-components/src/chat/FileContextMenuHost.vue";
pub const TS_LINES: usize = 336;

pub const TS_FUNCTIONS: &[&str] = &[
    "closeOpenWithMenu",
    "openOpenWithMenu",
    "onDocPointer",
    "onDocKeydown",
    "moveFocus",
    "onParentMenuKeydown",
    "onSubmenuKeydown",
    "detach",
    "reveal",
    "openDefault",
    "openApp",
    "addToChat",
    "copyPath",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub const MENU_MARGIN: f64 = 8.0;
pub const SUBMENU_GAP: f64 = 4.0;

pub fn file_context_menu_host_el(items: &[String], th: Theme) -> Div {
    let mut menu = div()
        .rounded(px(8.))
        .border(px(1.))
        .border_color(th.line)
        .bg(th.bg)
        .p(px(4.))
        .flex()
        .flex_col()
        .gap(px(2.));
    for item in items {
        menu = menu.child(
            div()
                .rounded(px(6.))
                .px(px(8.))
                .py(px(4.))
                .text_size(px(12.))
                .text_color(th.text)
                .child(item.clone()),
        );
    }
    menu
}

#[derive(Clone, Debug, PartialEq)]
pub struct HomePathState {
    pub home_path: String,
    pub home_pending: bool,
    pub seq: u64,
}

impl Default for HomePathState {
    fn default() -> Self {
        Self { home_path: String::new(), home_pending: false, seq: 0 }
    }
}

impl HomePathState {
    pub fn watch(&mut self, open: bool, path: &str) -> Option<u64> {
        self.seq += 1;
        self.home_path.clear();
        self.home_pending = open && (path == "~" || path.starts_with("~/"));
        self.home_pending.then_some(self.seq)
    }

    pub fn set_home(&mut self, seq: u64, home: String) {
        if seq == self.seq {
            self.home_path = home;
            self.home_pending = false;
        }
    }

    pub fn fail_home(&mut self, seq: u64) {
        if seq == self.seq {
            self.home_pending = false;
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct CatalogState {
    pub catalog: Vec<crate::packages::app_client::src::contracts::OpenInAppEntry>,
    pub seq: u64,
}

impl Default for CatalogState {
    fn default() -> Self {
        Self { catalog: Vec::new(), seq: 0 }
    }
}

impl CatalogState {
    pub fn watch(
        &mut self,
        open: bool,
        can_open_with: bool,
        path: &str,
        service: Option<&dyn OpenInService>,
    ) -> bool {
        self.seq += 1;
        let seq = self.seq;
        self.catalog.clear();
        if !open || !can_open_with {
            return false;
        }
        let Some(service) = service else {
            return false;
        };
        match service.catalog(Some("file"), Some(path)) {
            Ok(apps) => {
                if seq == self.seq {
                    self.catalog = apps;
                }
            }
            Err(_) => {
                if seq == self.seq {
                    self.catalog.clear();
                }
            }
        }
        true
    }

    pub fn available_apps(&self) -> Vec<crate::packages::app_client::src::contracts::OpenInAppEntry> {
        self.catalog
            .iter()
            .filter(|app| app.id != "finder" && app.id != "explorer")
            .cloned()
            .collect()
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FileMenuPermissions {
    pub can_reveal: bool,
    pub can_open_with: bool,
    pub can_add_to_chat: bool,
    pub can_copy_path: bool,
}

pub fn is_markdown_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    lower.ends_with(".md") || lower.ends_with(".markdown") || lower.ends_with(".mdx")
}

pub fn compute_permissions(
    state: &FileContextMenuState,
    target_path: &str,
    home_pending: bool,
    local_workspace: bool,
    has_reveal: bool,
    has_open_default: bool,
    has_open_service: bool,
    has_insert_mention: bool,
) -> FileMenuPermissions {
    let absolute = is_absolute_file_path(target_path);
    FileMenuPermissions {
        can_reveal: has_reveal && local_workspace && !state.deleted && absolute,
        can_open_with: has_open_default
            && has_open_service
            && local_workspace
            && state.kind == "file"
            && !state.deleted
            && !state.symlink
            && absolute
            && is_markdown_path(target_path),
        can_add_to_chat: has_insert_mention && !state.deleted,
        can_copy_path: !home_pending,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct MenuLayoutStyle {
    pub top: f64,
    pub left: f64,
}

impl MenuLayoutStyle {
    pub fn top_style(&self) -> String {
        format!("{}px", self.top.round())
    }

    pub fn left_style(&self) -> String {
        format!("{}px", self.left.round())
    }

    pub fn as_map(&self) -> Vec<(String, String)> {
        vec![
            ("top".to_string(), self.top_style()),
            ("left".to_string(), self.left_style()),
        ]
    }
}

pub fn position_context_menu(
    x: f64,
    y: f64,
    menu_width: f64,
    menu_height: f64,
    viewport_width: f64,
    viewport_height: f64,
) -> MenuLayoutStyle {
    let mut top = y;
    if top + menu_height > viewport_height - MENU_MARGIN {
        top = MENU_MARGIN.max(y - menu_height);
    }
    let mut left = x;
    if left + menu_width > viewport_width - MENU_MARGIN {
        left = MENU_MARGIN.max(x - menu_width);
    }
    MenuLayoutStyle { top, left }
}

pub fn position_open_with_submenu(
    anchor_left: f64,
    anchor_right: f64,
    anchor_top: f64,
    menu_width: f64,
    menu_height: f64,
    viewport_width: f64,
    viewport_height: f64,
) -> MenuLayoutStyle {
    let mut left = anchor_right + SUBMENU_GAP;
    if left + menu_width > viewport_width - MENU_MARGIN {
        left = MENU_MARGIN.max(anchor_left - menu_width - SUBMENU_GAP);
    }
    left = left.min((viewport_width - menu_width - MENU_MARGIN).max(MENU_MARGIN));
    let mut top = anchor_top - SUBMENU_GAP;
    if top + menu_height > viewport_height - MENU_MARGIN {
        top = MENU_MARGIN.max(viewport_height - menu_height - MENU_MARGIN);
    }
    MenuLayoutStyle { top, left }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EscapeOutcome {
    pub stop_propagation: bool,
    pub close_submenu: bool,
    pub focus_parent_item: bool,
    pub close_menu: bool,
}

pub fn on_doc_keydown(key: &str, open_with_open: bool) -> EscapeOutcome {
    if key != "Escape" {
        return EscapeOutcome::default();
    }
    if open_with_open {
        EscapeOutcome {
            stop_propagation: true,
            close_submenu: true,
            focus_parent_item: true,
            close_menu: false,
        }
    } else {
        EscapeOutcome {
            stop_propagation: true,
            close_submenu: false,
            focus_parent_item: false,
            close_menu: true,
        }
    }
}

pub fn doc_pointer_closes(target_inside_menu: bool, target_inside_submenu: bool) -> bool {
    !target_inside_menu && !target_inside_submenu
}

pub fn move_menu_focus(
    key: &str,
    current_index: i64,
    item_count: i64,
) -> Option<usize> {
    if item_count <= 0 {
        return None;
    }
    let next = match key {
        "Home" => 0,
        "End" => item_count - 1,
        "ArrowDown" => (current_index + 1 + item_count).rem_euclid(item_count),
        "ArrowUp" => (current_index - 1 + item_count).rem_euclid(item_count),
        _ => return None,
    };
    Some(next as usize)
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ParentKeyOutcome {
    pub prevented: bool,
    pub stop_propagation: bool,
    pub open_submenu: bool,
    pub focus_first_submenu: bool,
    pub focus_index: Option<usize>,
}

pub fn on_parent_menu_keydown(
    key: &str,
    target_inside_open_with: bool,
    current_index: i64,
    item_count: i64,
) -> ParentKeyOutcome {
    if key == "ArrowRight" && target_inside_open_with {
        return ParentKeyOutcome {
            prevented: true,
            stop_propagation: true,
            open_submenu: true,
            focus_first_submenu: true,
            focus_index: None,
        };
    }
    match move_menu_focus(key, current_index, item_count) {
        Some(index) => ParentKeyOutcome {
            prevented: true,
            stop_propagation: true,
            open_submenu: false,
            focus_first_submenu: false,
            focus_index: Some(index),
        },
        None => ParentKeyOutcome::default(),
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SubmenuKeyOutcome {
    pub prevented: bool,
    pub stop_propagation: bool,
    pub close_submenu: bool,
    pub focus_parent_item: bool,
    pub focus_index: Option<usize>,
}

pub fn on_submenu_keydown(
    key: &str,
    current_index: i64,
    item_count: i64,
) -> SubmenuKeyOutcome {
    if key == "ArrowLeft" {
        return SubmenuKeyOutcome {
            prevented: true,
            stop_propagation: true,
            close_submenu: true,
            focus_parent_item: true,
            focus_index: None,
        };
    }
    match move_menu_focus(key, current_index, item_count) {
        Some(index) => SubmenuKeyOutcome {
            prevented: true,
            stop_propagation: true,
            close_submenu: false,
            focus_parent_item: false,
            focus_index: Some(index),
        },
        None => SubmenuKeyOutcome::default(),
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct FileContextMenuHostState {
    pub menu_style: Vec<(String, String)>,
    pub open_with_menu_open: bool,
    pub submenu_style: Vec<(String, String)>,
    pub listeners_attached: bool,
    pub focus_first_menu_item: bool,
    pub focus_parent_item: bool,
    pub focus_first_submenu_item: bool,
    pub home: HomePathState,
    pub catalog: CatalogState,
}

impl Default for FileContextMenuHostState {
    fn default() -> Self {
        Self {
            menu_style: Vec::new(),
            open_with_menu_open: false,
            submenu_style: Vec::new(),
            listeners_attached: false,
            focus_first_menu_item: false,
            focus_parent_item: false,
            focus_first_submenu_item: false,
            home: HomePathState::default(),
            catalog: CatalogState::default(),
        }
    }
}

impl FileContextMenuHostState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn close_open_with_menu(&mut self) {
        self.open_with_menu_open = false;
    }

    pub fn open_open_with_menu(
        &mut self,
        can_open_with: bool,
        anchor: Option<(f64, f64, f64)>,
        menu_size: Option<(f64, f64)>,
        viewport: (f64, f64),
        focus_first: bool,
    ) -> bool {
        if !can_open_with {
            return false;
        }
        self.open_with_menu_open = true;
        if let (Some((left, right, top)), Some((menu_w, menu_h))) = (anchor, menu_size) {
            let layout = position_open_with_submenu(
                left,
                right,
                top,
                menu_w,
                menu_h,
                viewport.0,
                viewport.1,
            );
            self.submenu_style = layout.as_map();
            if focus_first {
                self.focus_first_submenu_item = true;
            }
        }
        true
    }

    pub fn detach(&mut self) {
        self.listeners_attached = false;
    }

    pub fn on_doc_keydown(&mut self, key: &str) -> EscapeOutcome {
        let outcome = on_doc_keydown(key, self.open_with_menu_open);
        if outcome.close_submenu {
            self.open_with_menu_open = false;
            self.focus_parent_item = true;
        } else if outcome.close_menu {
            close_file_context_menu();
        }
        outcome
    }

    pub fn on_doc_pointer(&mut self, target_inside_menu: bool, target_inside_submenu: bool) -> bool {
        if doc_pointer_closes(target_inside_menu, target_inside_submenu) {
            close_file_context_menu();
            true
        } else {
            false
        }
    }

    pub fn state(&self) -> FileContextMenuState {
        use_file_context_menu_state()
    }

    pub fn watch_menu_open(
        &mut self,
        open: bool,
        x: f64,
        y: f64,
        menu_size: Option<(f64, f64)>,
        viewport: (f64, f64),
    ) {
        self.detach();
        self.close_open_with_menu();
        if !open {
            return;
        }
        self.listeners_attached = true;
        if let Some((menu_w, menu_h)) = menu_size {
            let layout = position_context_menu(x, y, menu_w, menu_h, viewport.0, viewport.1);
            self.menu_style = layout.as_map();
        }
        self.focus_first_menu_item = true;
    }

    pub fn take_focus_first_menu(&mut self) -> bool {
        std::mem::take(&mut self.focus_first_menu_item)
    }

    pub fn take_focus_parent_item(&mut self) -> bool {
        std::mem::take(&mut self.focus_parent_item)
    }

    pub fn take_focus_first_submenu(&mut self) -> bool {
        std::mem::take(&mut self.focus_first_submenu_item)
    }

    pub fn style_value<'a>(style: &'a [(String, String)], key: &str) -> Option<&'a str> {
        style.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
    }
}

fn error_warning(locale: Locale, key: &str) -> WarningNotice {
    let title = t(locale, key).to_string();
    let key = crate::packages::app_client::src::stores::warnings::warning_key_for(
        "error",
        &title,
        "",
        &[],
        &None,
    );
    WarningNotice {
        severity: "error".to_string(),
        title,
        message: String::new(),
        details: Vec::new(),
        copy_link: None,
        position: "bottom-right".to_string(),
        persistent: false,
        key,
    }
}

pub fn reveal_target(
    target_path: &str,
    reveal_in_folder: Option<&dyn Fn(&str) -> bool>,
    locale: Locale,
) -> Option<WarningNotice> {
    close_file_context_menu();
    let reveal = reveal_in_folder?;
    if reveal(target_path) {
        None
    } else {
        Some(error_warning(locale, "mediaPreview.revealFailed"))
    }
}

pub fn open_target_default(
    target_path: &str,
    open_with_default_app: Option<&dyn Fn(&str) -> bool>,
    locale: Locale,
) -> Option<WarningNotice> {
    close_file_context_menu();
    let open = open_with_default_app?;
    if open(target_path) {
        None
    } else {
        Some(error_warning(locale, "mediaPreview.openFailed"))
    }
}

pub fn open_target_with_app(
    target_path: &str,
    app_id: &str,
    open_in_service: Option<&dyn OpenInService>,
    locale: Locale,
) -> Option<WarningNotice> {
    close_file_context_menu();
    let service = open_in_service?;
    match service.open(app_id, target_path, None) {
        Ok(true) => None,
        _ => Some(error_warning(locale, "mediaPreview.openFailed")),
    }
}

pub fn add_target_to_chat(
    state: &FileContextMenuState,
    insert_path_mention: Option<&dyn Fn(&str, &str)>,
) {
    close_file_context_menu();
    if let Some(insert) = insert_path_mention {
        insert(&state.path, state.kind);
    }
}

pub fn copy_target_path(
    target_path: &str,
    copy_text: &dyn Fn(&str) -> bool,
    locale: Locale,
) -> Option<WarningNotice> {
    close_file_context_menu();
    if copy_text(target_path) {
        None
    } else {
        Some(error_warning(locale, "mediaPreview.copyFailed"))
    }
}

/// `moveFocus`: cycles focus index within enabled menu items.
pub fn move_focus(current: Option<usize>, count: usize, delta: i32) -> Option<usize> {
    if count == 0 {
        return None;
    }
    let len = count as i32;
    let next = match current {
        None => if delta >= 0 { 0 } else { len - 1 },
        Some(i) => (i as i32 + delta + len) % len,
    };
    Some(next as usize)
}

/// `openApp`: dispatches opening a target path in a chosen external app.
pub fn reveal(
    target_path: &str,
    reveal_in_folder: Option<&dyn Fn(&str) -> bool>,
    locale: Locale,
) -> Option<WarningNotice> {
    reveal_target(target_path, reveal_in_folder, locale)
}

pub fn open_default(
    target_path: &str,
    open_with_default_app: Option<&dyn Fn(&str) -> bool>,
    locale: Locale,
) -> Option<WarningNotice> {
    open_target_default(target_path, open_with_default_app, locale)
}

pub fn add_to_chat(
    state: &FileContextMenuState,
    insert_path_mention: Option<&dyn Fn(&str, &str)>,
) {
    add_target_to_chat(state, insert_path_mention);
}

pub fn copy_path(
    target_path: &str,
    copy_text: &dyn Fn(&str) -> bool,
    locale: Locale,
) -> Option<WarningNotice> {
    copy_target_path(target_path, copy_text, locale)
}

pub fn open_app(
    app_id: &str,
    target_path: &str,
    opener: &mut dyn FnMut(&str, &str) -> Result<(), String>,
) -> Result<(), String> {
    close_file_context_menu();
    opener(app_id, target_path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::app_client::src::contracts::OpenInAppEntry;

    fn menu_state() -> FileContextMenuState {
        FileContextMenuState {
            open: true,
            x: 300.0,
            y: 200.0,
            path: "docs/readme.md".into(),
            kind: "file",
            cwd: Some("/work".into()),
            deleted: false,
            symlink: false,
        }
    }

    #[core::prelude::v1::test]
    fn home_watch_handles_tilde_only_when_open() {
        let mut home = HomePathState::default();
        assert_eq!(home.watch(true, "docs/a.md"), None);
        assert!(!home.home_pending);
        let seq = home.watch(true, "~/notes.md").unwrap();
        assert!(home.home_pending);
        home.set_home(seq + 1, "/ignored".into());
        assert_eq!(home.home_path, "");
        home.set_home(seq, "/home/u".into());
        assert_eq!(home.home_path, "/home/u");
        assert!(!home.home_pending);
        let seq = home.watch(true, "~").unwrap();
        home.fail_home(seq);
        assert!(!home.home_pending);
        assert_eq!(home.watch(false, "~/x").is_none(), true);
    }

    #[core::prelude::v1::test]
    fn permissions_follow_workspace_kind_and_markdown() {
        let mut state = menu_state();
        let permissions = compute_permissions(&state, "/work/docs/readme.md", false, true, true, true, true, true);
        assert_eq!(permissions, FileMenuPermissions { can_reveal: true, can_open_with: true, can_add_to_chat: true, can_copy_path: true });
        let permissions = compute_permissions(&state, "/work/docs/readme.MDX", false, true, false, true, true, true);
        assert!(permissions.can_open_with);
        assert!(!permissions.can_reveal);
        let remote = compute_permissions(&state, "/work/docs/readme.MDX", false, false, true, true, true, true);
        assert!(!remote.can_open_with);
        assert!(!remote.can_reveal);
        state.kind = "directory".into();
        assert!(!compute_permissions(&state, "/work/docs/readme.md", false, true, true, true, true, true).can_open_with);
        state.kind = "file".into();
        state.deleted = true;
        let permissions = compute_permissions(&state, "/work/docs/readme.md", true, true, true, true, true, true);
        assert!(!permissions.can_reveal && !permissions.can_open_with && !permissions.can_add_to_chat && !permissions.can_copy_path);
        state.deleted = false;
        state.symlink = true;
        assert!(!compute_permissions(&state, "/work/docs/readme.md", false, true, true, true, true, true).can_open_with);
        assert!(!compute_permissions(&state, "readme.md", false, true, true, true, true, true).can_open_with);
    }

    #[core::prelude::v1::test]
    fn positions_menu_and_submenu_inside_viewport() {
        let style = position_context_menu(300.0, 200.0, 120.0, 100.0, 400.0, 300.0);
        assert_eq!((style.top, style.left), (100.0, 180.0));
        assert_eq!(style.as_map(), vec![("top".into(), "100px".into()), ("left".into(), "180px".into())]);
        let edge = position_context_menu(2.0, 2.0, 50.0, 50.0, 400.0, 300.0);
        assert_eq!((edge.top, edge.left), (2.0, 2.0));
        let submenu = position_open_with_submenu(300.0, 420.0, 200.0, 160.0, 120.0, 500.0, 300.0);
        assert_eq!(submenu.left, 136.0);
        assert_eq!(submenu.top, 172.0);
        let fallback = position_open_with_submenu(10.0, 30.0, 50.0, 100.0, 100.0, 500.0, 300.0);
        assert_eq!(fallback.left, 34.0);
        let high = position_open_with_submenu(10.0, 30.0, 290.0, 100.0, 100.0, 500.0, 300.0);
        assert_eq!(high.top, 192.0);
    }

    #[core::prelude::v1::test]
    fn keyboard_and_pointer_dismiss_and_move_focus() {
        let inside_menu = doc_pointer_closes(true, false);
        assert!(!inside_menu);
        assert!(doc_pointer_closes(false, false));
        assert!(!doc_pointer_closes(false, true));
        let escape_sub = on_doc_keydown("Escape", true);
        assert!(escape_sub.stop_propagation && escape_sub.close_submenu && escape_sub.focus_parent_item && !escape_sub.close_menu);
        let escape_parent = on_doc_keydown("Escape", false);
        assert!(escape_parent.stop_propagation && escape_parent.close_menu);
        assert_eq!(on_doc_keydown("Enter", true), EscapeOutcome::default());
        assert_eq!(move_menu_focus("Home", 2, 3), Some(0));
        assert_eq!(move_menu_focus("End", 0, 3), Some(2));
        assert_eq!(move_menu_focus("ArrowDown", 2, 3), Some(0));
        assert_eq!(move_menu_focus("ArrowUp", 0, 3), Some(2));
        assert_eq!(move_menu_focus("ArrowDown", 0, 0), None);
        assert_eq!(move_menu_focus("Tab", 0, 3), None);
        let right = on_parent_menu_keydown("ArrowRight", true, 0, 3);
        assert!(right.open_submenu && right.focus_first_submenu && right.prevented);
        let plain = on_parent_menu_keydown("ArrowDown", false, 0, 3);
        assert_eq!(plain.focus_index, Some(1));
        let back = on_submenu_keydown("ArrowLeft", 0, 3);
        assert!(back.close_submenu && back.focus_parent_item);
        assert_eq!(on_submenu_keydown("End", 0, 3).focus_index, Some(2));
    }

    #[core::prelude::v1::test]
    fn host_state_tracks_menu_submenu_and_focus_flags() {
        let mut state = FileContextMenuHostState::new();
        state.watch_menu_open(true, 300.0, 200.0, Some((120.0, 100.0)), (400.0, 300.0));
        assert!(state.listeners_attached);
        assert_eq!(FileContextMenuHostState::style_value(&state.menu_style, "left"), Some("180px"));
        assert!(state.take_focus_first_menu());
        assert!(state.open_open_with_menu(true, Some((100.0, 200.0, 100.0)), Some((100.0, 60.0)), (500.0, 300.0), true));
        assert!(state.take_focus_first_submenu());
        assert_eq!(FileContextMenuHostState::style_value(&state.submenu_style, "left"), Some("204px"));
        assert_eq!(FileContextMenuHostState::style_value(&state.submenu_style, "top"), Some("96px"));
        let outcome = state.on_doc_keydown("Escape");
        assert!(outcome.close_submenu);
        assert!(!state.open_with_menu_open);
        assert!(state.take_focus_parent_item());
        assert!(!state.open_open_with_menu(false, None, None, (500.0, 300.0), false));
        state.watch_menu_open(false, 0.0, 0.0, None, (400.0, 300.0));
        assert!(!state.listeners_attached);
        state.listeners_attached = true;
        state.watch_menu_open(true, 10.0, 10.0, None, (400.0, 300.0));
        state.listeners_attached = true;
        assert!(state.open_open_with_menu(true, None, None, (400.0, 300.0), false));
        assert!(!state.on_doc_pointer(true, false));
        let _ = state.on_doc_keydown("Escape");
        state.listeners_attached = true;
        assert!(state.on_doc_pointer(false, false));
        assert!(!use_file_context_menu_state().open);
    }

    struct FakeService;
    impl OpenInService for FakeService {
        fn catalog(&self, kind: Option<&str>, file_path: Option<&str>) -> Result<Vec<OpenInAppEntry>, String> {
            assert_eq!(kind, Some("file"));
            assert_eq!(file_path, Some("/work/docs/readme.md"));
            Ok(vec![
                OpenInAppEntry { id: "finder".into(), label: "Finder".into(), preferred: None },
                OpenInAppEntry { id: "code".into(), label: "VS Code".into(), preferred: Some(true) },
            ])
        }
        fn open(&self, app_id: &str, path: &str, line: Option<f64>) -> Result<bool, String> {
            Ok(app_id == "code" && path == "/work/docs/readme.md" && line.is_none())
        }
        fn icon(&self, _app_id: &str) -> String {
            String::new()
        }
    }

    #[core::prelude::v1::test]
    fn loads_catalog_and_runs_actions() {
        let mut catalog = CatalogState::default();
        assert!(!catalog.watch(false, true, "/work/docs/readme.md", Some(&FakeService)));
        assert!(!catalog.watch(true, false, "/work/docs/readme.md", Some(&FakeService)));
        assert!(catalog.watch(true, true, "/work/docs/readme.md", Some(&FakeService)));
        let apps = catalog.available_apps();
        assert_eq!(apps.len(), 1);
        assert_eq!(apps[0].id, "code");
        let state = menu_state();
        let target = resolve_file_menu_path(&state.path, state.cwd.as_deref(), "");
        assert_eq!(target, "/work/docs/readme.md");
        assert!(reveal_target(&target, Some(&|_| true), Locale::En).is_none());
        let warning = reveal_target(&target, Some(&|_| false), Locale::En).unwrap();
        assert_eq!(warning.severity, "error");
        assert_eq!(warning.title, t(Locale::En, "mediaPreview.revealFailed"));
        assert!(open_target_default(&target, Some(&|_| true), Locale::En).is_none());
        assert!(open_target_with_app(&target, "code", Some(&FakeService), Locale::En).is_none());
        let warning = open_target_with_app(&target, "other", Some(&FakeService), Locale::En).unwrap();
        assert_eq!(warning.title, t(Locale::En, "mediaPreview.openFailed"));
        let mentioned = std::cell::RefCell::new(None);
        add_target_to_chat(&state, Some(&|path, kind| *mentioned.borrow_mut() = Some((path.to_string(), kind.to_string()))));
        assert_eq!(mentioned.into_inner(), Some(("docs/readme.md".into(), "file".into())));
        assert!(copy_target_path(&target, &|_| true, Locale::En).is_none());
        let warning = copy_target_path(&target, &|_| false, Locale::En).unwrap();
        assert_eq!(warning.title, t(Locale::En, "mediaPreview.copyFailed"));
    }
}
