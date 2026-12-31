//! Port of `apps/desktop/src/renderer/components/panel/PanelLauncher.vue` (70 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/components/panel/PanelLauncher.vue";
pub const TS_LINES: usize = 70;

pub const TS_FUNCTIONS: &[&str] = &["itemSize", "launcherFlags"];
pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Props {
    pub canOpenDiff: bool,
    pub canOpenFiles: bool,
    pub canOpenTerm: bool,
    pub canOpenBrowser: bool,
    pub canOpenBtw: bool,
}

pub fn item_size(is_mobile: bool) -> &'static str {
    if is_mobile { "lg" } else { "md" }
}

pub fn launcher_flags(props: &Props) -> [(&'static str, bool); 5] {
    [
        ("diff", props.canOpenDiff),
        ("files", props.canOpenFiles),
        ("browser", props.canOpenBrowser),
        ("term", props.canOpenTerm),
        ("btw", props.canOpenBtw),
    ]
}

pub fn panel_launcher_el(props: &Props, is_mobile: bool) -> gpui::AnyElement {
    use gpui::{div, prelude::*, px};
    let th = crate::packages::app_ui::src::theme::theme();
    let compact = item_size(is_mobile) == "md";
    let pad = if compact { 8.0 } else { 12.0 };
    div()
        .flex()
        .flex_wrap()
        .gap(px(8.0))
        .p(px(pad))
        .children(launcher_flags(props).into_iter().filter(|(_, on)| *on).map(|(name, _)| {
            div()
                .px(px(pad))
                .py(px(if compact { 6.0 } else { 10.0 }))
                .rounded(px(8.0))
                .border_1()
                .border_color(th.line)
                .bg(th.bg)
                .text_xs()
                .text_color(th.text)
                .child(name)
        }))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn maps_launcher_props_and_mobile_size() {
        assert_eq!(item_size(true), "lg");
        assert_eq!(item_size(false), "md");
        let props = Props {
            canOpenDiff: true,
            canOpenFiles: true,
            canOpenTerm: false,
            canOpenBrowser: true,
            canOpenBtw: false,
        };
        let flags = launcher_flags(&props);
        assert_eq!(flags[0], ("diff", true));
        assert_eq!(flags[3], ("term", false));
    }
}
