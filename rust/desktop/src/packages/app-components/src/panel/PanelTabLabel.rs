//! Port of `packages/app-components/src/panel/PanelTabLabel.vue` (37 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/panel/PanelTabLabel.vue";
pub const TS_LINES: usize = 37;

pub const TS_FUNCTIONS: &[&str] = &["shouldShowFavicon", "resolvedIcon", "resolvedTitle"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Props {
    pub title: String,
    pub icon: String,
    pub presentation: Option<PanelTabPresentationView>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PanelTabPresentationView {
    pub title: Option<String>,
    pub icon: Option<String>,
    pub favicon: Option<String>,
}

pub fn should_show_favicon(favicon: Option<&str>, favicon_failed: bool) -> bool {
    favicon.is_some_and(|s| !s.is_empty()) && !favicon_failed
}

pub fn resolved_icon<'a>(fallback: &'a str, presentation: Option<&'a PanelTabPresentationView>) -> &'a str {
    presentation
        .and_then(|p| p.icon.as_deref())
        .filter(|s| !s.is_empty())
        .unwrap_or(fallback)
}

pub fn resolved_title<'a>(fallback: &'a str, presentation: Option<&'a PanelTabPresentationView>) -> &'a str {
    presentation
        .and_then(|p| p.title.as_deref())
        .filter(|s| !s.is_empty())
        .unwrap_or(fallback)
}

pub fn panel_tab_label_el(
    fallback_title: &str,
    fallback_icon: &str,
    presentation: Option<&PanelTabPresentationView>,
    th: Theme,
) -> Div {
    let title = resolved_title(fallback_title, presentation);
    let icon = resolved_icon(fallback_icon, presentation);
    let icon_el: AnyElement = if icon.ends_with(".svg") {
        svg()
            .path(SharedString::from(icon.to_string()))
            .size(px(13.))
            .text_color(th.faint)
            .into_any_element()
    } else {
        div()
            .flex_none()
            .text_color(th.faint)
            .child(icon.to_string())
            .into_any_element()
    };
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.))
        .min_w_0()
        .text_size(px(12.))
        .child(icon_el)
        .child(div().flex_1().min_w_0().truncate().text_color(th.text).child(title.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn falls_back_from_failed_favicon_to_icon_and_title() {
        let pres = PanelTabPresentationView {
            title: Some("Docs".into()),
            icon: Some("globe".into()),
            favicon: Some("https://example.com/fav.ico".into()),
        };
        assert!(should_show_favicon(pres.favicon.as_deref(), false));
        assert!(!should_show_favicon(pres.favicon.as_deref(), true));
        assert_eq!(resolved_icon("file", Some(&pres)), "globe");
        assert_eq!(resolved_title("Tab", Some(&pres)), "Docs");
    }
}
