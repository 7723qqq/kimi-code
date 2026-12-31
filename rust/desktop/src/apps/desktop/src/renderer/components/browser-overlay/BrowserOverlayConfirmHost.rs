//! Port of `apps/desktop/src/renderer/components/browser-overlay/BrowserOverlayConfirmHost.vue`.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::apps::desktop::src::shared::browser_overlay::BrowserOverlayDialogData;
use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/components/browser-overlay/BrowserOverlayConfirmHost.vue";
pub const TS_LINES: usize = 47;

pub const TS_FUNCTIONS: &[&str] = &["BuildConfirmHostDialog"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub active: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ConfirmHostRequest {
    pub seq: i64,
    pub title: String,
    pub message: String,
    pub confirm_label: Option<String>,
    pub cancel_label: Option<String>,
    pub variant: Option<String>,
    pub loading: bool,
    pub checkbox: Option<(String, bool)>,
}

pub fn confirm_host_request(value: &Value, loading: bool) -> Option<ConfirmHostRequest> {
    let object = value.as_object()?;
    let seq = object.get("seq")?.as_i64()?;
    let title = object.get("title")?.as_str()?.to_string();
    let message = object.get("message")?.as_str()?.to_string();
    let confirm_label = object.get("confirmLabel").and_then(Value::as_str).map(str::to_string);
    let cancel_label = object.get("cancelLabel").and_then(Value::as_str).map(str::to_string);
    let variant = object.get("variant").and_then(Value::as_str).map(str::to_string);
    let checkbox = object.get("checkbox").and_then(|checkbox| {
        let c = checkbox.as_object()?;
        Some((
            c.get("label")?.as_str()?.to_string(),
            c.get("checked").and_then(Value::as_bool).unwrap_or(false),
        ))
    });
    Some(ConfirmHostRequest {
        seq,
        title,
        message,
        confirm_label,
        cancel_label,
        variant,
        loading,
        checkbox,
    })
}

pub fn confirm_host_dialog_data(request: &ConfirmHostRequest, active: bool, locale: Locale) -> Option<BrowserOverlayDialogData> {
    if !active {
        return None;
    }
    Some(BrowserOverlayDialogData {
        dialog_id: "global-confirm".to_string(),
        title: request.title.clone(),
        message: request.message.clone(),
        confirm_label: request
            .confirm_label
            .clone()
            .unwrap_or_else(|| t(locale, "common.confirm").to_string()),
        cancel_label: request
            .cancel_label
            .clone()
            .unwrap_or_else(|| t(locale, "common.cancel").to_string()),
        close_label: t(locale, "common.close").to_string(),
        variant_primary: false,
        dismissible: true,
        loading: request.loading,
        checkbox: request
            .checkbox
            .as_ref()
            .map(|(label, checked)| (label.clone(), *checked, false)),
        ..Default::default()
    })
}

pub fn confirm_host_variant_is_danger(request: &ConfirmHostRequest) -> bool {
    request.variant.as_deref().unwrap_or("danger") == "danger"
}

pub fn browser_overlay_confirm_host_el(request: &ConfirmHostRequest, active: bool, locale: Locale) -> gpui::AnyElement {
    use gpui::{div, prelude::*, px};
    let th = crate::packages::app_ui::src::theme::theme();
    let Some(data) = confirm_host_dialog_data(request, active, locale) else {
        return div().into_any_element();
    };
    let danger = confirm_host_variant_is_danger(request);
    div()
        .w(px(380.0))
        .p(px(16.0))
        .rounded(px(12.0))
        .border_1()
        .border_color(th.line)
        .bg(th.bg)
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(div().text_sm().text_color(th.text_strong).child(data.title))
        .child(div().text_xs().text_color(th.muted).child(data.message))
        .child(
            div()
                .flex()
                .justify_end()
                .gap(px(8.0))
                .child(
                    div()
                        .px(px(10.0))
                        .py(px(6.0))
                        .rounded(px(8.0))
                        .bg(th.surface)
                        .text_xs()
                        .text_color(th.text)
                        .child(data.cancel_label),
                )
                .child(
                    div()
                        .px(px(10.0))
                        .py(px(6.0))
                        .rounded(px(8.0))
                        .bg(if danger { th.danger } else { th.send_bg })
                        .text_xs()
                        .text_color(if danger { th.bg } else { th.send_icon })
                        .child(data.confirm_label),
                ),
        )
        .into_any_element()
}

pub fn build_confirm_host_dialog(
    request: &ConfirmHostRequest,
    active: bool,
    locale: Locale,
) -> Option<BrowserOverlayDialogData> {
    confirm_host_dialog_data(request, active, locale)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn builds_dialog_data_from_request() {
        let payload = json!({
            "seq": 7,
            "title": "Delete",
            "message": "Sure?",
            "confirmLabel": "Yes",
            "variant": "danger",
            "checkbox": { "label": "Don't ask again", "checked": true }
        });
        let request = confirm_host_request(&payload, true).unwrap();
        assert_eq!(request.seq, 7);
        let dialog = confirm_host_dialog_data(&request, true, Locale::En).unwrap();
        assert_eq!(dialog.dialog_id, "global-confirm");
        assert_eq!(dialog.confirm_label, "Yes");
        assert_eq!(dialog.cancel_label, t(Locale::En, "common.cancel"));
        assert!(dialog.loading);
        assert_eq!(dialog.checkbox.as_ref().map(|c| c.0.as_str()), Some("Don't ask again"));
        assert!(confirm_host_variant_is_danger(&request));
        assert!(confirm_host_dialog_data(&request, false, Locale::En).is_none());
        assert!(confirm_host_request(&json!({"title": "no seq"}), false).is_none());
    }
}
