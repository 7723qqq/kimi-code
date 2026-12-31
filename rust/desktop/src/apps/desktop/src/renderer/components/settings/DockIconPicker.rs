//! Dock icon picker (renderer/settings/DockIconPicker.vue).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

pub const DOCK_ICON_OPTIONS: [(&str, &str); 2] = [
    ("light", "settings.appIconDefault"),
    ("dark", "settings.appIconBlack"),
];

pub fn is_dock_icon_value(value: &str) -> bool {
    value == "light" || value == "dark"
}

pub fn normalize_dock_icon_choice(value: Option<&str>) -> String {
    value
        .filter(|v| is_dock_icon_value(v))
        .unwrap_or("light")
        .to_string()
}

pub fn dock_icon_next_value(current: &str, key: &str) -> Option<&'static str> {
    let index = DOCK_ICON_OPTIONS
        .iter()
        .position(|(value, _)| *value == current)
        .unwrap_or(0) as isize;
    let len = DOCK_ICON_OPTIONS.len() as isize;
    let next = match key {
        "ArrowRight" | "ArrowDown" => (index + 1).rem_euclid(len),
        "ArrowLeft" | "ArrowUp" => (index - 1).rem_euclid(len),
        "Home" => 0,
        "End" => len - 1,
        _ => return None,
    };
    DOCK_ICON_OPTIONS.get(next as usize).map(|(value, _)| *value)
}

impl Desktop {
    pub fn on_group_keydown(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        let Some(next) = dock_icon_next_value(&self.dock_icon_choice, key) else {
            return false;
        };
        self.apply_dock_icon_choice(next, cx);
        true
    }

    pub fn set_item_ref(&mut self, choice: &str) -> bool {
        is_dock_icon_value(choice)
    }

    pub fn apply_dock_icon_choice(&mut self, choice: &str, cx: &mut Context<Self>) {
        if !is_dock_icon_value(choice) || self.dock_icon_choice == choice {
            return;
        }
        self.dock_icon_choice = choice.to_string();
        self.save_ui_state();
        cx.notify();
    }

    pub fn dock_icon_picker_el(&self, th: Theme, cx: &mut Context<Self>) -> AnyElement {
        let mut row = div()
            .id("dock-icon-picker")
            .flex()
            .flex_row()
            .items_center()
            .gap(px(2.))
            .p(px(2.))
            .rounded(px(8.))
            .border(px(1.))
            .border_color(th.line)
            .bg(th.sunken);
        for (ix, (value, label_key)) in DOCK_ICON_OPTIONS.iter().enumerate() {
            let active = self.dock_icon_choice == *value;
            let value_owned = value.to_string();
            row = row.child(
                div()
                    .id(("dock-icon-option", ix))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(4.))
                    .min_w(px(64.))
                    .px(px(8.))
                    .py(px(6.))
                    .rounded(px(6.))
                    .cursor_pointer()
                    .when(active, |d| d.bg(th.bg).text_color(th.text))
                    .when(!active, |d| d.text_color(th.muted))
                    .hover(|d| d.bg(th.hover))
                    .child(
                        div()
                            .w(px(24.))
                            .h(px(24.))
                            .rounded(px(6.))
                            .border(px(1.))
                            .border_color(th.line)
                            .bg(if *value == "dark" { th.text } else { th.bg }),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .child(t(self.locale(), label_key)),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _ev, _w, cx| {
                            this.apply_dock_icon_choice(&value_owned, cx);
                        }),
                    ),
            );
        }
        row.into_any_element()
    }
}

#[cfg(test)]
mod tests {
        use super::{dock_icon_next_value, normalize_dock_icon_choice};

    #[core::prelude::v1::test]
    fn normalizes_and_cycles_dock_icon_choices() {
        assert_eq!(normalize_dock_icon_choice(Some("dark")), "dark");
        assert_eq!(normalize_dock_icon_choice(Some("bogus")), "light");
        assert_eq!(dock_icon_next_value("light", "ArrowRight"), Some("dark"));
        assert_eq!(dock_icon_next_value("dark", "ArrowRight"), Some("light"));
        assert_eq!(dock_icon_next_value("dark", "Home"), Some("light"));
        assert_eq!(dock_icon_next_value("light", "End"), Some("dark"));
        assert_eq!(dock_icon_next_value("light", "Escape"), None);
    }
}