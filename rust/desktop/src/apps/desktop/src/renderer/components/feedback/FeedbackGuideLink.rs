//! Port of `apps/desktop/src/renderer/components/feedback/FeedbackGuideLink.vue` (38 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/components/feedback/FeedbackGuideLink.vue";
pub const TS_LINES: usize = 38;

pub const TS_FUNCTIONS: &[&str] = &["guideHref"];
pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Props {
    pub iconOnly: bool,
    pub urls: Value,
}

pub fn guide_href(locale_tag: &str, zh_url: Option<&str>, en_url: Option<&str>) -> String {
    let is_zh = locale_tag.starts_with("zh");
    let custom = if is_zh { zh_url } else { en_url };
    if let Some(url) = custom.filter(|u| !u.is_empty()) {
        return url.to_string();
    }
    if is_zh {
        "https://www.kimi.com/code/docs/kimi-code/feedback.html".to_string()
    } else {
        "https://www.kimi.com/code/docs/en/kimi-code/feedback.html".to_string()
    }
}

pub fn feedback_guide_link_el(label: &str, icon_only: bool, locale_tag: &str) -> gpui::AnyElement {
    use gpui::{div, prelude::*, px};
    let th = crate::packages::app_ui::src::theme::theme();
    let href = guide_href(locale_tag, None, None);
    div()
        .px(px(6.0))
        .py(px(4.0))
        .rounded(px(6.0))
        .text_xs()
        .text_color(th.link)
        .child(if icon_only { "?".to_string() } else { label.to_string() })
        .on_mouse_down(gpui::MouseButton::Left, move |_, _, cx| { cx.stop_propagation(); crate::apps::desktop::src::renderer::lib::native_open_in::open_url(&href); })
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn resolves_feedback_guide_href_by_locale() {
        assert_eq!(
            guide_href("zh-CN", None, None),
            "https://www.kimi.com/code/docs/kimi-code/feedback.html"
        );
        assert_eq!(
            guide_href("en-US", None, None),
            "https://www.kimi.com/code/docs/en/kimi-code/feedback.html"
        );
        assert_eq!(
            guide_href("zh", Some("https://custom/zh"), Some("https://custom/en")),
            "https://custom/zh"
        );
    }
}
