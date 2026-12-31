//! Port of `packages/app-ui/src/components/ui/Link.vue` (35 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-ui/src/components/ui/Link.vue";
pub const TS_LINES: usize = 35;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, PartialEq)]
pub struct Props {
    pub href: String,
    pub variant: String,
    pub external: bool,
    pub underline: bool,
    pub disabled: bool,
    pub r#type: String,
}

impl Default for Props {
    fn default() -> Self {
        Self {
            href: String::new(),
            variant: "default".to_string(),
            external: false,
            underline: false,
            disabled: false,
            r#type: "button".to_string(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkAttributes {
    pub class: String,
    pub href: Option<String>,
    pub target: Option<String>,
    pub rel: Option<String>,
    pub button_type: String,
    pub disabled: bool,
}

impl Props {
    pub fn classes(&self) -> Vec<String> {
        let mut classes = vec!["ui-link".to_string(), format!("ui-link--{}", self.variant)];
        if self.underline {
            classes.push("ui-link--underline".to_string());
        }
        classes
    }

    pub fn attributes(&self) -> LinkAttributes {
        let anchor = !self.href.is_empty();
        LinkAttributes {
            class: self.classes().join(" "),
            href: anchor.then(|| self.href.clone()),
            target: (anchor && self.external).then(|| "_blank".to_string()),
            rel: (anchor && self.external).then(|| "noopener noreferrer".to_string()),
            button_type: self.r#type.clone(),
            disabled: !anchor && self.disabled,
        }
    }

    #[track_caller]
    pub fn link_el(&self, content: impl IntoElement) -> AnyElement {
        NativeLink::new(ElementId::CodeLocation(*std::panic::Location::caller()), self.clone(), content).into_any_element()
    }
}

#[derive(IntoElement)]
pub struct NativeLink {
    id: ElementId,
    props: Props,
    content: AnyElement,
    on_click: Option<super::Button::ActionCallback>,
}

impl NativeLink {
    pub fn new(id: impl Into<ElementId>, props: Props, content: impl IntoElement) -> Self {
        Self { id: id.into(), props, content: content.into_any_element(), on_click: None }
    }
    pub fn on_click(mut self, callback: impl Fn(&mut Window, &mut App) + 'static) -> Self { self.on_click = Some(std::rc::Rc::new(callback)); self }
}

impl RenderOnce for NativeLink {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let props = self.props;
        let focus = window.use_keyed_state(self.id.clone(), cx, |_, cx| cx.focus_handle()).read(cx).clone();
        let th = theme();
        let anchor = !props.href.is_empty();
        let disabled = !anchor && props.disabled;
        let callback = self.on_click;
        div().id(self.id).role(if anchor { Role::Link } else { Role::Button })
            .text_color(if props.variant == "muted" { th.muted } else { th.link })
            .when(props.underline, |el| el.underline())
            .when(disabled, |el| el.opacity(0.5))
            .when(!disabled, |el| el.track_focus(&focus).tab_index(0).cursor_pointer()
                .focus_visible(move |style| style.border_1().border_color(th.focus_line)))
            .child(self.content)
            .child(super::Dialog::NativeFocusRegistration::new("focus-registration", &focus, !disabled))
            .on_click(move |_, window, cx| {
                if disabled { window.prevent_default(); cx.stop_propagation(); return; }
                if let Some(callback) = &callback { callback(window, cx); }
                else if anchor { cx.open_url(&props.href); }
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn anchor_attributes_for_external_and_variants() {
        let props = Props { href: "https://example.com".into(), external: true, underline: true, variant: "muted".into(), ..Props::default() };
        let attrs = props.attributes();
        assert_eq!(attrs.class, "ui-link ui-link--muted ui-link--underline");
        assert_eq!(attrs.href.as_deref(), Some("https://example.com"));
        assert_eq!(attrs.target.as_deref(), Some("_blank"));
        assert_eq!(attrs.rel.as_deref(), Some("noopener noreferrer"));
        assert!(!attrs.disabled);
    }

    #[core::prelude::v1::test]
    fn button_fallback_ignores_anchor_attrs() {
        let props = Props { disabled: true, r#type: "submit".into(), external: true, ..Props::default() };
        let attrs = props.attributes();
        assert_eq!(attrs.href, None);
        assert_eq!(attrs.target, None);
        assert_eq!(attrs.rel, None);
        assert_eq!(attrs.button_type, "submit");
        assert!(attrs.disabled);
    }
}
