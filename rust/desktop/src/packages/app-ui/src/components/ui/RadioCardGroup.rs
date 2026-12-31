//! Port of `packages/app-ui/src/components/ui/RadioCardGroup.vue` (183 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-ui/src/components/ui/RadioCardGroup.vue";
pub const TS_LINES: usize = 183;

pub const TS_FUNCTIONS: &[&str] = &["tabIndexOf", "select", "onCardClick", "onKeydown"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RadioCardOption {
    pub value: String,
    pub label: String,
    pub description: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub modelValue: String,
    pub options: Value,
    pub ariaLabel: String,
    pub disabled: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KeyboardOutcome {
    pub prevented: bool,
    pub selected: Option<String>,
    pub focus_index: Option<usize>,
}

pub fn radio_options_from_value(value: &Value) -> Vec<RadioCardOption> {
    value
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    let value = item.get("value").and_then(Value::as_str)?;
                    Some(RadioCardOption {
                        value: value.to_string(),
                        label: item
                            .get("label")
                            .and_then(Value::as_str)
                            .unwrap_or(value)
                            .to_string(),
                        description: item
                            .get("description")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string(),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

impl Props {
    pub fn options_list(&self) -> Vec<RadioCardOption> {
        radio_options_from_value(&self.options)
    }

    pub fn classes(&self) -> String {
        if self.disabled {
            "ui-radio-cards is-disabled".to_string()
        } else {
            "ui-radio-cards".to_string()
        }
    }

    pub fn card_classes(&self, option: &RadioCardOption) -> String {
        if option.value == self.modelValue {
            "ui-radio-card is-on".to_string()
        } else {
            "ui-radio-card".to_string()
        }
    }

    pub fn tab_index_of(&self, value: &str, index: usize) -> i32 {
        let options = self.options_list();
        let has_selection = options.iter().any(|option| option.value == self.modelValue);
        if has_selection {
            if value == self.modelValue { 0 } else { -1 }
        } else if index == 0 {
            0
        } else {
            -1
        }
    }

    pub fn select(&self, value: &str, emit: impl FnOnce(String)) -> bool {
        if self.disabled || value == self.modelValue {
            return false;
        }
        emit(value.to_string());
        true
    }

    pub fn on_card_click(&self, clicked_detail: bool, value: &str, emit: impl FnOnce(String)) -> bool {
        if clicked_detail {
            return false;
        }
        self.select(value, emit)
    }

    pub fn on_keydown(&self, key: &str, index: usize) -> KeyboardOutcome {
        let options = self.options_list();
        let count = options.len();
        if count == 0 {
            return KeyboardOutcome::default();
        }
        let next = match key {
            "ArrowDown" | "ArrowRight" => Some((index + 1) % count),
            "ArrowUp" | "ArrowLeft" => Some((index + count - 1) % count),
            "Home" => Some(0),
            "End" => Some(count - 1),
            _ => None,
        };
        let Some(next_index) = next else {
            return KeyboardOutcome::default();
        };
        let option = &options[next_index];
        KeyboardOutcome {
            prevented: true,
            selected: (!self.disabled && option.value != self.modelValue).then(|| option.value.clone()),
            focus_index: Some(next_index),
        }
    }

    #[track_caller]
    pub fn radio_card_group_el(&self, content: impl IntoElement) -> AnyElement {
        NativeRadioCardGroup::new(ElementId::CodeLocation(*std::panic::Location::caller()), self.clone())
            .content(content).into_any_element()
    }
}

#[derive(IntoElement)]
pub struct NativeRadioCardGroup {
    id: ElementId,
    props: Props,
    content: Option<AnyElement>,
    details: std::collections::BTreeMap<String, AnyElement>,
    addons: std::collections::BTreeMap<String, AnyElement>,
    on_change: Option<super::Input::TextInputCallback>,
}

impl NativeRadioCardGroup {
    pub fn new(id: impl Into<ElementId>, props: Props) -> Self {
        Self { id: id.into(), props, content: None, details: Default::default(), addons: Default::default(), on_change: None }
    }
    pub fn content(mut self, content: impl IntoElement) -> Self { self.content = Some(content.into_any_element()); self }
    pub fn detail(mut self, value: impl Into<String>, content: impl IntoElement) -> Self {
        self.details.insert(value.into(), content.into_any_element()); self
    }
    pub fn description_addon(mut self, value: impl Into<String>, content: impl IntoElement) -> Self {
        self.addons.insert(value.into(), content.into_any_element()); self
    }
    pub fn on_change(mut self, callback: impl Fn(String, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(std::rc::Rc::new(callback)); self
    }
}

impl RenderOnce for NativeRadioCardGroup {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let props = self.props;
        let options = props.options_list();
        let state = window.use_keyed_state(self.id.clone(), cx, |_, _| super::SegmentedControl::NativeChoiceState {
            model: props.modelValue.clone(), value: props.modelValue.clone(), focus: Default::default(),
        });
        state.update(cx, |this, cx| {
            if this.model != props.modelValue { this.model = props.modelValue.clone(); this.value = props.modelValue.clone(); }
            this.focus.retain(|value, _| options.iter().any(|option| &option.value == value));
            for option in &options { this.focus.entry(option.value.clone()).or_insert_with(|| cx.focus_handle()); }
        });
        let selected = state.read(cx).value.clone();
        let has_selection = options.iter().any(|option| option.value == selected);
        let th = theme();
        let mut group = div().id(self.id).role(Role::RadioGroup).aria_label(props.ariaLabel.clone())
            .flex().flex_col().gap(px(8.)).when(props.disabled, |el| el.opacity(0.5));
        for (index, option) in options.iter().enumerate() {
            let checked = option.value == selected;
            let focus = state.read(cx).focus[&option.value].clone();
            let click = state.downgrade();
            let keyboard = state.downgrade();
            let callback = self.on_change.clone();
            let keyboard_callback = self.on_change.clone();
            let value = option.value.clone();
            let disabled = props.disabled;
            let key_options = options.clone();
            let tab_stop = checked || (!has_selection && index == 0);
            let main = div().id("radio").role(Role::RadioButton).aria_toggled(if checked { gpui_kit::accesskit::Toggled::True } else { gpui_kit::accesskit::Toggled::False })
                .flex().items_start().gap(px(12.)).w_full().p(px(12.))
                .when(!disabled, |el| el.track_focus(&focus).tab_index(0).tab_stop(tab_stop).cursor_pointer()
                    .focus_visible(move |style| style.border_2().border_color(th.focus_line)))
                .child(div().flex_none().size(px(16.)).rounded_full().border_color(if checked { th.accent } else { th.line_strong })
                    .when(checked, |el| el.border(px(5.))).when(!checked, |el| el.border_1()).bg(th.raised))
                .child(div().flex_1().min_w_0().flex().flex_col().gap(px(2.))
                    .child(div().text_size(px(12.)).text_color(th.text).child(option.label.clone()))
                    .when(!option.description.is_empty(), |el| el.child(div().text_size(px(11.)).text_color(th.muted).child(option.description.clone()))))
                .child(super::Dialog::NativeFocusRegistration::new("focus-registration", &focus, !disabled && tab_stop))
                .on_click(move |_, window, cx| {
                    if disabled { return; }
                    let _ = click.update(cx, |this, cx| {
                        if this.value == value { return; }
                        this.value = value.clone();
                        if let Some(callback) = &callback { callback(value.clone(), window, cx); }
                        cx.notify();
                    });
                })
                .on_key_down(move |event, window, cx| {
                    if disabled || key_options.is_empty() { return; }
                    let count = key_options.len();
                    let next = match event.keystroke.key.as_str() {
                        "down" | "right" => (index + 1) % count,
                        "up" | "left" => (index + count - 1) % count,
                        "home" => 0,
                        "end" => count - 1,
                        _ => return,
                    };
                    let value = key_options[next].value.clone();
                    let target = keyboard.update(cx, |this, cx| {
                        if this.value != value {
                            this.value = value.clone();
                            if let Some(callback) = &keyboard_callback { callback(value.clone(), window, cx); }
                            cx.notify();
                        }
                        this.focus.get(&value).cloned()
                    }).ok().flatten();
                    if let Some(target) = target { window.focus(&target, cx); }
                    window.prevent_default();
                    cx.stop_propagation();
                });
            let mut card = div().id(SharedString::from(option.value.clone())).rounded(px(8.)).border_1()
                .border_color(if checked { th.accent } else { th.line_strong }).bg(th.raised).overflow_hidden()
                .child(div().relative().child(main).children(self.addons.remove(&option.value)));
            if checked {
                if let Some(detail) = self.details.remove(&option.value) {
                    card = card.child(div().pl(px(40.)).pr(px(12.)).pb(px(12.)).child(detail));
                }
            }
            group = group.child(card);
        }
        group.children(self.content)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn make_props() -> Props {
        Props {
            modelValue: "b".into(),
            options: json!([
                { "value": "a", "label": "Alpha" },
                { "value": "b", "label": "Beta", "description": "Second" }
            ]),
            ariaLabel: "Mode".into(),
            disabled: false,
        }
    }

    #[core::prelude::v1::test]
    fn parses_options_and_computes_tab_index() {
        let props = make_props();
        let options = props.options_list();
        assert_eq!(options.len(), 2);
        assert_eq!(options[1].description, "Second");
        assert_eq!(props.tab_index_of("a", 0), -1);
        assert_eq!(props.tab_index_of("b", 1), 0);
        assert_eq!(props.classes(), "ui-radio-cards");
        assert_eq!(props.card_classes(&options[1]), "ui-radio-card is-on");
    }

    #[core::prelude::v1::test]
    fn selects_only_changed_enabled_options_and_ignores_detail_clicks() {
        let props = make_props();
        let mut selected = None;
        assert!(props.select("a", |value| selected = Some(value)));
        assert_eq!(selected.as_deref(), Some("a"));
        assert!(!props.select("b", |_| panic!("same value must not emit")));
        assert!(!props.on_card_click(true, "a", |_| panic!("detail click must not select")));
        let disabled = Props { disabled: true, ..make_props() };
        assert!(!disabled.select("a", |_| panic!("disabled must not emit")));
    }

    #[core::prelude::v1::test]
    fn wraps_keyboard_navigation_and_supports_home_end() {
        let props = make_props();
        let down = props.on_keydown("ArrowDown", 1);
        assert!(down.prevented);
        assert_eq!(down.focus_index, Some(0));
        assert_eq!(down.selected.as_deref(), Some("a"));
        let up = props.on_keydown("ArrowUp", 0);
        assert_eq!(up.focus_index, Some(1));
        assert_eq!(up.selected, None);
        assert_eq!(props.on_keydown("Home", 1).focus_index, Some(0));
        assert_eq!(props.on_keydown("End", 0).focus_index, Some(1));
        assert_eq!(props.on_keydown("Enter", 0), KeyboardOutcome::default());
    }
}
