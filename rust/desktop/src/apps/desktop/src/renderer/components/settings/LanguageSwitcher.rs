//! Language switcher (renderer/settings/LanguageSwitcher.vue).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

pub const AVAILABLE_LOCALES: [(&str, &str); 2] = [("en", "English"), ("zh", "简体中文")];

pub fn is_locale_code(code: &str) -> bool {
    AVAILABLE_LOCALES.iter().any(|(c, _)| *c == code)
}

impl Desktop {
    pub fn apply_ui_locale(&mut self, code: &str, cx: &mut Context<Self>) {
        if !is_locale_code(code) || self.ui_locale == code {
            return;
        }
        self.ui_locale = code.to_string();
        self.save_ui_state();
        self.settings_act(
            "locale",
            "POST",
            "/api/v1/locale".into(),
            Some(json!({ "locale": code })),
            cx,
        );
        cx.notify();
    }

    pub fn language_switcher_el(
        &self,
        th: Theme,
        panel: &'static str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut row = div()
            .id("language-switcher")
            .flex()
            .flex_row()
            .items_center()
            .gap(px(2.))
            .p(px(2.))
            .rounded(px(7.))
            .border(px(1.))
            .border_color(th.line)
            .bg(th.sunken);
        for (ix, (code, label)) in AVAILABLE_LOCALES.iter().enumerate() {
            let active = self.ui_locale == *code;
            let code_owned = code.to_string();
            row = row.child(
                div()
                    .id(("language-option", ix))
                    .px(px(10.))
                    .py(px(3.))
                    .rounded(px(5.))
                    .cursor_pointer()
                    .when(active, |d| d.bg(th.bg).text_color(th.text))
                    .when(!active, |d| d.text_color(th.muted))
                    .hover(|d| d.bg(th.hover))
                    .text_size(px(12.))
                    .child(label.to_string())
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _ev, _w, cx| {
                            this.apply_ui_locale(&code_owned, cx);
                        }),
                    ),
            );
        }
        row.into_any_element()
    }
}

fn choose(current_locale: &str, code: &str) -> Option<String> {
    if !matches!(code, "en" | "zh") || current_locale == code {
        return None;
    }
    Some(code.to_string())
}

#[cfg(test)]
mod tests {
        use super::is_locale_code;

    #[core::prelude::v1::test]
    fn locale_codes_match_available_options() {
        assert!(is_locale_code("en"));
        assert!(is_locale_code("zh"));
        assert!(!is_locale_code("ja"));
    }
}