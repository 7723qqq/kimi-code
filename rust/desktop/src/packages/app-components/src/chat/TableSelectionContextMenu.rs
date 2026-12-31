//! Port of `packages/app-components/src/chat/TableSelectionContextMenu.vue` (202 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_ui::src::composables::menu_navigation::menu_navigation_index;
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/TableSelectionContextMenu.vue";
pub const TS_LINES: usize = 202;

pub const TS_FUNCTIONS: &[&str] = &[
    "submenuPosition",
    "nextFocusIndex",
    "show",
    "close",
    "openFormats",
    "closeFormats",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub const COPY_FORMATS: &[(&str, &str)] = &[
    ("tsv", "TSV"),
    ("markdown", "Markdown"),
    ("csv", "CSV"),
    ("json", "JSON"),
];

pub fn table_selection_context_menu_el(actions: Vec<AnyElement>, th: Theme) -> Div {
    div().rounded(px(8.)).border(px(1.)).border_color(th.line).bg(th.bg)
        .p(px(4.)).flex().flex_col().gap(px(2.)).children(actions)
}

impl Desktop {
    pub(crate) fn native_table_selection_action(&mut self, action: &str, window: &mut Window, cx: &mut Context<Self>) {
        use crate::packages::app_markdown::src::lib::tableSelection::table_selection_logic::{dimensions, serialize_table_selection};
        if let Some(format) = action.strip_prefix("copy:") {
            let mut selection = self.transcript_selection.borrow_mut();
            if let Some(table) = &selection.table {
                let text = serialize_table_selection(&table.cells, &table.state.selected, format);
                cx.write_to_clipboard(ClipboardItem::new_string(text));
            }
            selection.menu = false;
        } else if action == "all" {
            if let Some(table) = &mut self.transcript_selection.borrow_mut().table {
                let (rows, columns) = dimensions(&table.cells);
                table.state.select_entire_table(rows, columns);
            }
        } else { self.native_selection_action(action, window, cx); }
        cx.notify();
    }

    pub(crate) fn native_table_selection_menu_el(&mut self, th: Theme, cx: &mut Context<Self>) -> AnyElement {
        let mut actions = Vec::new();
        let active = self.transcript_selection.borrow().menu_index;
        for (index, (format, label)) in COPY_FORMATS.iter().enumerate() {
            actions.push(div().id(("table-copy-format", index)).role(Role::MenuItem).px(px(8.)).py(px(5.))
                .rounded(px(5.)).cursor_pointer().hover(|d| d.bg(th.hover))
                .when(active == index, |d| d.bg(th.accent_soft))
                .text_size(px(12.)).text_color(th.text).child(format!("{} · {label}", t(self.locale(), "selection.copyQuote")))
                .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.native_table_selection_action(&format!("copy:{format}"), window, cx);
                })).into_any_element());
        }
        for (index, (action, key)) in [("all", "conversation.selectWholeTable"), ("quote", "selection.addToChat"), ("comment", "selection.comment")].into_iter().enumerate() {
            actions.push(div().id(("table-selection-action", index)).role(Role::MenuItem).px(px(8.)).py(px(5.))
                .rounded(px(5.)).cursor_pointer().hover(|d| d.bg(th.hover))
                .when(active == index + COPY_FORMATS.len(), |d| d.bg(th.accent_soft))
                .text_size(px(12.)).text_color(th.text).child(t(self.locale(), key))
                .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.native_table_selection_action(action, window, cx);
                })).into_any_element());
        }
        table_selection_context_menu_el(actions, th).into_any_element()
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub allowQuote: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SubmenuPosition {
    pub left: i64,
    pub top: i64,
}

pub fn submenu_position(
    anchor_right: f64,
    anchor_left: f64,
    anchor_top: f64,
    submenu_width: f64,
    submenu_height: f64,
    viewport_width: f64,
    viewport_height: f64,
) -> SubmenuPosition {
    let gap = 4.0;
    let margin = 8.0;
    let mut left = anchor_right + gap;
    if left + submenu_width > viewport_width - margin {
        left = (anchor_left - submenu_width - gap).max(margin);
    }
    left = left.max(margin).min((viewport_width - submenu_width - margin).max(margin));
    let mut top = anchor_top - gap;
    if top + submenu_height > viewport_height - margin {
        top = (viewport_height - submenu_height - margin).max(margin);
    }
    top = top.max(margin).min((viewport_height - submenu_height - margin).max(margin));
    SubmenuPosition {
        left: left.round() as i64,
        top: top.round() as i64,
    }
}

pub fn next_focus_index(key: &str, shift_key: bool, index: isize, count: isize) -> Option<isize> {
    menu_navigation_index(key, shift_key, index, count)
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TableSelectionContextMenuState {
    pub open: bool,
    pub formats_open: bool,
    pub preserve_editor_focus: bool,
}

impl TableSelectionContextMenuState {
    pub fn show(&mut self) {
        self.preserve_editor_focus = false;
        self.open = true;
        self.formats_open = false;
    }

    pub fn open_formats(&mut self) {
        self.formats_open = true;
    }

    pub fn close_formats(&mut self) {
        self.formats_open = false;
    }

    pub fn close(&mut self) -> bool {
        self.open = false;
        self.formats_open = false;
        !self.preserve_editor_focus
    }

    pub fn mark_quote_action(&mut self) {
        self.preserve_editor_focus = true;
        self.open = false;
        self.formats_open = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn flips_submenu_at_viewport_edge_and_tracks_focus_restoration() {
        let pos = submenu_position(980.0, 820.0, 650.0, 140.0, 120.0, 1000.0, 700.0);
        assert_eq!(pos.left, 676);
        assert_eq!(pos.top, 572);

        let mut state = TableSelectionContextMenuState::default();
        state.show();
        state.open_formats();
        assert!(state.close());
        state.show();
        state.mark_quote_action();
        assert!(!state.open);
        assert!(state.preserve_editor_focus);
        assert_eq!(next_focus_index("ArrowDown", false, 0, 4), Some(1));
    }
}

pub fn enabled_items(total: usize, disabled_indices: &[usize]) -> Vec<usize> {
    (0..total).filter(|i| !disabled_indices.contains(i)).collect()
}

pub fn move_focus(
    key: &str,
    shift: bool,
    current_index: Option<usize>,
    count: usize,
) -> Option<usize> {
    next_focus_index(key, shift, current_index.map(|i| i as isize).unwrap_or(-1), count as isize)
        .and_then(|idx| usize::try_from(idx).ok())
}

pub fn on_parent_keydown(
    state: &mut TableSelectionContextMenuState,
    key: &str,
    on_formats_item: bool,
) -> Option<&'static str> {
    if key == "ArrowRight" && on_formats_item {
        state.open_formats();
        return Some("open-formats");
    }
    None
}

pub fn on_submenu_keydown(
    state: &mut TableSelectionContextMenuState,
    key: &str,
) -> Option<&'static str> {
    if key == "ArrowLeft" || key == "Escape" {
        state.close_formats();
        return Some("close-formats");
    }
    None
}

pub fn copy(state: &mut TableSelectionContextMenuState, text: Option<&str>) -> Option<String> {
    let _ = state.close();
    text.map(str::to_string)
}

pub fn select_all(state: &mut TableSelectionContextMenuState, has_wrapper: bool) -> bool {
    let _ = state.close();
    has_wrapper
}

pub fn add_to_chat(
    state: &mut TableSelectionContextMenuState,
    markdown: Option<&str>,
) -> Option<String> {
    state.mark_quote_action();
    markdown.map(str::to_string)
}
