//! Port of `packages/app-ui/src/components/ui/Textarea.vue` (95 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-ui/src/components/ui/Textarea.vue";
pub const TS_LINES: usize = 95;

pub const TS_FUNCTIONS: &[&str] = &["onInput", "resizeToContent"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, PartialEq)]
pub struct Props {
    pub modelValue: String,
    pub rows: f64,
    pub autosize: bool,
    pub size: String,
    pub placeholder: String,
    pub disabled: bool,
    pub readonly: bool,
    pub error: bool,
    pub resize: bool,
}

impl Default for Props {
    fn default() -> Self {
        Self {
            modelValue: String::new(),
            rows: 3.0,
            autosize: false,
            size: "md".to_string(),
            placeholder: String::new(),
            disabled: false,
            readonly: false,
            error: false,
            resize: true,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TextareaMeasurements {
    pub scroll_height: f64,
    pub offset_height: f64,
    pub client_height: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TextareaState {
    pub height: Option<String>,
    pub attached: bool,
    pub previous_width: f64,
    pub resize_observer_attached: bool,
    pub resize_requests: u32,
}

impl TextareaState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn resize_to_content(&mut self, props: &Props, measurements: Option<TextareaMeasurements>) -> Option<String> {
        self.resize_requests += 1;
        if !props.autosize {
            return None;
        }
        let Some(measurements) = measurements else {
            return None;
        };
        let height = measurements.scroll_height + measurements.offset_height - measurements.client_height;
        let style = format!("{height}px");
        self.height = Some(style.clone());
        Some(style)
    }

    pub fn on_input(&mut self, value: impl Into<String>, props: &Props, measurements: Option<TextareaMeasurements>, emit: impl FnOnce(String)) -> Option<String> {
        emit(value.into());
        if props.autosize {
            self.resize_to_content(props, measurements)
        } else {
            None
        }
    }

    pub fn mount(&mut self, has_element: bool, measurements: Option<TextareaMeasurements>, props: &Props) {
        self.attached = has_element;
        if !has_element {
            return;
        }
        self.resize_observer_attached = true;
        self.resize_to_content(props, measurements.clone());
        self.resize_to_content(props, measurements);
    }

    pub fn on_resize_entry(&mut self, width: f64, props: &Props, measurements: Option<TextareaMeasurements>) -> Option<String> {
        if width == self.previous_width {
            return None;
        }
        self.previous_width = width;
        self.resize_to_content(props, measurements)
    }

    pub fn unmount(&mut self) {
        self.resize_observer_attached = false;
        self.attached = false;
    }
}

impl Props {
    pub fn classes(&self) -> Vec<String> {
        let mut classes = vec!["ui-textarea".to_string(), format!("ui-textarea--{}", self.size)];
        if self.error {
            classes.push("has-error".to_string());
        }
        if !self.resize || self.autosize {
            classes.push("no-resize".to_string());
        }
        if self.autosize {
            classes.push("is-autosize".to_string());
        }
        classes
    }

    pub fn class_attr(&self) -> String {
        self.classes().join(" ")
    }

    pub fn on_input_event(
        &self,
        value: impl Into<String>,
        state: &mut TextareaState,
        measurements: Option<TextareaMeasurements>,
        emit: impl FnOnce(String),
    ) -> Option<String> {
        if self.disabled || self.readonly {
            return None;
        }
        state.on_input(value, self, measurements, emit)
    }

    #[track_caller]
    pub fn textarea_el(&self) -> AnyElement {
        NativeTextarea::new(ElementId::CodeLocation(*std::panic::Location::caller()), self.clone()).into_any_element()
    }
}

#[derive(IntoElement)]
pub struct NativeTextarea {
    id: ElementId,
    props: Props,
    input: Option<Entity<gpui_kit::component::input::TextareaState>>,
    on_input: Option<super::Input::TextInputCallback>,
    on_focus: Option<super::Input::TextFocusCallback>,
    on_key: Option<super::Input::TextKeyCallback>,
    focus_selectors: Vec<String>,
}

impl NativeTextarea {
    pub fn focus_selector(mut self, selector: impl Into<String>) -> Self { self.focus_selectors.push(selector.into()); self }
    pub fn new(id: impl Into<ElementId>, props: Props) -> Self {
        Self { id: id.into(), props, input: None, on_input: None, on_focus: None, on_key: None, focus_selectors: Vec::new() }
    }

    pub fn state(mut self, input: &Entity<gpui_kit::component::input::TextareaState>) -> Self {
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

struct NativeTextareaBinding {
    input: Entity<gpui_kit::component::input::TextareaState>,
    props: Props,
    model: String,
    measured_rows: usize,
    manual_height: Option<f32>,
    resize_start: Option<(Pixels, f32)>,
    on_input: Option<super::Input::TextInputCallback>,
    on_focus: Option<super::Input::TextFocusCallback>,
    subscriptions: Vec<Subscription>,
}

impl NativeTextareaBinding {
    fn height(&self) -> f32 {
        let minimum = if self.props.size == "sm" { 64. } else { 84. };
        if !self.props.autosize {
            if let Some(height) = self.manual_height { return height.max(minimum); }
        }
        let requested = if self.props.rows.is_finite() { self.props.rows.max(1.) as usize } else { 3 };
        let rows = if self.props.autosize { requested.max(self.measured_rows) } else { requested };
        minimum.max(rows as f32 * if self.props.size == "sm" { 20. } else { 22. } + 20.)
    }
}

impl RenderOnce for NativeTextarea {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        use gpui_kit::component::input::{Textarea as TextControl, TextareaState as TextState};
        let selectors = super::Dialog::native_focus_selectors(&self.id, "textarea", &self.focus_selectors);
        let props = self.props;
        let binding = window.use_keyed_state(self.id.clone(), cx, |window, cx| {
            let input = if let Some(input) = &self.input {
                input.update(cx, |input, cx| {
                    if input.value().as_str() != props.modelValue { input.set_value(props.modelValue.clone(), window, cx); }
                    input.set_placeholder(props.placeholder.clone(), window, cx);
                });
                input.clone()
            } else {
                cx.new(|cx| {
                    let mut input = TextState::new(window, cx).placeholder(props.placeholder.clone()).auto_grow(1, usize::MAX);
                    input.set_value(props.modelValue.clone(), window, cx);
                    input
                })
            };
            let subscriptions = vec![cx.subscribe_in(&input, window, |this: &mut NativeTextareaBinding, input, event, window, cx| {
                match event {
                    InputEvent::Change if !this.props.disabled && !this.props.readonly => {
                        if let Some(callback) = this.on_input.clone() { callback(input.read(cx).value().to_string(), window, cx); }
                    }
                    InputEvent::Focus => { if let Some(callback) = this.on_focus.clone() { callback(true, window, cx); } }
                    InputEvent::Blur => { if let Some(callback) = this.on_focus.clone() { callback(false, window, cx); } }
                    _ => {}
                }
                cx.notify();
            })];
            NativeTextareaBinding { input, props: props.clone(), model: props.modelValue.clone(),
                measured_rows: 1, manual_height: None, resize_start: None, on_input: None, on_focus: None, subscriptions }
        });
        binding.update(cx, |this, cx| {
            let model_changed = this.model != props.modelValue;
            let placeholder_changed = this.props.placeholder != props.placeholder;
            if model_changed || placeholder_changed {
                this.input.update(cx, |input, cx| {
                    if model_changed && input.value().as_str() != props.modelValue { input.set_value(props.modelValue.clone(), window, cx); }
                    if placeholder_changed { input.set_placeholder(props.placeholder.clone(), window, cx); }
                });
            }
            this.model = props.modelValue.clone();
            this.props = props.clone();
            this.on_input = self.on_input;
            this.on_focus = self.on_focus;
            if props.autosize || !props.resize { this.resize_start = None; }
        });
        let native = binding.read(cx);
        let input = native.input.clone();
        let height = native.height();
        let measure = binding.downgrade();
        let moving = binding.downgrade();
        let ending = binding.downgrade();
        let th = theme();
        let mut root = div().id(self.id).relative().w_full().h(px(height)).min_w_0().overflow_hidden()
            .border_1().border_color(if props.error { th.danger } else { th.line_strong }).rounded(px(6.))
            .bg(if props.readonly { th.sunken } else { th.raised }).text_color(th.text)
            .text_size(px(if props.size == "sm" { 12. } else { 14. })).line_height(px(if props.size == "sm" { 20. } else { 22. }))
            .px(px(if props.size == "sm" { 8. } else { 12. })).py(px(10.))
            .when(props.disabled, |el| el.opacity(0.5))
            .child(TextControl::new(&input).disabled(props.disabled).readonly(props.readonly)
                .appearance(false).bordered(false).size_full().min_h_0())
            .child(super::Dialog::NativeFocusRegistration::new("focus-registration", &input.read(cx).focus_handle(cx), !props.disabled).selectors(selectors))
            .child(canvas(move |_, _, cx| {
                let _ = measure.update(cx, |this, cx| {
                    let rows = this.input.read(cx).display_map().wrap_row_count() as usize;
                    if this.measured_rows != rows { this.measured_rows = rows; cx.notify(); }
                });
            }, move |_, (), window, _| {
                let moving = moving.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                    if phase != DispatchPhase::Capture { return; }
                    let _ = moving.update(cx, |this, cx| {
                        let Some((start_y, start_height)) = this.resize_start else { return; };
                        if event.pressed_button != Some(MouseButton::Left) { this.resize_start = None; return; }
                        this.manual_height = Some((start_height + f32::from(event.position.y - start_y)).max(64.));
                        cx.notify();
                        cx.stop_propagation();
                    });
                });
                let ending = ending.clone();
                window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
                        let _ = ending.update(cx, |this, _| { this.resize_start = None; });
                    }
                });
            }).absolute().size_0());
        if props.resize && !props.autosize && !props.disabled {
            let resizing = binding.downgrade();
            root = root.child(div().id("resize").absolute().bottom_0().right_0().size(px(12.)).cursor_pointer()
                .text_size(px(10.)).text_color(th.faint).child("◢")
                .on_mouse_down(MouseButton::Left, move |event, window, cx| {
                    window.prevent_default();
                    cx.stop_propagation();
                    let _ = resizing.update(cx, |this, _| { this.resize_start = Some((event.position.y, this.height())); });
                }));
        }
        if let Some(callback) = self.on_key {
            root = root.capture_key_down(move |event, window, cx| callback(event, window, cx));
        }
        root
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn classes_reflect_error_autosize_and_resize_flags() {
        let props = Props {
            error: true,
            autosize: true,
            resize: false,
            size: "sm".into(),
            ..Props::default()
        };
        assert_eq!(
            props.classes(),
            vec!["ui-textarea", "ui-textarea--sm", "has-error", "no-resize", "is-autosize"]
        );
        let props = Props::default();
        assert_eq!(props.class_attr(), "ui-textarea ui-textarea--md");
    }

