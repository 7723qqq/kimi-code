//! Port of `packages/app-ui/src/components/ui/Checkbox.vue` (69 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-ui/src/components/ui/Checkbox.vue";
pub const TS_LINES: usize = 69;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub modelValue: bool,
    pub disabled: bool,
    pub indeterminate: bool,
    pub label: String,
    pub decorative: bool,
}

impl Props {
    pub fn classes(&self) -> Vec<String> {
        let mut classes = vec!["ui-check".to_string()];
        if self.decorative {
            classes.push("ui-check--decorative".to_string());
        }
        if self.modelValue || self.indeterminate {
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

    pub fn icon_name(&self) -> &'static str {
        if self.indeterminate {
            "minus"
        } else {
            "check"
        }
    }

    pub fn on_change(&self, checked: bool, emit: impl FnOnce(bool)) -> bool {
        if self.disabled || self.decorative {
            return false;
        }
        emit(checked);
        true
    }

    #[track_caller]
    pub fn checkbox_el(&self, label_content: Option<AnyElement>) -> AnyElement {
        NativeCheckbox::new(ElementId::CodeLocation(*std::panic::Location::caller()), self.clone())
            .content(label_content).into_any_element()
    }
}

#[derive(IntoElement)]
pub struct NativeCheckbox {
    id: ElementId,
    props: Props,
    content: Option<AnyElement>,
    on_change: Option<super::Button::BoolCallback>,
}

impl NativeCheckbox {
    pub fn new(id: impl Into<ElementId>, props: Props) -> Self {
        Self { id: id.into(), props, content: None, on_change: None }
    }
    pub fn content(mut self, content: Option<AnyElement>) -> Self { self.content = content; self }
    pub fn on_change(mut self, callback: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(std::rc::Rc::new(callback)); self
    }
}

pub(crate) struct NativeToggleState {
    pub model: bool,
    pub value: bool,
    pub focus: FocusHandle,
}

impl RenderOnce for NativeCheckbox {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let props = self.props;
        let state = window.use_keyed_state(self.id.clone(), cx, |_, cx| NativeToggleState {
            model: props.modelValue, value: props.modelValue, focus: cx.focus_handle(),
        });
        state.update(cx, |this, _| {
            if this.model != props.modelValue { this.model = props.modelValue; this.value = props.modelValue; }
        });
        let native = state.read(cx);
        let value = native.value;
        let focus = native.focus.clone();
        let th = theme();
        let checked = value || props.indeterminate;
        let icon = if props.indeterminate { "minus" } else { "check" };
        let mut root = div().id(self.id).flex().items_center().gap(px(8.)).text_color(th.text)
            .when(props.disabled, |el| el.opacity(0.5))
            .child(div().flex_none().size(px(16.)).rounded(px(4.)).border_1()
                .border_color(if checked { th.accent } else { th.line_strong })
                .bg(if checked { th.accent } else { th.raised }).flex().items_center().justify_center()
                .when(checked, |el| el.children(super::Icon::native_icon(icon, 12., th.bg))));
        root = if let Some(content) = self.content { root.child(content) }
            else if !props.label.is_empty() { root.child(props.label.clone()) } else { root };
        if !props.decorative {
            root = root.role(Role::CheckBox).aria_label(props.label)
                .aria_toggled(if props.indeterminate { gpui_kit::accesskit::Toggled::Mixed } else if value { gpui_kit::accesskit::Toggled::True } else { gpui_kit::accesskit::Toggled::False })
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
    fn classes_reflect_checked_indeterminate_and_disabled() {
        let props = Props { indeterminate: true, disabled: true, ..Props::default() };
        assert_eq!(props.icon_name(), "minus");
        assert_eq!(
            props.classes(),
            vec!["ui-check", "is-on", "is-disabled"]
        );
        let decorative = Props { decorative: true, modelValue: true, ..Props::default() };
        assert_eq!(decorative.class_attr(), "ui-check ui-check--decorative is-on");
    }

    #[core::prelude::v1::test]
    fn emits_change_only_when_interactive() {
        let props = Props::default();
        let mut seen = None;
        assert!(props.on_change(true, |value| seen = Some(value)));
        assert_eq!(seen, Some(true));
        let disabled = Props { disabled: true, ..Props::default() };
        let mut count = 0;
        assert!(!disabled.on_change(true, |_| count += 1));
        let decorative = Props { decorative: true, ..Props::default() };
        assert!(!decorative.on_change(false, |_| count += 1));
        assert_eq!(count, 0);
    }
}
