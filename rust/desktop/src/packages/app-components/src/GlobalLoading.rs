//! Port of `packages/app-components/src/GlobalLoading.vue` (160 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_i18n::src::i18n;
use crate::prelude::*;

fn tr_en(key: &str) -> String {
    i18n::t(i18n::Locale::En, key).to_string()
}

pub const TS_SOURCE: &str = "packages/app-components/src/GlobalLoading.vue";
pub const TS_LINES: usize = 160;

pub const TS_FUNCTIONS: &[&str] = &["stageLabel", "issueTitle", "issueMessage"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub fn stage_label(stage: Option<&str>, retries: u32) -> String {
    let base = match stage {
        Some("auth") => tr_en("app.connectingStageAuth"),
        Some("server") => tr_en("app.connectingStageServer"),
        Some("config") => tr_en("app.connectingStageConfig"),
        Some("sessions") => tr_en("app.connectingStageSessions"),
        Some("session") => tr_en("app.connectingStageSession"),
        _ => return String::new(),
    };
    if retries > 0 {
        format!("{base}{}", tr_en("app.connectingRetrySuffix").replace("{n}", &retries.to_string()))
    } else {
        base
    }
}

pub fn issue_title(kind: Option<&str>) -> String {
    match kind {
        Some("network") => tr_en("app.connectingIssueNetworkTitle"),
        Some("timeout") => tr_en("app.connectingIssueTimeoutTitle"),
        Some("api") => tr_en("app.connectingIssueApiTitle"),
        Some("unknown") => tr_en("app.connectingIssueUnknownTitle"),
        _ => String::new(),
    }
}

pub fn issue_message(kind: Option<&str>, message: &str) -> String {
    match kind {
        Some("network") => tr_en("app.connectingIssueNetworkMessage"),
        Some("timeout") => tr_en("app.connectingIssueTimeoutMessage"),
        Some("api") | Some("unknown") => message.to_string(),
        _ => String::new(),
    }
}

pub fn stage_label_for(stage: Option<&str>, retries: u32, locale: i18n::Locale) -> String {
    let base = match stage {
        Some("auth") => i18n::t(locale, "app.connectingStageAuth").to_string(),
        Some("server") => i18n::t(locale, "app.connectingStageServer").to_string(),
        Some("config") => i18n::t(locale, "app.connectingStageConfig").to_string(),
        Some("sessions") => i18n::t(locale, "app.connectingStageSessions").to_string(),
        Some("session") => i18n::t(locale, "app.connectingStageSession").to_string(),
        _ => return String::new(),
    };
    if retries > 0 {
        format!(
            "{base}{}",
            i18n::t(locale, "app.connectingRetrySuffix").replace("{n}", &retries.to_string())
        )
    } else {
        base
    }
}

pub fn global_loading_el(stage: Option<&str>, retries: u32, th: Theme) -> Div {
    global_loading_with_locale_el(stage, retries, i18n::Locale::En, th)
}

pub fn global_loading_with_locale_el(
    stage: Option<&str>,
    retries: u32,
    locale: i18n::Locale,
    th: Theme,
) -> Div {
    div()
        .size_full()
        .bg(th.bg)
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(8.))
        .text_size(px(13.))
        .text_color(th.muted)
        .child(stage_label_for(stage, retries, locale))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn maps_boot_stage_and_connect_issue_messages() {
        assert_eq!(stage_label(None, 0), "");
        assert_eq!(issue_title(None), "");
        assert_eq!(issue_message(Some("api"), "HTTP 502"), "HTTP 502");
        assert_eq!(issue_message(None, "ignored"), "");
    }
}
