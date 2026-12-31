//! Port of `apps/desktop/src/renderer/components/settings/QuotaResetCardsSection.vue` (301 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/components/settings/QuotaResetCardsSection.vue";
pub const TS_LINES: usize = 301;

pub const TS_FUNCTIONS: &[&str] = &["isPlanUnsupported", "confirmMonthlyRuleKey", "isCardActionDisabled"];
pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Props {
    pub controller: Value,
    pub planUnsupported: bool,
}

pub fn is_plan_unsupported(plan_unsupported_prop: bool, eligibility_unsupported: bool) -> bool {
    plan_unsupported_prop || eligibility_unsupported
}

pub fn confirm_monthly_rule_key(extracted_percent: Option<&str>) -> &'static str {
    if extracted_percent.is_some() {
        "settings.quotaReset.ruleMonthly"
    } else {
        "settings.quotaReset.ruleMonthlyFallback"
    }
}

pub fn is_card_action_disabled(checking_card_id: Option<&str>, card_id: &str) -> bool {
    matches!(checking_card_id, Some(active) if active != card_id)
}


use crate::packages::app_core::src::lib::plan_usage::{
    extractQuotaResetPercent, formatQuotaResetTimestamp,
};
use crate::packages::app_i18n::src::i18n::{t, Locale};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QuotaResetCardsSectionEvent {
    OpenHistory,
    DismissConfirm,
    DismissNoQuota,
}

#[derive(Clone, Debug)]
pub struct QuotaResetCardsSectionState {
    pub props: Props,
    pub locale: Locale,
    pub eligibility_unsupported: bool,
    pub confirm_card_name: Option<String>,
    pub no_quota_card_name: Option<String>,
    pub submitting_use: bool,
    pub events: Vec<QuotaResetCardsSectionEvent>,
}

impl Default for QuotaResetCardsSectionState {
    fn default() -> Self {
        Self {
            props: Props::default(),
            locale: Locale::En,
            eligibility_unsupported: false,
            confirm_card_name: None,
            no_quota_card_name: None,
            submitting_use: false,
            events: Vec::new(),
        }
    }
}

impl QuotaResetCardsSectionState {
    pub fn is_plan_unsupported(&self) -> bool {
        is_plan_unsupported(self.props.planUnsupported, self.eligibility_unsupported)
    }

    fn card_row_title(&self, card_name: &str) -> String {
        let trimmed = card_name.trim();
        if trimmed.is_empty() {
            t(self.locale, "settings.quotaReset.defaultCardName").to_string()
        } else {
            trimmed.to_string()
        }
    }

    pub fn confirm_title(&self) -> String {
        let Some(card_name) = self.confirm_card_name.as_deref() else {
            return String::new();
        };
        t(self.locale, "settings.quotaReset.confirmTitle")
            .replace("{name}", &self.card_row_title(card_name))
    }

    pub fn no_quota_title(&self) -> String {
        let Some(card_name) = self.no_quota_card_name.as_deref() else {
            return String::new();
        };
        t(self.locale, "settings.quotaReset.confirmTitle")
            .replace("{name}", &self.card_row_title(card_name))
    }

    pub fn confirm_monthly_rule(&self) -> String {
        let Some(card_name) = self.confirm_card_name.as_deref() else {
            return String::new();
        };
        let pct = extractQuotaResetPercent(card_name);
        let key = confirm_monthly_rule_key(Some(pct.as_deref().unwrap_or("")).filter(|p| !p.is_empty()));
        t(self.locale, key)
            .replace("{pct}", pct.as_deref().unwrap_or(""))
    }

    pub fn row_title(&self, card_name: &str) -> String {
        self.card_row_title(card_name)
    }

    pub fn expire_hint(&self, expired_at: &str) -> String {
        let formatted = formatQuotaResetTimestamp(expired_at);
        if formatted.is_empty() {
            return String::new();
        }
        t(self.locale, "settings.quotaReset.expireAt").replace("{time}", &formatted)
    }

    pub fn on_confirm_open_change(&mut self, open: bool) -> bool {
        if open {
            return false;
        }
        self.confirm_card_name = None;
        self.events.push(QuotaResetCardsSectionEvent::DismissConfirm);
        true
    }

