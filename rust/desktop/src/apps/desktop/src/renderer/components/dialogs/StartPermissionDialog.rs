//! Port of `apps/desktop/src/renderer/components/dialogs/StartPermissionDialog.vue` (118 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;
use crate::packages::app_i18n::src::i18n::{t, Locale};

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/components/dialogs/StartPermissionDialog.vue";
pub const TS_LINES: usize = 118;

pub const TS_FUNCTIONS: &[&str] = &["options"];
pub const TS_EXPORTS: &[(&str, &str)] = &[("Choice", "type")];

pub type Choice = &'static str;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub open: bool,
    pub title: String,
    pub notice: String,
    pub current: String,
    pub allowManual: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PermissionOption {
    pub value: &'static str,
    pub label: String,
    pub description: String,
}

pub fn permission_options(allow_manual: bool, locale: Locale) -> Vec<PermissionOption> {
    let mut rows = vec![
        PermissionOption {
            value: "auto",
            label: t(locale, "commands.startPermission.autoLabel").to_string(),
            description: t(locale, "commands.startPermission.autoDesc").to_string(),
        },
        PermissionOption {
            value: "yolo",
            label: t(locale, "commands.startPermission.yoloLabel").to_string(),
            description: t(locale, "commands.startPermission.yoloDesc").to_string(),
        },
    ];
    if allow_manual {
        rows.push(PermissionOption {
            value: "manual",
            label: t(locale, "commands.startPermission.manualLabel").to_string(),
            description: t(locale, "commands.startPermission.manualDesc").to_string(),
        });
    }
    rows
}

pub fn start_permission_dialog_el(props: &Props, locale: Locale) -> gpui::AnyElement {
    use gpui::{div, prelude::*, px};
    if !props.open {
        return div().into_any_element();
    }
    let th = crate::packages::app_ui::src::theme::theme();
    let options = permission_options(props.allowManual, locale);
    div()
        .w(px(420.0))
        .p(px(16.0))
        .rounded(px(12.0))
        .border_1()
        .border_color(th.line)
        .bg(th.bg)
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(div().text_sm().text_color(th.text_strong).child(props.title.clone()))
        .when(!props.notice.is_empty(), |el| {
            el.child(div().text_xs().text_color(th.muted).child(props.notice.clone()))
        })
        .children(options.into_iter().map(|opt| {
            let selected = props.current == opt.value;
            div()
                .p(px(10.0))
                .rounded(px(8.0))
                .border_1()
                .border_color(if selected { th.accent } else { th.line })
                .bg(if selected { th.accent_soft } else { th.sidebar_bg })
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(div().text_xs().text_color(th.text_strong).child(opt.label))
                .child(div().text_xs().text_color(th.muted).child(opt.description))
        }))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn builds_permission_options_with_optional_manual() {
        let with_manual = permission_options(true, Locale::En);
        assert_eq!(with_manual.len(), 3);
        assert_eq!(with_manual[0].value, "auto");
        assert_eq!(with_manual[1].value, "yolo");
        assert_eq!(with_manual[2].value, "manual");
        let without_manual = permission_options(false, Locale::En);
        assert_eq!(without_manual.len(), 2);
    }
}
