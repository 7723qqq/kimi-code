//! Port of `packages/app-components/src/chat/MessageTime.vue`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/MessageTime.vue";
pub const TS_LINES: usize = 32;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub time: String,
}

impl Props {
    /// TS `display` computed: `formatMessageTime(time, t('conversation.yesterday'))`.
    pub fn display(&self, locale: crate::packages::app_i18n::src::i18n::Locale) -> String {
        crate::packages::app_core::src::lib::format_message_time::msg_time_label(&self.time, locale)
    }
}

pub fn message_time_el(time: &str, locale: crate::packages::app_i18n::src::i18n::Locale, th: Theme) -> Div {
    let label = crate::packages::app_core::src::lib::format_message_time::msg_time_label(time, locale);
    div().text_size(px(11.)).text_color(th.faint).child(label)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn invalid_times_pass_through_unchanged() {
        let props = Props { time: "not-a-time".to_string() };
        assert_eq!(props.display(crate::packages::app_i18n::src::i18n::Locale::En), "not-a-time");
    }
}