    pub fn on_no_quota_open_change(&mut self, open: bool) -> bool {
        if open {
            return false;
        }
        self.no_quota_card_name = None;
        self.events.push(QuotaResetCardsSectionEvent::DismissNoQuota);
        true
    }

    pub fn open_history(&mut self) {
        self.events.push(QuotaResetCardsSectionEvent::OpenHistory);
    }
}

pub fn quota_reset_cards_section_el(state: &QuotaResetCardsSectionState) -> gpui::AnyElement {
    use gpui::{div, prelude::*, px};
    let th = crate::packages::app_ui::src::theme::theme();
    let mut section = div()
        .flex()
        .flex_col()
        .gap(px(8.0))
        .child(
            div()
                .text_sm()
                .text_color(th.text_strong)
                .child(t(state.locale, "settings.quotaReset.title")),
        );
    if state.is_plan_unsupported() {
        section = section.child(
            div()
                .text_xs()
                .text_color(th.muted)
                .child(t(state.locale, "settings.quotaReset.planUnsupportedTooltip")),
        );
    }
    if state.confirm_card_name.is_some() {
        section = section.child(
            div()
                .p(px(10.0))
                .rounded(px(8.0))
                .border_1()
                .border_color(th.line)
                .bg(th.bg)
                .text_xs()
                .text_color(th.text)
                .child(state.confirm_title()),
        );
    }
    section.into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn derives_quota_reset_card_guards() {
        assert!(is_plan_unsupported(true, false));
        assert!(is_plan_unsupported(false, true));
        assert!(!is_plan_unsupported(false, false));
        assert_eq!(confirm_monthly_rule_key(Some("100")), "settings.quotaReset.ruleMonthly");
        assert_eq!(confirm_monthly_rule_key(None), "settings.quotaReset.ruleMonthlyFallback");
        assert!(!is_card_action_disabled(None, "c1"));
        assert!(!is_card_action_disabled(Some("c1"), "c1"));
        assert!(is_card_action_disabled(Some("c2"), "c1"));
    }
}

use crate::apps::desktop::src::renderer::composables::useQuotaResetCards::{
    DesktopQuotaResetCardsApi, DesktopQuotaResetCardsHost, QuotaResetCardsController, QuotaToast,
};
use crate::packages::app_core::src::api::daemon::http::{Http, HttpCancellation};
use crate::packages::app_core::src::api::types::QuotaResetCard;
use std::cell::RefCell;
use std::sync::mpsc::{channel, Receiver, TryRecvError};

#[derive(Clone)]
enum NativeQuotaAction { Load, More, Check(QuotaResetCard), Use }

struct NativeQuotaResult {
    controller: QuotaResetCardsController,
    toasts: Vec<QuotaToast>,
    quota_changed: bool,
}

struct NativeQuotaUi {
    owner: WeakEntity<Desktop>,
    account: String,
    user_id: String,
    locale: Locale,
    http: Http,
    cancellation: HttpCancellation,
    controller: QuotaResetCardsController,
    receiver: Option<Receiver<NativeQuotaResult>>,
    action: Option<NativeQuotaAction>,
    history: bool,
    error: Option<String>,
}

impl Drop for NativeQuotaUi {
    fn drop(&mut self) { self.cancellation.cancel(); }
}

thread_local! { static NATIVE_QUOTA: RefCell<std::collections::HashMap<EntityId, NativeQuotaUi>> = RefCell::new(std::collections::HashMap::new()); }

