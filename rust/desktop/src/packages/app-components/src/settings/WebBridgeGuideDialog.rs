//! Port of `packages/app-components/src/extensions/plugins/WebBridgeGuideDialog.vue` (133 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_components::src::settings::web_bridge_extension::{
    webbridge_extension_link, WebBridgeBrowser, WebBridgeExtensionLink,
};
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/extensions/plugins/WebBridgeGuideDialog.vue";
pub const TS_LINES: usize = 133;

pub const TS_FUNCTIONS: &[&str] = &["isDialogVisible", "browsers", "selectBrowser", "later", "done"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Props {
    pub open: bool,
    pub checking: bool,
}

pub fn is_dialog_visible(props: &Props) -> bool {
    props.open
}

pub fn web_bridge_guide_dialog_el(open: bool, title: &str, th: Theme, actions: Vec<AnyElement>) -> Div {
    if !open {
        return div();
    }
    let mut dialog = div()
        .rounded(px(18.))
        .shadow(crate::packages::app_ui::src::theme::sheet_shadow())
        .border(px(1.))
        .border_color(th.line)
        .bg(th.surface)
        .p(px(16.))
        .flex()
        .flex_col()
        .gap(px(10.))
        .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).text_color(th.text_strong).child(title.to_string()));
    if !actions.is_empty() {
        let mut foot = div().flex().flex_row().justify_end().gap(px(8.));
        for act in actions {
            foot = foot.child(act);
        }
        dialog = dialog.child(foot);
    }
    dialog
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WebBridgeGuideDialogEvent {
    Later,
    Done,
    SelectBrowser(WebBridgeBrowser),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WebBridgeGuideDialogState {
    pub props: Props,
    pub events: Vec<WebBridgeGuideDialogEvent>,
}

impl Default for WebBridgeGuideDialogState {
    fn default() -> Self {
        Self::new(Props::default())
    }
}

impl WebBridgeGuideDialogState {
    pub fn new(props: Props) -> Self {
        Self { props, events: Vec::new() }
    }

    pub fn sync_props(&mut self, props: Props) {
        self.props = props;
    }

    pub fn visible(&self) -> bool {
        is_dialog_visible(&self.props)
    }

    pub fn browsers(&self) -> Vec<WebBridgeBrowser> {
        vec![WebBridgeBrowser::Chrome, WebBridgeBrowser::Edge]
    }

    pub fn links(&self) -> Vec<(WebBridgeBrowser, WebBridgeExtensionLink)> {
        self.browsers()
            .into_iter()
            .map(|browser| (browser, webbridge_extension_link(browser)))
            .collect()
    }

    pub fn select_browser(&mut self, browser: WebBridgeBrowser) {
        self.events
            .push(WebBridgeGuideDialogEvent::SelectBrowser(browser));
    }

    pub fn later(&mut self) {
        self.events.push(WebBridgeGuideDialogEvent::Later);
    }

    pub fn done(&mut self) {
        self.events.push(WebBridgeGuideDialogEvent::Done);
    }
}

#[derive(IntoElement)]
pub struct NativeWebBridgeGuideDialog {
    id: ElementId,
    props: Props,
    locale: crate::packages::app_i18n::src::i18n::Locale,
    event: std::rc::Rc<dyn Fn(WebBridgeGuideDialogEvent, &mut Window, &mut App)>,
}

impl NativeWebBridgeGuideDialog {
    pub fn new(id: impl Into<ElementId>, props: Props, locale: crate::packages::app_i18n::src::i18n::Locale,
        event: impl Fn(WebBridgeGuideDialogEvent, &mut Window, &mut App) + 'static) -> Self {
        Self { id: id.into(), props, locale, event: std::rc::Rc::new(event) }
    }
}

impl RenderOnce for NativeWebBridgeGuideDialog {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        use crate::packages::app_ui::src::components::ui::{Button, Dialog, Icon};
        let mut browsers = div().flex().flex_col().gap(px(8.));
        for browser in [WebBridgeBrowser::Chrome, WebBridgeBrowser::Edge] {
            let link = webbridge_extension_link(browser); let event = self.event.clone();
            browsers = browsers.child(Button::NativeButton::new(link.label, Button::Props { variant: "ghost".into(), ..Default::default() },
                div().w_full().flex().items_center().gap(px(10.)).child(link.label).child(div().flex_1())
                    .children(Icon::native_icon("external-link", 14., theme().muted)))
                .on_click(move |window, cx| event(WebBridgeGuideDialogEvent::SelectBrowser(browser), window, cx)));
        }
        let later = self.event.clone(); let done = self.event.clone(); let close = self.event;
        Dialog::NativeDialog::new(self.id, Dialog::Props { open: self.props.open, size: "md".into(),
            title: t(self.locale, "settings.plugins.webbridgeGuideTitle").to_string(),
            description: t(self.locale, "settings.plugins.webbridgeGuideDescription").to_string(), hideClose: true,
            closeOnEsc: !self.props.checking, closeOnOverlay: !self.props.checking, ..Default::default() }, browsers)
            .foot(div().flex().items_center().gap(px(8.))
                .child(Button::NativeButton::new("later", Button::Props { variant: "ghost".into(), disabled: self.props.checking, ..Default::default() }, t(self.locale, "settings.plugins.webbridgeGuideLater").to_string())
                    .on_click(move |window, cx| later(WebBridgeGuideDialogEvent::Later, window, cx)))
                .child(div().flex_1())
                .child(Button::NativeButton::new("done", Button::Props { loading: self.props.checking, ..Default::default() }, t(self.locale, "settings.plugins.webbridgeGuideDone").to_string())
                    .on_click(move |window, cx| done(WebBridgeGuideDialogEvent::Done, window, cx))))
            .on_close(move |window, cx| close(WebBridgeGuideDialogEvent::Later, window, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn reflects_web_bridge_guide_open_state() {
        assert!(is_dialog_visible(&Props { open: true, checking: false }));
        assert!(!is_dialog_visible(&Props { open: false, checking: true }));
        let mut state = WebBridgeGuideDialogState::new(Props { open: true, checking: true });
        assert!(state.visible());
        state.sync_props(Props { open: false, checking: false });
        assert!(!state.visible());
    }

    #[core::prelude::v1::test]
    fn exposes_browser_links_and_emits_actions() {
        let mut state = WebBridgeGuideDialogState::new(Props { open: true, checking: false });
        let browsers = state.browsers();
        assert_eq!(browsers, vec![WebBridgeBrowser::Chrome, WebBridgeBrowser::Edge]);
        let links = state.links();
        assert_eq!(links.len(), 2);
        assert_eq!(links[0].1.label, "Chrome");
        assert_eq!(links[1].1.label, "Edge");
        state.select_browser(WebBridgeBrowser::Edge);
        state.later();
        state.done();
        assert_eq!(
            state.events,
            vec![
                WebBridgeGuideDialogEvent::SelectBrowser(WebBridgeBrowser::Edge),
                WebBridgeGuideDialogEvent::Later,
                WebBridgeGuideDialogEvent::Done,
            ]
        );
    }
}
