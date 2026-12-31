//! Port of `packages/app-ui/src/components/ui/MenuSearch.vue` (92 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;
use crate::packages::app_ui::src::composables::ime_composition::ImeCompositionState;

pub const TS_SOURCE: &str = "packages/app-ui/src/components/ui/MenuSearch.vue";
pub const TS_LINES: usize = 92;

pub const TS_FUNCTIONS: &[&str] = &["focus", "onKeydown"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub modelValue: String,
    pub placeholder: String,
    pub ariaLabel: String,
    pub divider: bool,
    pub activeDescendant: String,
    pub controls: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MenuSearchKeyOutcome {
    pub prevented: bool,
    pub navigate: Option<String>,
    pub escape: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MenuSearchState {
    pub focused: bool,
}

impl MenuSearchState {
    pub fn focus(&mut self) {
        self.focused = true;
    }
}

impl Props {
    pub fn classes(&self) -> String {
        if self.divider {
            "ui-menu-search ui-menu-search--divider".to_string()
        } else {
            "ui-menu-search".to_string()
        }
    }

    pub fn aria_label(&self) -> &str {
        if self.ariaLabel.is_empty() {
            &self.placeholder
        } else {
            &self.ariaLabel
        }
    }

    pub fn on_input(&self, value: impl Into<String>, emit: impl FnOnce(String)) {
        emit(value.into());
    }

    pub fn on_keydown(
        &self,
        key: &str,
        is_composing: bool,
        key_code: i32,
        now_ms: f64,
        ime: &mut ImeCompositionState,
    ) -> MenuSearchKeyOutcome {
        if ime.is_ime_key_event(is_composing, key_code, now_ms) {
            return MenuSearchKeyOutcome::default();
        }
        if key == "Escape" {
            return MenuSearchKeyOutcome { prevented: true, navigate: None, escape: true };
        }
        if key == "ArrowDown" || key == "ArrowUp" {
            return MenuSearchKeyOutcome {
                prevented: true,
                navigate: Some(key.to_string()),
                escape: false,
            };
        }
        MenuSearchKeyOutcome::default()
    }

    pub fn focus(&self, state: &mut MenuSearchState) -> bool {
        state.focus();
        true
    }

    #[track_caller]
    pub fn menu_search_el(&self) -> AnyElement {
        NativeMenuSearch::new(ElementId::CodeLocation(*std::panic::Location::caller()), self.clone()).into_any_element()
    }
}

#[derive(IntoElement)]
pub struct NativeMenuSearch {
    id: ElementId,
    props: Props,
    input: Option<Entity<gpui_kit::component::input::InputState>>,
    on_input: Option<super::Input::TextInputCallback>,
    on_navigate: Option<super::Input::TextInputCallback>,
    on_escape: Option<super::Button::ActionCallback>,
}

impl NativeMenuSearch {
    pub fn new(id: impl Into<ElementId>, props: Props) -> Self {
        Self { id: id.into(), props, input: None, on_input: None, on_navigate: None, on_escape: None }
    }
    pub fn state(mut self, input: &Entity<gpui_kit::component::input::InputState>) -> Self { self.input = Some(input.clone()); self }
    pub fn on_input(mut self, callback: impl Fn(String, &mut Window, &mut App) + 'static) -> Self { self.on_input = Some(std::rc::Rc::new(callback)); self }
    pub fn on_navigate(mut self, callback: impl Fn(String, &mut Window, &mut App) + 'static) -> Self { self.on_navigate = Some(std::rc::Rc::new(callback)); self }
    pub fn on_escape(mut self, callback: impl Fn(&mut Window, &mut App) + 'static) -> Self { self.on_escape = Some(std::rc::Rc::new(callback)); self }
}

impl RenderOnce for NativeMenuSearch {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let props = self.props;
        let input = self.input.unwrap_or_else(|| window.use_keyed_state(self.id.clone(), cx, |window, cx| {
            let mut input = gpui_kit::component::input::InputState::new(window, cx).placeholder(props.placeholder.clone());
            input.set_value(props.modelValue.clone(), window, cx);
            input
        }));
        let composing = input.clone();
        let navigate = self.on_navigate;
        let escape = self.on_escape;
        let change = self.on_input;
        let field = super::Input::NativeInput::new("query", super::Input::Props {
            modelValue: Value::String(props.modelValue.clone()), placeholder: props.placeholder.clone(), embedded: true,
            size: "sm".into(), ..Default::default()
        }).state(&input)
            .on_input(move |value, window, cx| { if let Some(callback) = &change { callback(value, window, cx); } })
            .on_key_down(move |event, window, cx| {
                if composing.read(cx).is_composing() { return; }
                match event.keystroke.key.as_str() {
                    "escape" => { if let Some(callback) = &escape { callback(window, cx); } }
                    "down" | "up" => {
                        if let Some(callback) = &navigate { callback(if event.keystroke.key == "down" { "ArrowDown".into() } else { "ArrowUp".into() }, window, cx); }
                    }
                    _ => return,
                }
                window.prevent_default(); cx.stop_propagation();
            });
        let th = theme();
        div().id(self.id).flex().items_center().gap(px(6.)).px(px(8.)).py(px(4.))
            .aria_label(props.aria_label().to_string())
            .when(props.divider, |el| el.border_b_1().border_color(th.line))
            .children(super::Icon::native_icon("search", 14., th.muted))
            .child(div().flex_1().min_w_0().child(field))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn handles_escape_and_arrow_navigation() {
        let props = Props { placeholder: "Search".into(), ..Props::default() };
        let mut ime = ImeCompositionState::new();
        let escape = props.on_keydown("Escape", false, 27, 1000.0, &mut ime);
        assert!(escape.prevented && escape.escape);
        assert_eq!(escape.navigate, None);
        let down = props.on_keydown("ArrowDown", false, 40, 1000.0, &mut ime);
        assert!(down.prevented);
        assert_eq!(down.navigate.as_deref(), Some("ArrowDown"));
        let other = props.on_keydown("a", false, 65, 1000.0, &mut ime);
        assert!(!other.prevented && !other.escape && other.navigate.is_none());
    }

    #[core::prelude::v1::test]
    fn ignores_ime_keys_and_exposes_focus_and_aria() {
        let props = Props { ariaLabel: String::new(), placeholder: "Find".into(), divider: true, ..Props::default() };
        let mut ime = ImeCompositionState::new();
        ime.on_composition_start();
        let outcome = props.on_keydown("Escape", false, 27, 1000.0, &mut ime);
        assert_eq!(outcome, MenuSearchKeyOutcome::default());
        assert_eq!(props.aria_label(), "Find");
        assert_eq!(props.classes(), "ui-menu-search ui-menu-search--divider");
        let mut state = MenuSearchState::default();
        assert!(props.focus(&mut state));
        assert!(state.focused);
        let mut text = None;
        props.on_input("query", |value| text = Some(value));
        assert_eq!(text.as_deref(), Some("query"));
    }
}
