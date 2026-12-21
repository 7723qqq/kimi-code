//! Desktop methods ported from renderer/components/onboarding/OnboardingWizard.rs

#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;
use crate::conversation;
use crate::formatTokens;
use crate::i18n;
use crate::promptId;
use crate::api::*;
use crate::prelude::*;
use crate::prelude::*;
use crate::prelude::*;
use crate::pathEncoding::*;
use portable_pty::{native_pty_system, CommandBuilder, MasterPty, PtySize};

impl Desktop {
    pub fn complete_onboarding(&mut self, cx: &mut Context<Self>) {
        let mut state = read_local_json("ui-state.json");
        if let Some(obj) = state.as_object_mut() {
            obj.insert("onboarded".to_string(), Value::Bool(true));
        } else {
            state = json!({ "onboarded": true });
        }
        let _ = write_json_atomic(&kimi_home().join("ui-state.json"), &state);
        self.onboarded = true;
        self.ui_pref_write(UI_PREF_KEY_ONBOARDING_COMPLETED, Some(json!(true)));
        cx.notify();
    }

    pub fn onboarding_page(&mut self, th: Theme, cx: &mut Context<Self>) -> gpui_kit::Stateful<gpui_kit::Div> {
        let mut col = div().id("onboarding-root")
            .flex()
            .flex_col()
            .items_center()
            .gap_3()
            .pt(px(72.))
            .px(px(24.));
        let locale = self.locale();
        col = col.child(brand_logo_el(
            "onboarding-logo",
            72.,
            theme_is_dark(&self.theme_scheme),
            th,
        ));
        let (title_key, subtitle_key) = if self.onboarding_step == 0 {
            (
                "onboarding.welcome.title",
                "onboarding.welcome.subtitle",
            )
        } else {
            ("onboarding.login.title", "onboarding.login.subtitle")
        };
        col = col.child(
            div()
                .text_size(px(22.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(th.text)
                .child(t(locale, title_key)),
        );
        col = col.child(
            div()
                .text_size(px(13.))
                .text_color(th.muted)
                .child(t(locale, subtitle_key)),
        );
        if self.onboarding_step == 0 {
            col = col.child(
                div()
                    .text_size(px(13.))
                    .text_color(th.muted)
                    .child(t(locale, "onboarding.welcome.languageLabel")),
            );
            let mut lang_row = div().flex().gap_2();
            for (lix, (code, label)) in [("en", "English"), ("zh", "简体中文")].iter().enumerate() {
                let active = self.ui_locale == *code;
                let code_owned = (*code).to_string();
                lang_row = lang_row.child(
                    div()
                        .id(("onboarding-lang", lix as u32))
                        .px(px(14.))
                        .py(px(6.))
                        .rounded_full()
                        .border(px(0.5))
                        .border_color(th.line)
                        .when(active, |d| d.bg(th.accent_soft))
                        .cursor_pointer()
                        .text_size(px(13.))
                        .text_color(th.text)
                        .child(*label)
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _ev, _w, cx| {
                                this.ui_locale = code_owned.clone();
                                this.save_ui_state();
                                this.settings_act(
                                    "locale",
                                    "POST",
                                    "/api/v1/locale".into(),
                                    Some(json!({ "locale": code_owned.clone() })),
                                    cx,
                                );
                                cx.notify();
                            }),
                        ),
                );
            }
            col = col.child(lang_row);
            col = col.child(
                div()
                    .text_size(px(13.))
                    .text_color(th.muted)
                    .child(t(locale, "onboarding.welcome.themeLabel")),
            );
            let mut theme_row = div().flex().gap_2();
            for (tix, (scheme, key)) in [
                ("system", "theme.system"),
                ("light", "theme.light"),
                ("dark", "theme.dark"),
            ]
            .iter()
            .enumerate()
            {
                let active = self.theme_scheme == *scheme;
                let scheme_owned = (*scheme).to_string();
                let label = t(locale, key);
                theme_row = theme_row.child(
                    div()
                        .id(("onboarding-theme", tix as u32))
                        .px(px(14.))
                        .py(px(6.))
                        .rounded_full()
                        .border(px(0.5))
                        .border_color(th.line)
                        .when(active, |d| d.bg(th.accent_soft))
                        .cursor_pointer()
                        .text_size(px(13.))
                        .text_color(th.text)
                        .child(label)
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _ev, _w, cx| {
                                this.theme_scheme = scheme_owned.clone();
                                this.save_ui_state();
                                cx.notify();
                            }),
                        ),
                );
            }
            col = col.child(theme_row);
            let btn_next = self.settings_btn(
                "onboarding-next",
                t(locale, "onboarding.continue"),
                th,
                cx,
                |this, cx| {
                    this.onboarding_step = 1;
                    let _ = this.cmd_tx.send(UiCmd::FetchUserInfo);
                    cx.notify();
                },
            );
            col = col.child(btn_next);
            let btn_skip = self.settings_btn(
                "onboarding-skip-first",
                t(locale, "onboarding.skip"),
                th,
                cx,
                |this, cx| {
                    this.complete_onboarding(cx);
                },
            );
            col = col.child(btn_skip);
        } else {
            let signed_in = self.auth_signed_in == Some(true);
            if signed_in {
                col = col.child(
                    div()
                        .text_size(px(13.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(th.text)
                        .child(t(locale, "onboarding.login.loggedInTitle")),
                );
                col = col.child(
                    div()
                        .text_size(px(12.))
                        .text_color(th.muted)
                        .child(t(locale, "onboarding.login.loggedInHint")),
                );
                let btn_finish = self.settings_btn(
                    "onboarding-complete",
                    t(locale, "onboarding.login.finish"),
                    th,
                    cx,
                    |this, cx| {
                        this.complete_onboarding(cx);
                    },
                );
                col = col.child(btn_finish);
            } else {
                self.ensure_login_region_probe();
                let login_cards = self.login_choice_cards(
                    th,
                    cx,
                    "onboarding-login-card",
                    vec![
                        (
                            Some("mainland-cn".into()),
                            t(locale, "onboarding.login.kimiCnTitle").to_string(),
                            Some(t(locale, "onboarding.login.kimiCnHint").to_string()),
                        ),
                        (
                            Some("global".into()),
                            t(locale, "onboarding.login.kimiOverseasTitle").to_string(),
                            Some(t(locale, "onboarding.login.kimiOverseasHint").to_string()),
                        ),
                    ],
                    (
                        t(locale, "onboarding.login.kimiTitle").to_string(),
                        Some(t(locale, "onboarding.login.kimiHint").to_string()),
                    ),
                );
                col = col.child(login_cards);
                let btn_poll = self.settings_btn(
                    "onboarding-poll",
                    t(locale, "onboarding.login.poll"),
                    th,
                    cx,
                    |this, cx| {
                        let _ = this.cmd_tx.send(UiCmd::FetchUserInfo);
                        cx.notify();
                    },
                );
                col = col.child(btn_poll);
                let btn_custom = self.settings_btn(
                    "onboarding-custom-provider",
                    t(locale, "onboarding.login.customProviderTitle"),
                    th,
                    cx,
                    |this, cx| {
                        this.complete_onboarding(cx);
                        this.open_settings_section("providers", cx);
                    },
                );
                col = col.child(btn_custom);
                col = col.child(
                    div()
                        .text_size(px(12.))
                        .text_color(th.muted)
                        .child(t(locale, "onboarding.login.customProviderHint")),
                );
            }
            let btn_back = self.settings_btn(
                "onboarding-back",
                t(locale, "onboarding.back"),
                th,
                cx,
                |this, cx| {
                    this.onboarding_step = 0;
                    cx.notify();
                },
            );
            col = col.child(btn_back);
            if !signed_in {
                let btn_skip = self.settings_btn(
                    "onboarding-skip",
                    t(locale, "onboarding.login.skip"),
                    th,
                    cx,
                    |this, cx| {
                        this.complete_onboarding(cx);
                    },
                );
                col = col.child(btn_skip);
            }
        }
        col
}
}
