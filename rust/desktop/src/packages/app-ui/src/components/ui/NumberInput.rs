//! Port of `packages/app-ui/src/components/ui/NumberInput.vue` (226 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;
use crate::packages::app_i18n::src::i18n::{t, Locale};

pub const TS_SOURCE: &str = "packages/app-ui/src/components/ui/NumberInput.vue";
pub const TS_LINES: usize = 226;

pub const TS_FUNCTIONS: &[&str] = &[
    "format",
    "clamp",
    "set",
    "stepBy",
    "commit",
    "onInput",
    "onBlur",
    "onKeydown",
    "focus",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, PartialEq)]
pub struct Props {
    pub modelValue: Value,
    pub min: f64,
    pub max: f64,
    pub step: f64,
    pub size: String,
    pub placeholder: f64,
    pub disabled: bool,
    pub ariaLabel: String,
}

impl Default for Props {
    fn default() -> Self {
        Self {
            modelValue: Value::Null,
            min: f64::NEG_INFINITY,
            max: f64::INFINITY,
            step: 1.0,
            size: "sm".to_string(),
            placeholder: f64::NAN,
            disabled: false,
            ariaLabel: String::new(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NumberInputKeyOutcome {
    pub prevented: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct NumberInputState {
    pub current: Option<f64>,
    pub text: String,
    pub editing: bool,
}

impl NumberInputState {
    fn format(value: Option<f64>) -> String {
        format_number(value)
    }

    fn clamp(value: f64, min: f64, max: f64) -> f64 {
        clamp_number(value, min, max)
    }

    pub fn new(props: &Props) -> Self {
        let current = props.model_value();
        Self { current, text: format_number(current), editing: false }
    }

    pub fn watch_model(&mut self, props: &Props) {
        self.current = props.model_value();
        if !self.editing {
            self.text = format_number(self.current);
        }
    }

    pub fn effective(&self, props: &Props) -> Option<f64> {
        self.current.or_else(|| props.placeholder_value())
    }

    pub fn at_min(&self, props: &Props) -> bool {
        self.effective(props).is_some_and(|value| value <= props.min)
    }

    pub fn at_max(&self, props: &Props) -> bool {
        self.effective(props).is_some_and(|value| value >= props.max)
    }

    pub fn set(&mut self, value: Option<f64>, emit: impl FnOnce(Option<f64>)) -> bool {
        self.text = format_number(value);
        if value == self.current {
            return false;
        }
        self.current = value;
        emit(value);
        true
    }

    pub fn step_by(&mut self, direction: i32, props: &Props, emit: impl FnOnce(Option<f64>)) -> bool {
        if props.disabled {
            return false;
        }
        let delta = if direction >= 0 { 1.0 } else { -1.0 };
        let base = self.effective(props).unwrap_or(if delta > 0.0 { props.min } else { props.max });
        let next = if base.is_finite() {
            clamp_number(base + delta * props.step, props.min, props.max)
        } else {
            0.0
        };
        let next = if next.is_finite() { next } else { 0.0 };
        self.set(Some(clamp_number(next, props.min, props.max)), emit)
    }

    pub fn commit(&mut self, props: &Props, emit: impl FnOnce(Option<f64>)) -> bool {
        let raw = self.text.trim();
        if raw.is_empty() {
            return self.set(None, emit);
        }
        let parsed = raw.parse::<f64>().unwrap_or(f64::NAN);
        if !parsed.is_finite() {
            self.text = format_number(self.current);
            return false;
        }
        self.set(Some(clamp_number(parsed, props.min, props.max)), emit)
    }

    pub fn on_input(&mut self, value: impl Into<String>) {
        self.editing = true;
        self.text = value.into();
    }

    pub fn on_blur(&mut self, props: &Props, emit: impl FnOnce(Option<f64>)) -> bool {
        self.editing = false;
        self.commit(props, emit)
    }

    pub fn on_keydown(
        &mut self,
        key: &str,
        is_composing: bool,
        props: &Props,
        mut emit: impl FnMut(Option<f64>),
    ) -> NumberInputKeyOutcome {
        if is_composing {
            return NumberInputKeyOutcome::default();
        }
        if key == "Enter" {
            self.editing = false;
            let _ = self.commit(props, &mut emit);
            return NumberInputKeyOutcome { prevented: true };
        }
        if key == "ArrowUp" || key == "ArrowDown" {
            if self.editing {
                self.editing = false;
                let _ = self.commit(props, &mut emit);
            }
            let _ = self.step_by(if key == "ArrowUp" { 1 } else { -1 }, props, &mut emit);
            return NumberInputKeyOutcome { prevented: true };
        }
        if key == "Escape" && self.editing {
            self.editing = false;
            self.text = format_number(self.current);
            return NumberInputKeyOutcome { prevented: true };
        }
        NumberInputKeyOutcome::default()
    }

    pub fn focus(&self) -> bool {
        true
    }
}

pub fn format_number(value: Option<f64>) -> String {
    match value {
        None => String::new(),
        Some(number) if number.is_nan() => "NaN".to_string(),
        Some(number) if number == f64::INFINITY => "Infinity".to_string(),
        Some(number) if number == f64::NEG_INFINITY => "-Infinity".to_string(),
        Some(number) if number.fract() == 0.0 && number.abs() < 1.0e21 => {
            format!("{}", number as i64)
        }
        Some(number) => format!("{number}"),
    }
}

pub fn clamp_number(value: f64, min: f64, max: f64) -> f64 {
    value.min(max).max(min)
}

impl Props {
    pub fn model_value(&self) -> Option<f64> {
        match &self.modelValue {
            Value::Number(number) => number.as_f64(),
            Value::String(text) => text.parse::<f64>().ok().filter(|value| value.is_finite()),
            _ => None,
        }
    }

    pub fn placeholder_value(&self) -> Option<f64> {
        if self.placeholder.is_nan() {
            None
        } else {
            Some(self.placeholder)
        }
    }

    pub fn classes(&self) -> Vec<String> {
        let mut classes = vec!["ui-number-input".to_string(), format!("ui-number-input--{}", self.size)];
        if self.disabled {
            classes.push("is-disabled".to_string());
        }
        classes
    }

    pub fn class_attr(&self) -> String {
        self.classes().join(" ")
    }

    pub fn decrease_label(&self, locale: Locale) -> &'static str {
        t(locale, "common.decrease")
    }

    pub fn increase_label(&self, locale: Locale) -> &'static str {
        t(locale, "common.increase")
    }

    pub fn attributes(&self, state: &NumberInputState, locale: Locale) -> NumberInputAttributes {
        let effective = state.effective(self);
        NumberInputAttributes {
            role: "spinbutton",
            value: state.text.clone(),
            placeholder: self.placeholder_value().map(|value| format_number(Some(value))),
            disabled: self.disabled,
            aria_label: self.ariaLabel.clone(),
            aria_valuenow: effective,
            aria_valuemin: self.min.is_finite().then_some(self.min),
            aria_valuemax: self.max.is_finite().then_some(self.max),
            decrease_disabled: self.disabled || state.at_min(self),
            increase_disabled: self.disabled || state.at_max(self),
            decrease_label: self.decrease_label(locale).to_string(),
            increase_label: self.increase_label(locale).to_string(),
        }
    }

    #[track_caller]
    pub fn number_input_el(&self, state: &NumberInputState) -> AnyElement {
        NativeNumberInput::new(ElementId::CodeLocation(*std::panic::Location::caller()), self.clone()).into_any_element()
    }
}

#[derive(IntoElement)]
pub struct NativeNumberInput {
    id: ElementId,
    props: Props,
    on_change: Option<std::rc::Rc<dyn Fn(Option<f64>, &mut Window, &mut App)>>,
}

impl NativeNumberInput {
    pub fn new(id: impl Into<ElementId>, props: Props) -> Self { Self { id: id.into(), props, on_change: None } }
    pub fn on_change(mut self, callback: impl Fn(Option<f64>, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(std::rc::Rc::new(callback)); self
    }
}

struct NativeNumberBinding {
    state: NumberInputState,
    props: Props,
    model: Option<f64>,
    on_change: Option<std::rc::Rc<dyn Fn(Option<f64>, &mut Window, &mut App)>>,
}

impl NativeNumberBinding {
    fn commit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut emitted = None;
        self.state.on_blur(&self.props, |value| emitted = Some(value));
        if let Some(value) = emitted { if let Some(callback) = &self.on_change { callback(value, window, cx); } }
        cx.notify();
    }
    fn step(&mut self, delta: i32, window: &mut Window, cx: &mut Context<Self>) {
        if self.props.disabled { return; }
        if self.state.editing { self.commit(window, cx); }
        let mut emitted = None;
        self.state.step_by(delta, &self.props, |value| emitted = Some(value));
        if let Some(value) = emitted { if let Some(callback) = &self.on_change { callback(value, window, cx); } }
        cx.notify();
    }
}

impl RenderOnce for NativeNumberInput {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let props = self.props;
        let binding = window.use_keyed_state(self.id.clone(), cx, |_, _| NativeNumberBinding {
            state: NumberInputState::new(&props), props: props.clone(), model: props.model_value(), on_change: None,
        });
        binding.update(cx, |this, _| {
            if this.model != props.model_value() { this.state.watch_model(&props); this.model = props.model_value(); }
            this.props = props.clone(); this.on_change = self.on_change;
        });
        let native = binding.read(cx);
        let text = native.state.text.clone();
        let down_disabled = props.disabled || native.state.at_min(&props);
        let up_disabled = props.disabled || native.state.at_max(&props);
        let changed = binding.downgrade();
        let blurred = binding.downgrade();
        let keyboard = binding.downgrade();
        let down = binding.downgrade();
        let up = binding.downgrade();
        let input = window.use_keyed_state(("number-input-editor", binding.entity_id()), cx, |window, cx| {
            gpui_kit::component::input::InputState::new(window, cx)
        });
        let composing = input.clone();
        let th = theme();
        let locale = crate::apps::desktop::src::main::app::ui_state::initial_locale();
        let field = super::Input::NativeInput::new("value", super::Input::Props {
            modelValue: Value::String(text), placeholder: props.placeholder_value().map(|value| format_number(Some(value))).unwrap_or_default(),
            disabled: props.disabled, embedded: true, size: props.size.clone(), ..Default::default()
        }).state(&input)
            .on_input(move |value, _, cx| { let _ = changed.update(cx, |this, cx| { this.state.on_input(value); cx.notify(); }); })
            .on_focus(move |focused, window, cx| { if !focused { let _ = blurred.update(cx, |this, cx| this.commit(window, cx)); } })
            .on_key_down(move |event, window, cx| {
                if composing.read(cx).is_composing() { return; }
                let key = match event.keystroke.key.as_str() { "enter" => "Enter", "up" => "ArrowUp", "down" => "ArrowDown", "escape" => "Escape", _ => return };
                let _ = keyboard.update(cx, |this, cx| {
                    if this.props.disabled { return; }
                    let mut values = Vec::new();
                    let result = this.state.on_keydown(key, false, &this.props, |value| values.push(value));
                    if let Some(callback) = &this.on_change { for value in values { callback(value, window, cx); } }
                    if result.prevented { window.prevent_default(); cx.stop_propagation(); cx.notify(); }
                });
            });
        let button_props = |disabled| super::Button::Props { variant: "ghost".into(), size: "xs".into(), disabled, ..Default::default() };
        div().id(self.id).role(Role::SpinButton).aria_label(props.ariaLabel.clone()).relative().flex().items_center().gap(px(2.))
            .h(px(if props.size == "md" { 38. } else { 32. })).rounded(px(6.)).border_1().border_color(th.line_strong).bg(th.raised).px(px(4.))
            .when(props.disabled, |el| el.opacity(0.5))
            .child(super::Button::NativeButton::new("decrease", button_props(down_disabled),
                super::Icon::native_icon("minus", 12., th.muted).unwrap_or_else(|| div().into_any_element()))
                .label(props.decrease_label(locale)).on_click(move |window, cx| { let _ = down.update(cx, |this, cx| this.step(-1, window, cx)); }))
            .child(div().flex_1().min_w_0().child(field))
            .child(super::Button::NativeButton::new("increase", button_props(up_disabled),
                super::Icon::native_icon("plus", 12., th.muted).unwrap_or_else(|| div().into_any_element()))
                .label(props.increase_label(locale)).on_click(move |window, cx| { let _ = up.update(cx, |this, cx| this.step(1, window, cx)); }))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct NumberInputAttributes {
    pub role: &'static str,
    pub value: String,
    pub placeholder: Option<String>,
    pub disabled: bool,
    pub aria_label: String,
    pub aria_valuenow: Option<f64>,
    pub aria_valuemin: Option<f64>,
    pub aria_valuemax: Option<f64>,
    pub decrease_disabled: bool,
    pub increase_disabled: bool,
    pub decrease_label: String,
    pub increase_label: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn props() -> Props {
        Props { modelValue: json!(5), min: 0.0, max: 10.0, step: 1.0, ..Props::default() }
    }

    #[core::prelude::v1::test]
    fn formats_numbers_and_clamps() {
        assert_eq!(format_number(None), "");
        assert_eq!(format_number(Some(5.0)), "5");
        assert_eq!(format_number(Some(5.5)), "5.5");
        assert_eq!(format_number(Some(f64::NAN)), "NaN");
        assert_eq!(format_number(Some(f64::INFINITY)), "Infinity");
        assert_eq!(clamp_number(12.0, 0.0, 10.0), 10.0);
        assert_eq!(clamp_number(-2.0, 0.0, 10.0), 0.0);
    }

    #[core::prelude::v1::test]
    fn watch_model_skips_overwrite_while_editing() {
        let props = props();
        let mut state = NumberInputState::new(&props);
        assert_eq!(state.text, "5");
        assert_eq!(state.current, Some(5.0));
        state.on_input("7");
        assert!(state.editing);
        let updated = Props { modelValue: json!(8), ..props.clone() };
        state.watch_model(&updated);
        assert_eq!(state.current, Some(8.0));
        assert_eq!(state.text, "7");
        state.on_blur(&updated, |_| {});
        assert!(!state.editing);
        assert_eq!(state.text, "7");
        assert_eq!(state.current, Some(7.0));
    }

    #[core::prelude::v1::test]
    fn steps_and_commits_with_bounds() {
        let props = props();
        let mut state = NumberInputState::new(&props);
        let mut emitted = Vec::new();
        assert!(state.step_by(1, &props, |value| emitted.push(value)));
        assert_eq!(state.current, Some(6.0));
        state.on_input("99");
        assert!(state.on_blur(&props, |value| emitted.push(value)));
        assert_eq!(state.current, Some(10.0));
        assert!(!state.step_by(1, &props, |value| emitted.push(value)));
        state.on_input("bad");
        assert!(!state.commit(&props, |value| emitted.push(value)));
        assert_eq!(state.text, "10");
        state.on_input("");
        assert!(state.commit(&props, |value| emitted.push(value)));
        assert_eq!(state.current, None);
        assert_eq!(emitted, vec![Some(6.0), Some(10.0), None]);
    }

    #[core::prelude::v1::test]
    fn keyboard_commit_step_and_escape_cancel() {
        let props = Props { placeholder: 3.0, ..Props::default() };
        let mut state = NumberInputState::new(&props);
        assert_eq!(state.effective(&props), Some(3.0));
        assert!(state.on_keydown("ArrowUp", false, &props, |_| {}).prevented);
        assert_eq!(state.current, Some(4.0));
        state.on_input("8");
        assert!(state.on_keydown("Escape", false, &props, |_| {}).prevented);
        assert_eq!(state.text, "4");
        assert!(!state.editing);
        assert_eq!(state.on_keydown("a", false, &props, |_| {}), NumberInputKeyOutcome::default());
        assert_eq!(state.on_keydown("Enter", true, &props, |_| {}), NumberInputKeyOutcome::default());
        state.on_input("9");
        let mut committed = None;
        assert!(state.on_keydown("Enter", false, &props, |value| committed = Some(value)).prevented);
        assert_eq!(committed, Some(Some(9.0)));
        assert_eq!(state.current, Some(9.0));
    }

    #[core::prelude::v1::test]
    fn attributes_disable_stepping_at_limits() {
        let props = Props { modelValue: json!(10), min: 0.0, max: 10.0, ..Props::default() };
        let state = NumberInputState::new(&props);
        let attrs = props.attributes(&state, Locale::En);
        assert_eq!(attrs.role, "spinbutton");
        assert_eq!(attrs.aria_valuenow, Some(10.0));
        assert_eq!(attrs.aria_valuemax, Some(10.0));
        assert!(attrs.increase_disabled);
        assert!(!attrs.decrease_disabled);
        assert_eq!(attrs.decrease_label, "Decrease");
        let disabled = Props { disabled: true, ..props };
        let attrs = disabled.attributes(&state, Locale::En);
        assert!(attrs.decrease_disabled && attrs.increase_disabled);
        assert_eq!(disabled.class_attr(), "ui-number-input ui-number-input--sm is-disabled");
    }
}