fn start_native_quota_action(owner: EntityId, action: NativeQuotaAction) {
    NATIVE_QUOTA.with_borrow_mut(|slots| {
        let Some(ui) = slots.get_mut(&owner) else { return; };
        if ui.action.is_some() { return; }
        let (sender, receiver) = channel();
        let mut controller = ui.controller.clone();
        let mut api = DesktopQuotaResetCardsApi { http: Some(ui.http.clone()), cancellation: ui.cancellation.clone(), expected_user_id: Some(ui.user_id.clone()) };
        let locale = ui.locale;
        let worker_action = action.clone();
        ui.receiver = Some(receiver);
        ui.action = Some(action);
        ui.error = None;
        std::thread::spawn(move || {
            let mut host = DesktopQuotaResetCardsHost { locale, ..Default::default() };
            let language = if locale == Locale::Zh { "zh" } else { "en" };
            match worker_action {
                NativeQuotaAction::Load => { controller.load(&mut api, &mut host, true, language, false); }
                NativeQuotaAction::More => controller.load_more_history(&mut api, &mut host, true, language),
                NativeQuotaAction::Check(card) => controller.request_use_card(&card, &mut api, &mut host, true, language),
                NativeQuotaAction::Use => controller.confirm_use_card(&mut api, &mut host, true, language),
            }
            let _ = sender.send(NativeQuotaResult { controller, toasts: host.toasts, quota_changed: host.quota_changed > 0 });
        });
    });
}

