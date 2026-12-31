//! Port of `packages/app-ui/src/components/ui/Input.vue` (82 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-ui/src/components/ui/Input.vue";
pub const TS_LINES: usize = 82;

pub const TS_FUNCTIONS: &[&str] = &["onInput", "focus", "select"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, PartialEq)]
pub struct Props {
    pub modelValue: Value,
    pub size: String,
    pub r#type: String,
    pub placeholder: String,
    pub disabled: bool,
    pub readonly: bool,
    pub error: bool,
    pub embedded: bool,
}

impl Default for Props {
    fn default() -> Self {
        Self {
            modelValue: Value::Null,
            size: "md".to_string(),
            r#type: "text".to_string(),
            placeholder: String::new(),
            disabled: false,
            readonly: false,
            error: false,
            embedded: false,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InputState {
    pub focused: bool,
    pub selection_requested: bool,
}

impl InputState {
    pub fn on_focus_event(&mut self) {
        self.focused = true;
    }

    pub fn on_blur_event(&mut self) {
        self.focused = false;
    }

    pub fn on_focus_call(&mut self) {
        self.focused = true;
    }

    pub fn on_select_call(&mut self) {
        self.selection_requested = true;
    }
}

impl Props {
    pub fn classes(&self) -> Vec<String> {
        let mut classes = vec!["ui-input".to_string(), format!("ui-input--{}", self.size)];
        if self.error {
            classes.push("has-error".to_string());
        }
        if self.embedded {
            classes.push("is-embedded".to_string());
        }
        classes
    }

    pub fn class_attr(&self) -> String {
        self.classes().join(" ")
    }

    pub fn value_text(&self) -> String {
        match &self.modelValue {
            Value::String(text) => text.clone(),
            Value::Number(number) => number.to_string(),
            _ => String::new(),
        }
    }

    pub fn on_input(&self, value: impl Into<String>, emit: impl FnOnce(String)) -> bool {
        if self.disabled || self.readonly {
            return false;
        }
        emit(value.into());
        true
    }

    pub fn focus(&self, state: &mut InputState) {
        if !self.disabled {
            state.on_focus_call();
        }
    }

    pub fn select(&self, state: &mut InputState) {
        if !self.disabled && !self.readonly {
            state.on_select_call();
        }
    }

    #[track_caller]
    pub fn input_el(&self) -> AnyElement {
        NativeInput::new(ElementId::CodeLocation(*std::panic::Location::caller()), self.clone())
            .into_any_element()
    }
}

pub type TextInputCallback = std::rc::Rc<dyn Fn(String, &mut Window, &mut App)>;
pub type TextFocusCallback = std::rc::Rc<dyn Fn(bool, &mut Window, &mut App)>;
pub type TextKeyCallback = std::rc::Rc<dyn Fn(&KeyDownEvent, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct NativeInput {
    id: ElementId,
    props: Props,
    input: Option<Entity<gpui_kit::component::input::InputState>>,
    on_input: Option<TextInputCallback>,
    on_focus: Option<TextFocusCallback>,
    on_key: Option<TextKeyCallback>,
    focus_selectors: Vec<String>,
}

impl NativeInput {
    pub fn focus_selector(mut self, selector: impl Into<String>) -> Self { self.focus_selectors.push(selector.into()); self }
    pub fn new(id: impl Into<ElementId>, props: Props) -> Self {
        Self { id: id.into(), props, input: None, on_input: None, on_focus: None, on_key: None, focus_selectors: Vec::new() }
    }

    pub fn state(mut self, input: &Entity<gpui_kit::component::input::InputState>) -> Self {
        self.input = Some(input.clone());
        self
    }

    pub fn on_input(mut self, callback: impl Fn(String, &mut Window, &mut App) + 'static) -> Self {
        self.on_input = Some(std::rc::Rc::new(callback));
        self
    }

    pub fn on_focus(mut self, callback: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_focus = Some(std::rc::Rc::new(callback));
        self
    }

    pub fn on_key_down(mut self, callback: impl Fn(&KeyDownEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_key = Some(std::rc::Rc::new(callback));
        self
    }
}

struct NativeInputBinding {
    input: Entity<gpui_kit::component::input::InputState>,
    model: String,
    props: Props,
    on_input: Option<TextInputCallback>,
    on_focus: Option<TextFocusCallback>,
    subscriptions: Vec<Subscription>,
}

impl RenderOnce for NativeInput {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        use gpui_kit::component::input::{Input as TextInput, InputState as TextInputState};
        let selectors = super::Dialog::native_focus_selectors(&self.id, "input", &self.focus_selectors);
        let props = self.props;
        let binding = window.use_keyed_state(self.id.clone(), cx, |window, cx| {
            let input = if let Some(input) = &self.input {
                input.update(cx, |input, cx| {
                    if input.value().as_str() != props.value_text() { input.set_value(props.value_text(), window, cx); }
                    input.set_placeholder(props.placeholder.clone(), window, cx);
                    input.set_masked(props.r#type == "password", window, cx);
                });
                input.clone()
            } else {
                cx.new(|cx| {
                    let mut input = TextInputState::new(window, cx).placeholder(props.placeholder.clone());
                    input.set_value(props.value_text(), window, cx);
                    input.set_masked(props.r#type == "password", window, cx);
                    input
                })
            };
            let subscriptions = vec![cx.subscribe_in(&input, window, |this: &mut NativeInputBinding, input, event, window, cx| {
                match event {
                    InputEvent::Change if !this.props.disabled && !this.props.readonly => {
                        if let Some(callback) = this.on_input.clone() { callback(input.read(cx).value().to_string(), window, cx); }
                    }
                    InputEvent::Focus => {
                        if let Some(callback) = this.on_focus.clone() { callback(true, window, cx); }
                    }
                    InputEvent::Blur => {
                        if let Some(callback) = this.on_focus.clone() { callback(false, window, cx); }
                    }
                    _ => {}
                }
                cx.notify();
            })];
            NativeInputBinding { input, model: props.value_text(), props: props.clone(),
                on_input: None, on_focus: None, subscriptions }
        });
        binding.update(cx, |binding, cx| {
            let value = props.value_text();
            let model_changed = binding.model != value;
            let placeholder_changed = binding.props.placeholder != props.placeholder;
            let masked_changed = binding.props.r#type != props.r#type;
            if model_changed || placeholder_changed || masked_changed {
                binding.input.update(cx, |input, cx| {
                    if model_changed && input.value().as_str() != value { input.set_value(value.clone(), window, cx); }
                    if placeholder_changed { input.set_placeholder(props.placeholder.clone(), window, cx); }
                    if masked_changed { input.set_masked(props.r#type == "password", window, cx); }
                });
            }
            binding.model = value;
            binding.props = props.clone();
            binding.on_input = self.on_input;
            binding.on_focus = self.on_focus;
        });
        let input = binding.read(cx).input.clone();
        let th = theme();
        let height = match props.size.as_str() { "xs" => 24., "sm" => 32., _ => 38. };
        let field = TextInput::new(&input).disabled(props.disabled).readonly(props.readonly)
            .appearance(false).bordered(false).w_full().h_full();
        let mut container = div().id(self.id).w_full().h(px(height)).rounded(px(6.)).text_color(th.text)
            .when(!props.embedded, |el| el.border_1().border_color(if props.error { th.danger } else { th.line_strong })
                .bg(if props.readonly { th.sunken } else { th.raised }).px(px(if props.size == "xs" { 8. } else { 12. })))
            .when(props.disabled, |el| el.opacity(0.5))
            .text_size(px(if props.size == "md" { 14. } else { 12. }))
            .child(field)
            .child(super::Dialog::NativeFocusRegistration::new("focus-registration", &input.read(cx).focus_handle(cx), !props.disabled).selectors(selectors));
        if let Some(callback) = self.on_key {
            container = container.capture_key_down(move |event, window, cx| callback(event, window, cx));
        }
        container
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[core::prelude::v1::test]
    fn exposes_defaults_and_value_text() {
        let props = Props::default();
        assert_eq!(props.size, "md");
        assert_eq!(props.r#type, "text");
        assert_eq!(props.value_text(), "");
        assert_eq!(Props { modelValue: json!(42), ..Props::default() }.value_text(), "42");
        assert_eq!(Props { modelValue: json!("hi"), ..Props::default() }.value_text(), "hi");
    }

    #[core::prelude::v1::test]
    fn input_events_respect_disabled_and_readonly() {
        let props = Props { modelValue: json!("old"), ..Props::default() };
        let mut seen = None;
        assert!(props.on_input("new", |value| seen = Some(value)));
        assert_eq!(seen.as_deref(), Some("new"));
        let readonly = Props { readonly: true, ..Props::default() };
        assert!(!readonly.on_input("new", |_| panic!("must not emit")));
        let mut state = InputState::default();
        readonly.select(&mut state);
        assert!(!state.selection_requested);
        props.select(&mut state);
        assert!(state.selection_requested);
        assert_eq!(props.class_attr(), "ui-input ui-input--md");
    }
}
