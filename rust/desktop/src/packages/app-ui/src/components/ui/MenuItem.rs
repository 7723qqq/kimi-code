//! Port of `packages/app-ui/src/components/ui/MenuItem.vue` (126 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-ui/src/components/ui/MenuItem.vue";
pub const TS_LINES: usize = 126;

pub const TS_FUNCTIONS: &[&str] = &["buttonAttrs"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, PartialEq)]
pub struct Props {
    pub active: bool,
    pub danger: bool,
    pub disabled: bool,
    pub separator: bool,
    pub size: String,
    pub role: String,
    pub hasPopup: String,
    pub expanded: bool,
    pub selected: Option<bool>,
    pub description: String,
}

impl Default for Props {
    fn default() -> Self {
        Self {
            active: false,
            danger: false,
            disabled: false,
            separator: false,
            size: "md".to_string(),
            role: "menuitem".to_string(),
            hasPopup: String::new(),
            expanded: false,
            selected: None,
            description: String::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ButtonAttrs {
    pub class: Vec<String>,
    pub button_type: String,
    pub role: String,
    pub disabled: bool,
    pub aria_haspopup: Option<String>,
    pub aria_expanded: Option<bool>,
    pub aria_selected: Option<bool>,
    pub aria_checked: Option<bool>,
}

impl Props {
    pub fn button_attrs(&self) -> ButtonAttrs {
        let mut class = vec![
            "ui-menu-item".to_string(),
            format!("ui-menu-item--{}", self.size),
        ];
        if self.active {
            class.push("is-active".to_string());
        }
        if self.danger {
            class.push("is-danger".to_string());
        }
        if self.selected == Some(true) {
            class.push("is-selected".to_string());
        }
        ButtonAttrs {
            class,
            button_type: "button".to_string(),
            role: self.role.clone(),
            disabled: self.disabled,
            aria_haspopup: (!self.hasPopup.is_empty()).then(|| self.hasPopup.clone()),
            aria_expanded: self.expanded.then_some(true),
            aria_selected: (self.role == "option").then_some(self.selected.unwrap_or(false)),
            aria_checked: (self.role == "menuitemradio").then_some(self.selected.unwrap_or(false)),
        }
    }

    pub fn shows_check_icon(&self) -> bool {
        self.selected == Some(true)
    }

    pub fn has_description(&self) -> bool {
        !self.description.is_empty()
    }

    pub fn on_click(&self, emit: impl FnOnce()) -> bool {
        if self.disabled || self.separator {
            return false;
        }
        emit();
        true
    }

    #[track_caller]
    pub fn menu_item_el(&self, content: impl IntoElement, action: Option<AnyElement>) -> AnyElement {
        NativeMenuItem::new(ElementId::CodeLocation(*std::panic::Location::caller()), self.clone(), content)
            .action(action).into_any_element()
    }
}

#[derive(IntoElement)]
pub struct NativeMenuItem {
    id: ElementId,
    props: Props,
    content: AnyElement,
    action: Option<AnyElement>,
    on_click: Option<super::Button::ActionCallback>,
}

impl NativeMenuItem {
    pub fn new(id: impl Into<ElementId>, props: Props, content: impl IntoElement) -> Self {
        Self { id: id.into(), props, content: content.into_any_element(), action: None, on_click: None }
    }
    pub fn action(mut self, action: Option<AnyElement>) -> Self { self.action = action; self }
    pub fn on_click(mut self, callback: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(std::rc::Rc::new(callback)); self
    }
}

impl RenderOnce for NativeMenuItem {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let props = self.props;
        let th = theme();
        if props.separator { return div().id(self.id).role(Role::MenuItem).h(px(1.)).my(px(4.)).bg(th.line).into_any_element(); }
        let focus = window.use_keyed_state(self.id.clone(), cx, |_, cx| cx.focus_handle()).read(cx).clone();
        let role = match props.role.as_str() { "option" => Role::ListBoxOption, "menuitemradio" => Role::MenuItemRadio, _ => Role::MenuItem };
        let mut main = div().id("button").role(role).flex_1().min_w_0().flex().items_center().gap(px(8.))
            .px(px(8.)).py(px(if props.size == "sm" { 5. } else { 7. })).rounded(px(4.))
            .text_size(px(12.)).text_color(if props.danger { th.danger } else { th.text })
            .when(props.active, |el| el.bg(th.hover))
            .when(props.disabled, |el| el.opacity(0.5))
            .when(!props.disabled, |el| el.track_focus(&focus).tab_index(0).cursor_pointer()
                .hover(move |style| style.bg(th.hover)).focus_visible(move |style| style.bg(th.hover)))
            .when(props.role == "option", |el| el.aria_selected(props.selected.unwrap_or(false)))
            .when(props.role == "menuitemradio", |el| el.aria_toggled(if props.selected.unwrap_or(false) { gpui_kit::accesskit::Toggled::True } else { gpui_kit::accesskit::Toggled::False }))
            .when(!props.hasPopup.is_empty(), |el| el.aria_expanded(props.expanded))
            .child(div().flex_1().min_w_0().flex().flex_col().gap(px(2.)).child(self.content)
                .when(props.has_description(), |el| el.child(div().text_size(px(11.)).text_color(th.muted).child(props.description.clone()))));
        if props.shows_check_icon() { main = main.children(super::Icon::native_icon("check", 14., th.accent)); }
        main = main.child(super::Dialog::NativeFocusRegistration::new("focus-registration", &focus, !props.disabled));
        let callback = self.on_click;
        main = main.on_click(move |_, window, cx| {
            if props.disabled { window.prevent_default(); cx.stop_propagation(); return; }
            if let Some(callback) = &callback { callback(window, cx); }
        });
        div().id(self.id).flex().items_center().w_full().child(main).children(self.action).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn computes_button_attrs_for_option_role() {
        let props = Props {
            active: true,
            danger: true,
            selected: Some(true),
            role: "option".into(),
            hasPopup: "menu".into(),
            expanded: true,
            ..Props::default()
        };
        let attrs = props.button_attrs();
        assert_eq!(
            attrs.class,
            vec!["ui-menu-item", "ui-menu-item--md", "is-active", "is-danger", "is-selected"]
        );
        assert_eq!(attrs.role, "option");
        assert_eq!(attrs.aria_selected, Some(true));
        assert_eq!(attrs.aria_checked, None);
        assert_eq!(attrs.aria_haspopup.as_deref(), Some("menu"));
        assert_eq!(attrs.aria_expanded, Some(true));
        assert!(props.shows_check_icon());
    }

    #[core::prelude::v1::test]
    fn menuitemradio_uses_aria_checked_and_separator_blocks_click() {
        let props = Props { role: "menuitemradio".into(), selected: None, ..Props::default() };
        let attrs = props.button_attrs();
        assert_eq!(attrs.aria_checked, Some(false));
        assert_eq!(attrs.aria_selected, None);
        let separator = Props { separator: true, ..Props::default() };
        assert!(!separator.on_click(|| panic!("separator must not click")));
        let disabled = Props { disabled: true, ..Props::default() };
        assert!(!disabled.on_click(|| panic!("disabled must not click")));
        let normal = Props { description: "Details".into(), ..Props::default() };
        assert!(normal.has_description());
        let mut clicked = false;
        assert!(normal.on_click(|| clicked = true));
        assert!(clicked);
    }
}