impl Desktop {
    pub(crate) fn quota_reset_cards_live_el(&mut self, th: Theme, data: &Value, cx: &mut Context<Self>) -> AnyElement {
        let locale = self.locale();
        let info = data.get("userinfo").and_then(|value| value.get("userInfo")).unwrap_or(&Value::Null);
        let user_id = info.get("userId").or_else(|| info.get("user_id")).and_then(Value::as_str).unwrap_or("");
        let owner = cx.entity_id();
        if self.auth_signed_in == Some(false) || user_id.is_empty() {
            NATIVE_QUOTA.with_borrow_mut(|slots| { slots.remove(&owner); });
            return div().into_any_element();
        }
        let account = format!("{}:{}", user_id, self.auth_workspace_name);
        let mut start_load = false;
        let mut toasts = Vec::new();
        let mut quota_changed = false;
        let snapshot = NATIVE_QUOTA.with_borrow_mut(|slots| {
            slots.retain(|_, ui| ui.owner.upgrade().is_some());
            let Some(http) = crate::apps::desktop::src::renderer::lib::daemonConnection::desktop_daemon_http().ok() else { slots.remove(&owner); return None; };
            if slots.get(&owner).is_some_and(|ui| !Arc::ptr_eq(&ui.http.token, &http.token) || ui.account != account || ui.locale != locale) { slots.remove(&owner); }
            if !slots.contains_key(&owner) {
                slots.insert(owner, NativeQuotaUi { owner: cx.weak_entity(), account, user_id: user_id.to_string(), locale, http, cancellation: HttpCancellation::default(), controller: QuotaResetCardsController::new(), receiver: None, action: None, history: false, error: None });
                start_load = true;
            }
            let ui = slots.get_mut(&owner)?;
            if let Some(receiver) = &ui.receiver {
                match receiver.try_recv() {
                    Ok(result) => {
                        ui.controller = result.controller;
                        toasts = result.toasts;
                        quota_changed = result.quota_changed;
                        ui.receiver = None;
                        ui.action = None;
                    }
                    Err(TryRecvError::Disconnected) => {
                        ui.receiver = None;
                        ui.action = None;
                        ui.error = Some(t(locale, "settings.quotaReset.loadFailed").to_string());
                    }
                    Err(TryRecvError::Empty) => {}
                }
            }
            Some((ui.controller.clone(), ui.action.clone(), ui.history, ui.error.clone()))
        });
        for toast in toasts { self.status = toast.title; }
        if quota_changed { let _ = self.cmd_tx.send(UiCmd::SettingsFetch("account".into())); }
        if start_load { start_native_quota_action(owner, NativeQuotaAction::Load); }
        let Some((controller, action, history, worker_error)) = snapshot else {
            return div().text_size(px(12.)).text_color(th.danger).child(t(locale, "settings.quotaReset.loadFailed")).into_any_element();
        };
        let busy = action.is_some() || start_load;
        let mut section = div().id("quota-reset-cards").flex().flex_col().gap_2();
        let heading = if history { "settings.quotaReset.historyTitle" } else { "settings.quotaReset.title" };
        section = section.child(div().text_size(px(13.)).text_color(th.text).child(t(locale, heading)));
        if !history && !controller.available_cards().is_empty() {
            section = section.child(div().text_size(px(11.)).text_color(th.muted).child(t(locale, "settings.quotaReset.availableCount").replace("{count}", &controller.available_cards().len().to_string())));
        }
        section = section.child(self.settings_btn("quota-reset-history", t(locale, if history { "settings.tabs.account" } else { "settings.quotaReset.historyLink" }), th, cx, |_, cx| {
            NATIVE_QUOTA.with_borrow_mut(|slots| { if let Some(ui) = slots.get_mut(&cx.entity_id()) { ui.history = !ui.history; } });
            cx.notify();
        }));
        if let Some(error) = worker_error.as_deref().or(controller.load_error()) {
            section = section.child(div().text_size(px(12.)).text_color(th.danger).child(error.to_string()));
            if !busy {
                section = section.child(self.settings_btn("quota-reset-retry", t(locale, "settings.quotaReset.retry"), th, cx, |_, cx| { start_native_quota_action(cx.entity_id(), NativeQuotaAction::Load); cx.notify(); }));
            }
        } else if start_load || matches!(action, Some(NativeQuotaAction::Load)) {
            section = section.child(div().text_size(px(12.)).text_color(th.muted).child(t(locale, "common.loading")));
        } else if history {
            if controller.history_cards().is_empty() {
                section = section.child(div().text_size(px(12.)).text_color(th.muted).child(t(locale, "settings.quotaReset.emptyHistory")));
            }
            for card in controller.history_cards() {
                use crate::apps::desktop::src::renderer::components::settings::quota_reset_history_page::{history_hint_key, status_label_key};
                let time = if card.status == "used" { card.usedAt.as_deref().unwrap_or(&card.expiredAt) } else { &card.expiredAt };
                let hint = t(locale, history_hint_key(&card.status)).replace("{time}", &formatQuotaResetTimestamp(time));
                let name = if card.cardName.trim().is_empty() { t(locale, "settings.quotaReset.defaultCardName").to_string() } else { card.cardName.clone() };
                section = section.child(div().p(px(10.)).rounded(px(10.)).border_1().border_color(th.line).flex().flex_col().gap_1()
                    .child(div().text_size(px(12.)).text_color(th.text).child(name))
                    .child(div().text_size(px(11.)).text_color(th.muted).child(t(locale, status_label_key(&card.status))))
                    .child(div().text_size(px(11.)).text_color(th.faint).child(hint)));
            }
            section = section.child(div().text_size(px(11.)).text_color(th.faint).child(t(locale, "settings.quotaReset.historyFooter")));
            if controller.next_page_token().is_some_and(|token| !token.is_empty()) {
                if busy { section = section.child(div().text_size(px(12.)).text_color(th.muted).child(t(locale, "common.loading"))); }
                else { section = section.child(self.settings_btn("quota-reset-history-more", t(locale, "settings.quotaReset.loadMore"), th, cx, |_, cx| { start_native_quota_action(cx.entity_id(), NativeQuotaAction::More); cx.notify(); })); }
            }
        } else {
            if controller.available_cards().is_empty() { section = section.child(div().text_size(px(12.)).text_color(th.muted).child(t(locale, "settings.quotaReset.emptyAvailable"))); }
            let unsupported = self.auth_is_free || controller.eligibility_unsupported();
            if unsupported { section = section.child(div().text_size(px(11.)).text_color(th.faint).child(t(locale, "settings.quotaReset.planUnsupportedTooltip"))); }
            for card in controller.available_cards() {
                let name = if card.cardName.trim().is_empty() { t(locale, "settings.quotaReset.defaultCardName").to_string() } else { card.cardName.clone() };
                let time = formatQuotaResetTimestamp(&card.expiredAt);
                let mut row = div().id(format!("quota-reset-card-{}", card.id)).p(px(10.)).rounded(px(10.)).border_1().border_color(th.line).flex().items_center().gap_2()
                    .child(div().flex_1().min_w_0().flex().flex_col().gap_1().child(div().text_size(px(12.)).text_color(th.text).child(name))
                        .child(div().text_size(px(11.)).text_color(th.muted).child(t(locale, "settings.quotaReset.expireAt").replace("{time}", &time))));
                if !busy && !unsupported {
                    let card = card.clone();
                    row = row.child(self.settings_btn("quota-reset-use", t(locale, "settings.quotaReset.useAction"), th, cx, move |_, cx| { start_native_quota_action(cx.entity_id(), NativeQuotaAction::Check(card.clone())); cx.notify(); }));
                } else { row = row.child(div().text_size(px(12.)).text_color(th.faint).child(t(locale, if busy { "common.loading" } else { "settings.quotaReset.useAction" }))); }
                section = section.child(row);
            }
        }
        section.into_any_element()
    }

