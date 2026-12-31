//! Port of `packages/app-ui/src/components/ui/SegmentedControl.vue` (89 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-ui/src/components/ui/SegmentedControl.vue";
pub const TS_LINES: usize = 89;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SegmentedOption {
    pub value: String,
    pub label: String,
    pub icon: String,
    pub swatch: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub modelValue: String,
    pub options: Value,
    pub size: String,
    pub disabled: bool,
}

pub fn segmented_options_from_value(value: &Value) -> Vec<SegmentedOption> {
    value
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    let value = item.get("value").and_then(Value::as_str)?;
                    Some(SegmentedOption {
                        value: value.to_string(),
                        label: item.get("label").and_then(Value::as_str).unwrap_or(value).to_string(),
                        icon: item.get("icon").and_then(Value::as_str).unwrap_or("").to_string(),
                        swatch: item.get("swatch").and_then(Value::as_str).unwrap_or("").to_string(),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

impl Props {
    pub fn options_list(&self) -> Vec<SegmentedOption> {
        segmented_options_from_value(&self.options)
    }

    pub fn size_name(&self) -> &str {
        if self.size.is_empty() { "md" } else { &self.size }
    }

    pub fn classes(&self) -> Vec<String> {
        let mut classes = vec!["ui-seg".to_string(), format!("ui-seg--{}", self.size_name())];
        if self.disabled {
            classes.push("ui-seg--disabled".to_string());
        }
        classes
    }

    pub fn option_classes(&self, option: &SegmentedOption) -> String {
        if option.value == self.modelValue {
            "ui-seg__item is-on".to_string()
        } else {
            "ui-seg__item".to_string()
        }
    }

    pub fn is_selected(&self, option: &SegmentedOption) -> bool {
        option.value == self.modelValue
    }

    pub fn select(&self, value: &str, emit: impl FnOnce(String)) -> bool {
        if self.disabled {
            return false;
        }
        emit(value.to_string());
        true
    }

    #[track_caller]
    pub fn segmented_control_el(&self, content: impl IntoElement) -> AnyElement {
        NativeSegmentedControl::new(ElementId::CodeLocation(*std::panic::Location::caller()), self.clone())
            .content(content).into_any_element()
    }
}

pub(crate) struct NativeChoiceState {
    pub model: String,
    pub value: String,
    pub focus: std::collections::BTreeMap<String, FocusHandle>,
}

#[derive(IntoElement)]
pub struct NativeSegmentedControl {
    id: ElementId,
    props: Props,
    content: Option<AnyElement>,
    on_change: Option<super::Input::TextInputCallback>,
}

impl NativeSegmentedControl {
    pub fn new(id: impl Into<ElementId>, props: Props) -> Self { Self { id: id.into(), props, content: None, on_change: None } }
    pub fn content(mut self, content: impl IntoElement) -> Self { self.content = Some(content.into_any_element()); self }
    pub fn on_change(mut self, callback: impl Fn(String, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(std::rc::Rc::new(callback)); self
    }
}

impl RenderOnce for NativeSegmentedControl {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let props = self.props;
        let options = props.options_list();
        let state = window.use_keyed_state(self.id.clone(), cx, |_, _| NativeChoiceState {
            model: props.modelValue.clone(), value: props.modelValue.clone(), focus: Default::default(),
        });
        state.update(cx, |this, cx| {
            if this.model != props.modelValue { this.model = props.modelValue.clone(); this.value = props.modelValue.clone(); }
            this.focus.retain(|value, _| options.iter().any(|option| &option.value == value));
            for option in &options { this.focus.entry(option.value.clone()).or_insert_with(|| cx.focus_handle()); }
        });
        let selected = state.read(cx).value.clone();
        let th = theme();
        let mut group = div().id(self.id).role(Role::TabList).flex().flex_wrap().items_center().gap(px(2.))
            .p(px(2.)).rounded(px(6.)).border_1().border_color(th.line).bg(th.sunken)
            .when(props.disabled, |el| el.opacity(0.5));
        for option in options {
            let focus = state.read(cx).focus[&option.value].clone();
            let checked = selected == option.value;
            let value = option.value;
            let change = state.downgrade();
            let callback = self.on_change.clone();
            let disabled = props.disabled;
            let mut item = div().id(SharedString::from(value.clone())).role(Role::Tab).aria_selected(checked)
                .flex().items_center().justify_center().gap(px(4.)).flex_1().rounded(px(4.))
                .px(px(if props.size_name() == "md" { 12. } else { 8. }))
                .h(px(match props.size_name() { "xs" => 20., "sm" => 24., _ => 28. }))
                .text_size(px(if props.size_name() == "xs" { 11. } else { 12. }))
                .text_color(if checked { th.text } else { th.muted })
                .when(checked, |el| el.bg(th.raised).shadow_sm())
                .when(!disabled, |el| el.track_focus(&focus).tab_index(0).cursor_pointer()
                    .focus_visible(move |style| style.border_2().border_color(th.focus_line)))
                .children(super::Icon::native_icon(&option.icon, 14., if checked { th.text } else { th.muted }));
            if let Some(hex) = option.swatch.strip_prefix('#').filter(|hex| hex.len() == 6) {
                if let Ok(color) = u32::from_str_radix(hex, 16) {
                    item = item.child(div().size(px(7.)).rounded_full().bg(rgb(color)));
                }
            }
            group = group.child(item.child(option.label)
                .child(super::Dialog::NativeFocusRegistration::new("focus-registration", &focus, !disabled))
                .on_click(move |_, window, cx| {
                if disabled { return; }
                let _ = change.update(cx, |this, cx| {
                    this.value = value.clone();
                    if let Some(callback) = &callback { callback(value.clone(), window, cx); }
                    cx.notify();
                });
            }));
        }
        group.children(self.content)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[core::prelude::v1::test]
    fn builds_classes_and_options() {
        let props = Props {
            modelValue: "list".into(),
            options: json!([
                { "value": "grid", "label": "Grid", "icon": "layout-grid" },
                { "value": "list", "label": "List", "swatch": "#fff" }
            ]),
            size: String::new(),
            disabled: false,
        };
        assert_eq!(props.classes(), vec!["ui-seg", "ui-seg--md"]);
        let options = props.options_list();
        assert_eq!(options[0].icon, "layout-grid");
        assert_eq!(options[1].swatch, "#fff");
        assert_eq!(props.option_classes(&options[1]), "ui-seg__item is-on");
        assert_eq!(props.option_classes(&options[0]), "ui-seg__item");
        assert!(props.is_selected(&options[1]));
    }

    #[core::prelude::v1::test]
    fn disabled_control_blocks_selection() {
        let props = Props { disabled: true, size: "sm".into(), ..Props::default() };
        assert_eq!(props.classes(), vec!["ui-seg", "ui-seg--sm", "ui-seg--disabled"]);
        assert!(!props.select("x", |_| panic!("disabled must not emit")));
        let enabled = Props::default();
        let mut selected = None;
        assert!(enabled.select("x", |value| selected = Some(value)));
        assert_eq!(selected.as_deref(), Some("x"));
    }
}
