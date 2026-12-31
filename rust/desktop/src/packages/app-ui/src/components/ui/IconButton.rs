//! Port of `packages/app-ui/src/components/ui/IconButton.vue` (74 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-ui/src/components/ui/IconButton.vue";
pub const TS_LINES: usize = 74;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, PartialEq)]
pub struct Props {
    pub size: String,
    pub tone: String,
    pub disabled: bool,
    pub pressed: bool,
    pub label: String,
    pub tooltip: String,
    pub tooltipArrow: bool,
    pub keys: Vec<String>,
    pub r#type: String,
}

impl Default for Props {
    fn default() -> Self {
        Self {
            size: "md".to_string(),
            tone: "default".to_string(),
            disabled: false,
            pressed: false,
            label: String::new(),
            tooltip: String::new(),
            tooltipArrow: false,
            keys: Vec::new(),
            r#type: "button".to_string(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct IconButtonAttributes {
    pub class: String,
    pub aria_pressed: Option<bool>,
    pub button_type: String,
    pub disabled: bool,
    pub aria_label: Option<String>,
}

impl Props {
    pub fn classes(&self) -> Vec<String> {
        let mut classes = vec!["ui-icon-button".to_string(), format!("ui-icon-button--{}", self.size)];
        if self.tone == "danger" {
            classes.push("ui-icon-button--danger".to_string());
        }
        if self.pressed {
            classes.push("is-pressed".to_string());
        }
        classes
    }

    pub fn attributes(&self) -> IconButtonAttributes {
        IconButtonAttributes {
            class: self.classes().join(" "),
            aria_pressed: self.pressed.then_some(true),
            button_type: self.r#type.clone(),
            disabled: self.disabled,
            aria_label: (!self.label.is_empty()).then(|| self.label.clone()),
        }
    }

    pub fn has_tooltip(&self) -> bool {
        !self.tooltip.is_empty()
    }

    pub fn on_click(&self, emit: impl FnOnce()) -> bool {
        if self.disabled {
            return false;
        }
        emit();
        true
    }

    #[track_caller]
    pub fn icon_button_el(&self, content: impl IntoElement) -> AnyElement {
        NativeIconButton::new(ElementId::CodeLocation(*std::panic::Location::caller()), self.clone(), content).into_any_element()
    }
}

#[derive(IntoElement)]
pub struct NativeIconButton {
    id: ElementId,
    props: Props,
    content: AnyElement,
    on_click: Option<super::Button::ActionCallback>,
}

impl NativeIconButton {
    pub fn new(id: impl Into<ElementId>, props: Props, content: impl IntoElement) -> Self {
        Self { id: id.into(), props, content: content.into_any_element(), on_click: None }
    }
    pub fn on_click(mut self, callback: impl Fn(&mut Window, &mut App) + 'static) -> Self { self.on_click = Some(std::rc::Rc::new(callback)); self }
}

impl RenderOnce for NativeIconButton {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let props = self.props;
        let callback = self.on_click;
        let button = super::Button::NativeButton::new("button", super::Button::Props {
            variant: if props.pressed { "secondary".into() } else { "ghost".into() }, size: props.size.clone(),
            disabled: props.disabled, danger: props.tone == "danger", r#type: props.r#type, ..Default::default()
        }, self.content).label(props.label).selected(props.pressed)
            .on_click(move |window, cx| { if let Some(callback) = &callback { callback(window, cx); } });
        let side = match props.size.as_str() { "xs" => 24., "sm" => 28., "lg" => 36., _ => 32. };
        let content = div().w(px(side)).h(px(side)).flex_none().flex().items_center().justify_center().child(button);
        super::Tooltip::NativeTooltip::new(self.id, super::Tooltip::Props {
            text: Value::String(props.tooltip), keys: props.keys, arrow: props.tooltipArrow, ..Default::default()
        }, content)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn builds_attributes_with_pressed_and_label() {
        let props = Props { pressed: true, label: "Close".into(), ..Props::default() };
        let attrs = props.attributes();
        assert_eq!(attrs.class, "ui-icon-button ui-icon-button--md is-pressed");
        assert_eq!(attrs.aria_pressed, Some(true));
        assert_eq!(attrs.aria_label.as_deref(), Some("Close"));
        assert_eq!(attrs.button_type, "button");
    }

    #[core::prelude::v1::test]
    fn danger_tone_and_disabled_click_guard() {
        let props = Props { tone: "danger".into(), disabled: true, tooltip: "Delete".into(), ..Props::default() };
        assert_eq!(
            props.classes(),
            vec!["ui-icon-button", "ui-icon-button--md", "ui-icon-button--danger"]
        );
        assert!(props.has_tooltip());
        let mut clicked = false;
        assert!(!props.on_click(|| clicked = true));
        assert!(!clicked);
    }
}