    pub(crate) fn native_quota_reset_modal_el(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        use crate::packages::app_ui::src::components::ui::{Button, Dialog};
        if !self.panel_open || self.panel_page != PanelPage::Settings { return None; }
        let owner = cx.entity_id();
        let (controller, busy) = NATIVE_QUOTA.with_borrow(|slots| slots.get(&owner).map(|ui| (ui.controller.clone(), ui.action.is_some())))?;
        let locale = self.locale();
        let th = theme();
        let (card, no_quota) = if let Some(card) = controller.confirm_card() { (card.clone(), false) }
            else { (controller.no_quota_card()?.clone(), true) };
        let name = if card.cardName.trim().is_empty() { t(locale, "settings.quotaReset.defaultCardName").to_string() } else { card.cardName.clone() };
        let mut body = div().flex().flex_col().gap_2();
        if no_quota {
            body = body.child(t(locale, "settings.quotaReset.noQuotaUsedMessage"));
        } else {
            let percent = extractQuotaResetPercent(&card.cardName);
            for text in [t(locale, confirm_monthly_rule_key(percent.as_deref())).replace("{pct}", percent.as_deref().unwrap_or("")),
                t(locale, "settings.quotaReset.ruleWindows").to_string(), t(locale, "settings.quotaReset.ruleSchedule").to_string()] {
                body = body.child(div().text_size(px(12.)).text_color(th.muted).child(text));
            }
        }
        let card_id = card.id.clone();
        let dismiss = move |cx: &mut App| {
            NATIVE_QUOTA.with_borrow_mut(|slots| {
                if let Some(ui) = slots.get_mut(&owner) {
                    if ui.action.is_some() { return; }
                    if no_quota && ui.controller.no_quota_card().is_some_and(|card| card.id == card_id) { ui.controller.dismiss_no_quota(); }
                    if !no_quota && ui.controller.confirm_card().is_some_and(|card| card.id == card_id) { ui.controller.dismiss_confirm(); }
                }
            });
            cx.refresh_windows();
        };
        let cancel_dismiss = dismiss.clone();
        let footer = div().flex().justify_end().gap_2()
            .child(Button::NativeButton::new("quota-reset-cancel", Button::Props { disabled: busy, variant: "secondary".into(), ..Default::default() }, t(locale, if no_quota { "settings.quotaReset.gotIt" } else { "common.cancel" }))
                .on_click(move |_, cx| cancel_dismiss(cx)))
            .when(!no_quota, |footer| footer.child(Button::NativeButton::new("quota-reset-submit", Button::Props { disabled: busy, loading: busy, ..Default::default() }, t(locale, "common.confirm"))
                .on_click(move |_, cx| { start_native_quota_action(owner, NativeQuotaAction::Use); cx.refresh_windows(); })));
        Some(Dialog::NativeDialog::new("quota-reset-dialog", Dialog::Props {
            open: true, title: t(locale, "settings.quotaReset.confirmTitle").replace("{name}", &name),
            closeOnEsc: !busy, closeOnOverlay: !busy, hideClose: busy, ..Default::default()
        }, body).foot(footer).on_update_open(move |open, _, cx| { if !open { dismiss(cx); } }).into_any_element())
    }

    pub(crate) fn cancel_quota_reset_requests(&self, cx: &Context<Self>) {
        NATIVE_QUOTA.with_borrow_mut(|slots| { slots.remove(&cx.entity_id()); slots.retain(|_, ui| ui.owner.upgrade().is_some()); });
    }
}