    #[core::prelude::v1::test]
    fn resizes_autosize_from_scroll_and_offsets() {
        let props = Props { autosize: true, ..Props::default() };
        let measurements = TextareaMeasurements { scroll_height: 80.0, offset_height: 40.0, client_height: 30.0 };
        let mut state = TextareaState::new();
        let height = state.resize_to_content(&props, Some(measurements.clone()));
        assert_eq!(height.as_deref(), Some("90px"));
        assert_eq!(state.height.as_deref(), Some("90px"));
        let mut state = TextareaState::new();
        assert!(state.resize_to_content(&Props::default(), Some(measurements.clone())).is_none());
        assert!(state.resize_to_content(&props, None).is_none());
    }

    #[core::prelude::v1::test]
    fn emits_input_and_tracks_resize_observer_width() {
        let props = Props { autosize: true, modelValue: "old".into(), ..Props::default() };
        let measurements = TextareaMeasurements { scroll_height: 50.0, offset_height: 0.0, client_height: 20.0 };
        let mut state = TextareaState::new();
        let mut emitted = None;
        let height = props.on_input_event("new", &mut state, Some(measurements.clone()), |value| emitted = Some(value));
        assert_eq!(emitted.as_deref(), Some("new"));
        assert_eq!(height.as_deref(), Some("30px"));
        state.mount(true, Some(measurements.clone()), &props);
        assert_eq!(state.previous_width, 0.0);
        assert_eq!(state.on_resize_entry(0.0, &props, Some(measurements.clone())), None);
        assert_eq!(state.on_resize_entry(120.0, &props, Some(measurements)).as_deref(), Some("30px"));
        assert_eq!(state.previous_width, 120.0);
        state.unmount();
        assert!(!state.resize_observer_attached);
    }

    #[core::prelude::v1::test]
    fn disabled_input_is_ignored() {
        let props = Props { disabled: true, ..Props::default() };
        let mut state = TextareaState::new();
        assert!(props.on_input_event("new", &mut state, None, |_| panic!("disabled must not emit")).is_none());
        let readonly = Props { readonly: true, ..Props::default() };
        assert!(readonly.on_input_event("new", &mut state, None, |_| panic!("readonly must not emit")).is_none());
    }
}
