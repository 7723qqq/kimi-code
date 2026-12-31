//! Port of `packages/app-ui/src/components/ui/Switch.vue` (86 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-ui/src/components/ui/Switch.vue";
pub const TS_LINES: usize = 86;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, PartialEq)]
pub struct Props {
    pub modelValue: bool,
    pub disabled: bool,
    pub label: String,
    pub size: String,
    pub decorative: bool,
}

impl Default for Props {
    fn default() -> Self {
        Self {
            modelValue: false,
            disabled: false,
            label: String::new(),
            size: "sm".to_string(),
            decorative: false,
        }
    }
}

impl Props {
    pub fn classes(&self) -> Vec<String> {
        let mut classes = vec!["ui-switch".to_string(), format!("ui-switch--{}", self.size)];
        if self.modelValue {
            classes.push("is-on".to_string());
        }
        if self.disabled {
            classes.push("is-disabled".to_string());
        }
        classes
    }

    pub fn class_attr(&self) -> String {
        self.classes().join(" ")
    }

    pub fn next_value(&self) -> bool {
        !self.modelValue
    }

    pub fn toggle(&self, emit: impl FnOnce(bool)) -> bool {
        if self.disabled || self.decorative {
            return false;
        }
        emit(self.next_value());
        true
    }

    pub fn role(&self) -> Option<&'static str> {
        (!self.decorative).then_some("switch")
    }

    pub fn aria_checked(&self) -> Option<bool> {
        (!self.decorative).then_some(self.modelValue)
    }

    #[track_caller]
    pub fn switch_el(&self, content: impl IntoElement) -> AnyElement {
        NativeSwitch::new(ElementId::CodeLocation(*std::panic::Location::caller()), self.clone())
            .content(content).into_any_element()
    }
}

#[derive(IntoElement)]
pub struct NativeSwitch {
    id: ElementId,
    props: Props,
    content: Option<AnyElement>,
    on_change: Option<super::Button::BoolCallback>,
}

impl NativeSwitch {
    pub fn new(id: impl Into<ElementId>, props: Props) -> Self { Self { id: id.into(), props, content: None, on_change: None } }
    pub fn content(mut self, content: impl IntoElement) -> Self { self.content = Some(content.into_any_element()); self }
    pub fn on_change(mut self, callback: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(std::rc::Rc::new(callback)); self
    }
}

impl RenderOnce for NativeSwitch {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let props = self.props;
        let state = window.use_keyed_state(self.id.clone(), cx, |_, cx| super::Checkbox::NativeToggleState {
            model: props.modelValue, value: props.modelValue, focus: cx.focus_handle(),
        });
        state.update(cx, |this, _| {
            if this.model != props.modelValue { this.model = props.modelValue; this.value = props.modelValue; }
        });
        let native = state.read(cx);
        let value = native.value;
        let focus = native.focus.clone();
        let th = theme();
        let large = props.size == "lg";
        let (width, height, thumb) = if large { (40., 24., 20.) } else { (32., 20., 16.) };
        let track = div().relative().flex_none().w(px(width)).h(px(height)).rounded_full()
            .bg(if value { th.accent } else { th.line_strong })
            .child(div().absolute().top(px(2.)).left(px(if value { width - thumb - 2. } else { 2. }))
                .size(px(thumb)).rounded_full().bg(th.raised).shadow_sm());
        let mut root = div().id(self.id).flex().items_center().gap(px(8.)).text_color(th.text)
            .when(props.disabled, |el| el.opacity(0.5)).child(track);
        if let Some(content) = self.content { root = root.child(content); }
        if !props.decorative {
            root = root.role(Role::Switch).aria_label(props.label)
                .aria_toggled(if value { gpui_kit::accesskit::Toggled::True } else { gpui_kit::accesskit::Toggled::False })
                .child(super::Dialog::NativeFocusRegistration::new("focus-registration", &focus, !props.disabled))
                .when(!props.disabled, |el| el.track_focus(&focus).tab_index(0).cursor_pointer()
                    .focus_visible(move |style| style.border_1().border_color(th.focus_line)));
            let callback = self.on_change;
            let state = state.downgrade();
            root = root.on_click(move |_, window, cx| {
                if props.disabled { return; }
                let _ = state.update(cx, |this, cx| {
                    this.value = !this.value;
                    if let Some(callback) = &callback { callback(this.value, window, cx); }
                    cx.notify();
                });
            });
        }
        root
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn classes_and_aria_follow_state() {
        let props = Props { modelValue: true, size: "lg".into(), ..Props::default() };
        assert_eq!(props.class_attr(), "ui-switch ui-switch--lg is-on");
        assert_eq!(props.role(), Some("switch"));
        assert_eq!(props.aria_checked(), Some(true));
        assert!(!props.next_value());
        let decorative = Props { decorative: true, modelValue: true, ..Props::default() };
        assert_eq!(decorative.role(), None);
        assert_eq!(decorative.aria_checked(), None);
    }

    #[core::prelude::v1::test]
    fn toggle_emits_inverse_only_when_interactive() {
        let props = Props::default();
        let mut next = None;
        assert!(props.toggle(|value| next = Some(value)));
        assert_eq!(next, Some(true));
        let disabled = Props { disabled: true, ..Props::default() };
        assert!(!disabled.toggle(|_| panic!("disabled must not emit")));
        let decorative = Props { decorative: true, ..Props::default() };
        assert!(!decorative.toggle(|_| panic!("decorative must not emit")));
    }
}
