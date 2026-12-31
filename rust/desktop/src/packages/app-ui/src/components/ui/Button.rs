//! Port of `packages/app-ui/src/components/ui/Button.vue` (194 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;
use crate::packages::app_core::src::lib::shortcut_keys::{formatShortcutKeys, isApplePlatform, ShortcutKeys};


pub const TS_SOURCE: &str = "packages/app-ui/src/components/ui/Button.vue";
pub const TS_LINES: usize = 194;

pub const TS_FUNCTIONS: &[&str] = &["capParts"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("CapPart", "interface"),
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CapPart {
    pub id: String,
    pub text: String,
    pub icon: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Props {
    pub variant: String,
    pub size: String,
    pub disabled: bool,
    pub loading: bool,
    pub danger: bool,
    pub r#type: String,
    pub icon: String,
    pub trailingIcon: String,
    pub keys: Vec<String>,
}

impl Default for Props {
    fn default() -> Self {
        Self {
            variant: "primary".to_string(),
            size: "md".to_string(),
            disabled: false,
            loading: false,
            danger: false,
            r#type: "button".to_string(),
            icon: String::new(),
            trailingIcon: String::new(),
            keys: Vec::new(),
        }
    }
}

pub fn cap_parts(keys: &[String], apple: bool) -> Vec<CapPart> {
    let shortcut = ShortcutKeys::List(keys.to_vec());
    formatShortcutKeys(&shortcut, apple)
        .into_iter()
        .enumerate()
        .flat_map(|(index, cap)| {
            let part = match cap.icon {
                Some(icon) => CapPart { id: cap.name, text: String::new(), icon },
                None => CapPart { id: cap.name, text: cap.text, icon: String::new() },
            };
            if index == 0 {
                vec![part]
            } else {
                vec![
                    CapPart { id: format!("plus-{index}"), text: String::new(), icon: "key-plus".to_string() },
                    part,
                ]
            }
        })
        .collect()
}

impl Props {
    pub fn cap_parts(&self) -> Vec<CapPart> {
        cap_parts(&self.keys, isApplePlatform())
    }

    pub fn classes(&self) -> Vec<String> {
        let mut classes = vec![
            "ui-btn".to_string(),
            format!("ui-btn--{}", self.variant),
            format!("ui-btn--{}", self.size),
        ];
        if self.danger {
            classes.push("is-danger".to_string());
        }
        if self.loading {
            classes.push("is-loading".to_string());
        }
        if !self.disabled && !self.loading && self.variant == "primary" && !self.danger {
            classes.push("is-primary".to_string());
        }
        classes
    }

    pub fn class_attr(&self) -> String {
        self.classes().join(" ")
    }

    pub fn is_disabled(&self) -> bool {
        self.disabled || self.loading
    }

    pub fn on_click(&self, emit: impl FnOnce()) -> bool {
        if self.is_disabled() {
            return false;
        }
        emit();
        true
    }

    pub fn has_icon(&self) -> bool {
        !self.icon.is_empty() && !self.loading
    }

    pub fn has_trailing_icon(&self) -> bool {
        !self.trailingIcon.is_empty() && !self.loading
    }

    #[track_caller]
    pub fn button_el(&self, content: impl IntoElement) -> AnyElement {
        NativeButton::new(ElementId::CodeLocation(*std::panic::Location::caller()), self.clone(), content).into_any_element()
    }
}

pub type ActionCallback = std::rc::Rc<dyn Fn(&mut Window, &mut App)>;
pub type BoolCallback = std::rc::Rc<dyn Fn(bool, &mut Window, &mut App)>;
pub type ValueCallback = std::rc::Rc<dyn Fn(Value, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct NativeButton {
    id: ElementId,
    props: Props,
    content: AnyElement,
    callback: Option<ActionCallback>,
    label: Option<String>,
    role: Role,
    selected: Option<bool>,
    focus: Option<FocusHandle>,
    focus_selectors: Vec<String>,
}

impl NativeButton {
    pub fn new(id: impl Into<ElementId>, props: Props, content: impl IntoElement) -> Self {
        Self { id: id.into(), props, content: content.into_any_element(), callback: None,
            label: None, role: Role::Button, selected: None, focus: None, focus_selectors: Vec::new() }
    }

    pub fn on_click(mut self, callback: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.callback = Some(std::rc::Rc::new(callback));
        self
    }

    pub fn focus_selector(mut self, selector: impl Into<String>) -> Self { self.focus_selectors.push(selector.into()); self }
    pub fn label(mut self, label: impl Into<String>) -> Self { self.label = Some(label.into()); self }
    pub fn role(mut self, role: Role) -> Self { self.role = role; self }
    pub fn selected(mut self, selected: bool) -> Self { self.selected = Some(selected); self }
    pub fn focus_handle(mut self, focus: &FocusHandle) -> Self { self.focus = Some(focus.clone()); self }
}

impl RenderOnce for NativeButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus = self.focus.unwrap_or_else(|| window.use_keyed_state(self.id.clone(), cx, |_, cx| cx.focus_handle()).read(cx).clone());
        let selectors = super::Dialog::native_focus_selectors(&self.id, "button", &self.focus_selectors);
        let props = self.props;
        let th = theme();
        let disabled = props.is_disabled();
        let foreground = if props.danger { th.danger } else { th.text };
        let (background, color) = match props.variant.as_str() {
            "primary" if props.danger => (th.danger, th.bg),
            "primary" => (th.send_bg, th.send_icon),
            "secondary" => (th.surface, foreground),
            _ => (transparent_surface(th.bg), foreground),
        };
        let height = match props.size.as_str() { "xs" => 24., "sm" => 30., "lg" => 42., _ => 36. };
        let primary = props.variant == "primary";
        let danger = props.danger;
        let mut button = div().id(self.id).role(self.role).flex().items_center().justify_center().gap(px(6.))
            .h(px(height)).px(px(if props.size == "xs" { 8. } else { 12. })).rounded(px(6.))
            .bg(background).text_color(color).text_size(px(if props.size == "xs" { 12. } else { 13. }))
            .when(props.variant == "outline", |el| el.border_1().border_color(if props.danger { th.danger_bd } else { th.line_strong }))
            .when(!disabled, |el| el.track_focus(&focus).tab_index(0).cursor_pointer()
                .hover(move |style| style.bg(if primary { if danger { th.danger } else { th.send_bg_hover } } else { th.hover }))
                .focus_visible(move |style| style.border_2().border_color(th.focus_line)))
            .when(disabled, |el| el.opacity(0.5));
        if let Some(label) = self.label { button = button.aria_label(label); }
        if let Some(selected) = self.selected { button = button.aria_selected(selected); }
        if props.loading {
            button = button.child(super::Spinner::Props { size: "sm".into(), label: String::new() }.spinner_el(Locale::En));
        } else if props.has_icon() {
            button = button.children(super::Icon::native_icon(&props.icon, 14., color));
        }
        button = button.child(self.content);
        if props.has_trailing_icon() { button = button.children(super::Icon::native_icon(&props.trailingIcon, 14., color)); }
        let caps = props.cap_parts();
        if !caps.is_empty() {
            let mut keys = div().flex().items_center().gap(px(2.)).ml(px(3.)).text_size(px(11.));
            for cap in caps {
                keys = if cap.icon.is_empty() { keys.child(cap.text) }
                    else { keys.children(super::Icon::native_icon(&cap.icon, 12., color)) };
            }
            button = button.child(keys);
        }
        button = button.child(super::Dialog::NativeFocusRegistration::new("focus-registration", &focus, !disabled).selectors(selectors));
        let callback = self.callback;
        let key_callback = callback.clone();
        button = button.on_key_down(move |event, window, cx| {
            if disabled || event.is_held || event.keystroke.modifiers.control || event.keystroke.modifiers.platform || event.keystroke.modifiers.alt { return; }
            if matches!(event.keystroke.key.as_str(), "enter" | "space" | " ") {
                if let Some(callback) = &key_callback { callback(window, cx); }
                window.prevent_default(); cx.stop_propagation();
            }
        });
        button.on_mouse_down(MouseButton::Left, move |_, window, cx| {
            if disabled { window.prevent_default(); cx.stop_propagation(); }
        }).on_click(move |_, window, cx| {
            if disabled { window.prevent_default(); cx.stop_propagation(); return; }
            if let Some(callback) = &callback { callback(window, cx); }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn defaults_match_vue_props() {
        let props = Props::default();
        assert_eq!(props.variant, "primary");
        assert_eq!(props.size, "md");
        assert_eq!(props.r#type, "button");
        assert!(!props.danger);
    }

    #[core::prelude::v1::test]
    fn builds_shortcut_cap_parts_with_separators() {
        let parts = cap_parts(&["mod".into(), "enter".into()], true);
        assert_eq!(parts.len(), 3);
        assert_eq!(parts[0].id, "mod");
        assert_eq!(parts[0].icon, "key-command");
        assert_eq!(parts[1].id, "plus-1");
        assert_eq!(parts[1].icon, "key-plus");
        assert_eq!(parts[2].id, "enter");
        assert_eq!(parts[2].icon, "key-enter");
        let text = cap_parts(&["k".into()], false);
        assert_eq!(text[0].text, "K");
    }

    #[core::prelude::v1::test]
    fn loading_or_disabled_blocks_clicks() {
        let mut fired = 0;
        let normal = Props::default();
        assert!(normal.on_click(|| fired += 1));
        let disabled = Props { disabled: true, ..Props::default() };
        assert!(!disabled.on_click(|| fired += 1));
        let loading = Props { loading: true, ..Props::default() };
        assert!(!loading.on_click(|| fired += 1));
        assert_eq!(fired, 1);
    }

    #[core::prelude::v1::test]
    fn classes_include_danger_loading_and_icons() {
        let props = Props {
            variant: "outline".into(),
            danger: true,
            loading: true,
            icon: "plus".into(),
            trailingIcon: "chevron".into(),
            ..Props::default()
        };
        let classes = props.classes();
        assert!(classes.contains(&"ui-btn--outline".to_string()));
        assert!(classes.contains(&"is-danger".to_string()));
        assert!(classes.contains(&"is-loading".to_string()));
        assert!(!props.has_icon());
        assert!(!props.has_trailing_icon());
    }
}
