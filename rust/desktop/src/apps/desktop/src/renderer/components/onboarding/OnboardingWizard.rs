//! Desktop methods ported from renderer/components/onboarding/OnboardingWizard.rs

#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;
use crate::conversation;
use crate::formatTokens;
use crate::i18n;
use crate::promptId;
use crate::api::*;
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
                        .border(px(1.))
                        .border_color(if active { th.accent } else { th.line })
                        .when(active, |d| d.bg(th.accent_soft))
                        .cursor_pointer()
                        .text_size(px(13.))
                        .text_color(if active { th.accent } else { th.text })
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
                        .border(px(1.))
                        .border_color(if active { th.accent } else { th.line })
                        .when(active, |d| d.bg(th.accent_soft))
                        .cursor_pointer()
                        .text_size(px(13.))
                        .text_color(if active { th.accent } else { th.text })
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
            let login_phase = if signed_in {
                crate::apps::desktop::src::renderer::components::onboarding::OnboardingLoginStep::LoginPhase::Flow
            } else {
                crate::apps::desktop::src::renderer::components::onboarding::OnboardingLoginStep::LoginPhase::Choice
            };
            col = col.child(
                crate::apps::desktop::src::renderer::components::onboarding::OnboardingLoginStep::onboarding_login_step_el(
                    &crate::apps::desktop::src::renderer::components::onboarding::OnboardingLoginStep::Props {
                        signedIn: signed_in,
                        onStartOAuthLogin: Value::Null,
                        onPollOAuthLogin: Value::Null,
                        flowId: String::new(),
                        status: if signed_in {
                            "authenticated".to_string()
                        } else {
                            self.auth_workspace_name.clone()
                        },
                        resolvedAt: String::new(),
                        errorMessage: self.settings_error.clone().unwrap_or_default(),
                        onCancelOAuthLogin: Value::Null,
                        onGetOAuthRegion: Value::Null,
                    },
                    login_phase,
                    crate::packages::app_core::src::lib::oauth_login_cards::OAuthRegionSupport::Pending,
                ),
            );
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

pub const ONBOARDING_STEPS: &[&str] = &["preferences", "login"];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OnboardingWizardState {
    pub step_index: usize,
    pub started_at_ms: u64,
    pub step_started_at_ms: u64,
    pub outcome_reported: bool,
    pub reported_step_indexes: std::collections::HashSet<usize>,
    pub locale: String,
}

impl OnboardingWizardState {
    pub fn step(&self) -> &'static str {
        ONBOARDING_STEPS.get(self.step_index).copied().unwrap_or("preferences")
    }
}

pub fn next(state: &mut OnboardingWizardState) {
    if state.step_index + 1 < ONBOARDING_STEPS.len() {
        state.step_index += 1;
    }
}

pub fn back(state: &mut OnboardingWizardState) {
    if state.step_index > 0 {
        state.step_index -= 1;
    }
}

pub fn report_step_exit(
    state: &mut OnboardingWizardState,
    now_ms: u64,
    skipped: bool,
) -> Option<Value> {
    if !state.reported_step_indexes.insert(state.step_index) {
        return None;
    }
    let mut payload = json!({
        "step": state.step(),
        "step_index": state.step_index,
        "total_steps": ONBOARDING_STEPS.len(),
        "duration_ms": now_ms.saturating_sub(state.step_started_at_ms),
    });
    if skipped {
        payload["skipped"] = Value::Bool(true);
    }
    Some(payload)
}

pub fn report_outcome(
    state: &mut OnboardingWizardState,
    now_ms: u64,
    outcome: &str,
) -> Option<(&'static str, Value)> {
    if state.outcome_reported {
        return None;
    }
    state.outcome_reported = true;
    let total_duration = now_ms.saturating_sub(state.started_at_ms).min(3_600_000);
    if outcome == "completed" {
        Some((
            "onboarding_completed",
            json!({ "total_duration_ms": total_duration }),
        ))
    } else {
        Some((
            "onboarding_abandoned",
            json!({
                "last_step": state.step(),
                "total_duration_ms": total_duration,
            }),
        ))
    }
}

pub fn skip(state: &mut OnboardingWizardState, now_ms: u64) -> &'static str {
    let _ = report_step_exit(state, now_ms, true);
    let outcome = if state.step_index == 0 { "abandoned" } else { "completed" };
    let _ = report_outcome(state, now_ms, outcome);
    "complete"
}

pub fn finish(state: &mut OnboardingWizardState, now_ms: u64) -> &'static str {
    let _ = report_step_exit(state, now_ms, false);
    let _ = report_outcome(state, now_ms, "completed");
    "complete"
}

pub fn on_add_provider(state: &mut OnboardingWizardState, now_ms: u64) -> &'static str {
    let _ = report_step_exit(state, now_ms, false);
    let _ = report_outcome(state, now_ms, "completed");
    "addProvider"
}

pub fn choose_locale(state: &mut OnboardingWizardState, code: &str) -> bool {
    if state.locale == code {
        return false;
    }
    state.locale = code.to_string();
    true
}

pub fn on_login_success(state: &mut OnboardingWizardState, now_ms: u64) -> &'static str {
    let _ = report_step_exit(state, now_ms, false);
    let _ = report_outcome(state, now_ms, "completed");
    "loginSuccess"
}
