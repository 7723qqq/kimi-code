//! Port of `packages/app-ui/src/components/ui/Select.vue` (453 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;
use crate::packages::app_ui::src::lib::select_menu::{
    compute_select_menu_layout, should_block_behind_scroll, SelectMenuAnchor, SelectMenuLayout,
};

pub const TS_SOURCE: &str = "packages/app-ui/src/components/ui/Select.vue";
pub const TS_LINES: usize = 453;

pub const TS_FUNCTIONS: &[&str] = &[
    "readSpacePx",
    "setOptionRef",
    "centerActiveOption",
    "positionMenu",
    "openMenu",
    "closeMenu",
    "toggleMenu",
    "selectOption",
    "moveActive",
    "onKeydown",
    "onDocumentPointerDown",
    "onDocumentPointerUp",
    "onMenuPointerDown",
    "onFocusOut",
    "onDocumentScroll",
    "onWindowResize",
    "onWheelOrTouch",
    "addScrollLock",
    "removeScrollLock",
    "maybeRemoveScrollLock",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("SelectOption", "type"),
];

pub type SelectOption = Value;
pub const MENU_GAP_FALLBACK: f64 = 4.0;
pub const VIEWPORT_MARGIN_FALLBACK: f64 = 8.0;

#[derive(Clone, Debug, PartialEq)]
pub struct Props {
    pub modelValue: Value,
    pub options: Vec<SelectOption>,
    pub placeholder: String,
    pub size: String,
    pub disabled: bool,
    pub error: bool,
}

impl Default for Props {
    fn default() -> Self {
        Self {
            modelValue: Value::Null,
            options: Vec::new(),
            placeholder: String::new(),
            size: "md".to_string(),
            disabled: false,
            error: false,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SelectOptionData {
    pub value: Value,
    pub label: String,
    pub disabled: bool,
    pub group: String,
    pub icon: String,
    pub trailing_icon: String,
    pub description: String,
}

impl SelectOptionData {
    pub fn value_text(&self) -> String {
        value_to_string(&self.value)
    }
}

pub fn value_to_string(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(text) => text.clone(),
        Value::Number(number) => number.to_string(),
        Value::Bool(value) => value.to_string(),
        _ => String::new(),
    }
}

pub fn select_options_from_values(values: &[Value]) -> Vec<SelectOptionData> {
    values
        .iter()
        .filter_map(|value| {
            let object = value.as_object()?;
            Some(SelectOptionData {
                value: object.get("value").cloned().unwrap_or(Value::Null),
                label: object.get("label").and_then(Value::as_str).unwrap_or("").to_string(),
                disabled: object.get("disabled").and_then(Value::as_bool).unwrap_or(false),
                group: object.get("group").and_then(Value::as_str).unwrap_or("").to_string(),
                icon: object.get("icon").and_then(Value::as_str).unwrap_or("").to_string(),
                trailing_icon: object.get("trailingIcon").and_then(Value::as_str).unwrap_or("").to_string(),
                description: object.get("description").and_then(Value::as_str).unwrap_or("").to_string(),
            })
        })
        .collect()
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SelectKeyOutcome {
    pub prevented: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SelectState {
    pub open: bool,
    pub active_index: i32,
    pub listbox_id: String,
    pub menu_style: Vec<(String, String)>,
    pub gesture_lock: bool,
    pub gesture_in_menu: bool,
    pub scroll_lock_attached: bool,
    pub menu_gap: f64,
    pub viewport_margin: f64,
    pub trigger_focus_pending: bool,
}

impl Default for SelectState {
    fn default() -> Self {
        Self::new("ui-select-listbox")
    }
}

impl SelectState {
    pub fn new(listbox_id: impl Into<String>) -> Self {
        Self {
            open: false,
            active_index: -1,
            listbox_id: listbox_id.into(),
            menu_style: Vec::new(),
            gesture_lock: false,
            gesture_in_menu: false,
            scroll_lock_attached: false,
            menu_gap: MENU_GAP_FALLBACK,
            viewport_margin: VIEWPORT_MARGIN_FALLBACK,
            trigger_focus_pending: false,
        }
    }

    pub fn read_space_px(raw: Option<&str>, fallback: f64) -> f64 {
        raw.and_then(|text| text.trim().parse::<f64>().ok())
            .filter(|value| value.is_finite())
            .unwrap_or(fallback)
    }

    pub fn option_refs_len(&self, options: &[SelectOptionData]) -> usize {
        options.len()
    }

    pub fn center_active_scroll_top(
        &self,
        list_client_height: f64,
        active_offset_top: Option<f64>,
        active_offset_height: f64,
    ) -> Option<f64> {
        let active_index = usize::try_from(self.active_index).ok()?;
        let _ = active_index;
        let offset_top = active_offset_top?;
        Some(offset_top - (list_client_height - active_offset_height) / 2.0)
    }

    pub fn position_menu(
        &mut self,
        props: &Props,
        anchor: SelectMenuAnchor,
        menu_height: f64,
        viewport_width: f64,
        viewport_height: f64,
    ) -> SelectMenuLayout {
        let options = select_options_from_values(&props.options);
        let has_descriptions = options.iter().any(|option| !option.description.is_empty());
        let layout = compute_select_menu_layout(
            anchor,
            menu_height,
            viewport_width,
            viewport_height,
            self.menu_gap,
            self.viewport_margin,
            if has_descriptions { 360.0 } else { 0.0 },
        );
        self.menu_style = layout.style.clone();
        layout
    }

    pub fn open_menu(&mut self, props: &Props, read_space: &dyn Fn(&str, f64) -> f64) -> bool {
        if props.disabled || self.open {
            return false;
        }
        let options = select_options_from_values(&props.options);
        let selected = selected_index_for(props, &options);
        self.open = true;
        self.active_index = if selected >= 0 {
            selected
        } else {
            options
                .iter()
                .position(|option| !option.disabled)
                .map(|index| index as i32)
                .unwrap_or(-1)
        };
        self.menu_gap = read_space("--space-1", MENU_GAP_FALLBACK);
        self.viewport_margin = read_space("--space-2", VIEWPORT_MARGIN_FALLBACK);
        self.add_scroll_lock();
        true
    }

    pub fn close_menu(&mut self, restore_focus: bool) -> bool {
        if !self.open {
            return false;
        }
        self.open = false;
        self.maybe_remove_scroll_lock();
        if restore_focus {
            self.trigger_focus_pending = true;
        }
        true
    }

    pub fn toggle_menu(&mut self, props: &Props, read_space: &dyn Fn(&str, f64) -> f64) -> bool {
        if self.open {
            let _ = self.close_menu(false);
            false
        } else {
            self.open_menu(props, read_space)
        }
    }

    pub fn select_option(
        &mut self,
        props: &Props,
        option: &SelectOptionData,
        emit: impl FnOnce(Value),
    ) -> bool {
        if option.disabled {
            return false;
        }
        let current = value_to_string(&props.modelValue);
        if option.value_text() != current {
            emit(option.value.clone());
        }
        self.close_menu(true);
        true
    }

    pub fn select_option_at(
        &mut self,
        props: &Props,
        index: usize,
        emit: impl FnOnce(Value),
    ) -> bool {
        let options = select_options_from_values(&props.options);
        let Some(option) = options.get(index).cloned() else {
            return false;
        };
        self.select_option(props, &option, emit)
    }

    pub fn move_active(
        &mut self,
        props: &Props,
        delta: i32,
        read_space: &dyn Fn(&str, f64) -> f64,
    ) -> bool {
        if !self.open {
            let _ = self.open_menu(props, read_space);
        }
        let options = select_options_from_values(&props.options);
        if options.is_empty() {
            return false;
        }
        let count = options.len() as i32;
        let mut index = self.active_index;
        for _ in 0..count {
            index = (index + delta + count) % count;
            if !options[index as usize].disabled {
                self.active_index = index;
                return true;
            }
        }
        false
    }

    pub fn on_keydown(
        &mut self,
        props: &Props,
        key: &str,
        read_space: &dyn Fn(&str, f64) -> f64,
        emit: impl FnOnce(Value),
    ) -> SelectKeyOutcome {
        if key == "ArrowDown" {
            self.move_active(props, 1, read_space);
            return SelectKeyOutcome { prevented: true };
        }
        if key == "ArrowUp" {
            self.move_active(props, -1, read_space);
            return SelectKeyOutcome { prevented: true };
        }
        if key == "Enter" || key == " " {
            if !self.open {
                self.open_menu(props, read_space);
            } else if self.active_index >= 0 {
                let _ = self.select_option_at(props, self.active_index as usize, emit);
            }
            return SelectKeyOutcome { prevented: true };
        }
        if key == "Escape" && self.open {
            self.close_menu(false);
            return SelectKeyOutcome { prevented: true };
        }
        if key == "Tab" {
            self.close_menu(false);
            return SelectKeyOutcome::default();
        }
        if key == "PageUp" || key == "PageDown" {
            return SelectKeyOutcome { prevented: self.open };
        }
        if key == "Home" || key == "End" {
            let options = select_options_from_values(&props.options);
            let indexes: Vec<i32> = options
                .iter()
                .enumerate()
                .filter_map(|(index, option)| (!option.disabled).then_some(index as i32))
                .collect();
            self.active_index = if key == "Home" {
                indexes.first().copied().unwrap_or(-1)
            } else {
                indexes.last().copied().unwrap_or(-1)
            };
            return SelectKeyOutcome { prevented: true };
        }
        SelectKeyOutcome::default()
    }

    pub fn on_document_pointer_down(&mut self, target_inside_root_or_list: bool) -> bool {
        self.gesture_lock = self.open;
        if target_inside_root_or_list {
            return false;
        }
        self.close_menu(false)
    }

    pub fn on_document_pointer_up(&mut self) -> bool {
        let was_in_menu = self.gesture_in_menu;
        self.gesture_lock = false;
        self.gesture_in_menu = false;
        self.maybe_remove_scroll_lock();
        if was_in_menu && self.open {
            self.trigger_focus_pending = true;
            return true;
        }
        false
    }

    pub fn on_menu_pointer_down(&mut self) {
        self.gesture_in_menu = true;
    }

    pub fn on_focus_out(&mut self, related_inside: bool, active_inside: bool) -> bool {
        if related_inside {
            return false;
        }
        if !self.open || self.gesture_in_menu {
            return false;
        }
        if active_inside {
            return false;
        }
        self.close_menu(false)
    }

    pub fn on_document_scroll(&self, target_inside_list: bool) -> bool {
        self.open && !target_inside_list
    }

    pub fn on_window_resize(&self) -> bool {
        self.open
    }

    pub fn on_wheel_or_touch(&self, is_touch_move: bool, list_has_menu: bool, target_inside_menu: bool) -> bool {
        let locked = if is_touch_move { self.open || self.gesture_lock } else { self.open };
        if !locked {
            return false;
        }
        should_block_behind_scroll(list_has_menu, true, target_inside_menu)
    }

    pub fn add_scroll_lock(&mut self) {
        if self.scroll_lock_attached {
            return;
        }
        self.scroll_lock_attached = true;
    }

    pub fn remove_scroll_lock(&mut self) {
        if !self.scroll_lock_attached {
            return;
        }
        self.scroll_lock_attached = false;
    }

    pub fn maybe_remove_scroll_lock(&mut self) {
        if self.open || self.gesture_lock {
            return;
        }
        self.remove_scroll_lock();
    }

    pub fn on_mounted(&mut self) {
        self.trigger_focus_pending = false;
    }

    pub fn on_unmounted(&mut self) {
        self.gesture_lock = false;
        self.gesture_in_menu = false;
        self.remove_scroll_lock();
    }

    pub fn take_trigger_focus(&mut self) -> bool {
        std::mem::take(&mut self.trigger_focus_pending)
    }

    pub fn menu_style_value(&self, key: &str) -> Option<&str> {
        self.menu_style.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
    }

    pub fn is_group_start(&self, options: &[SelectOptionData], index: usize) -> bool {
        let Some(option) = options.get(index) else {
            return false;
        };
        if option.group.is_empty() {
            return false;
        }
        index == 0 || options[index - 1].group != option.group
    }

    pub fn root_classes(&self, props: &Props) -> Vec<String> {
        let mut classes = vec!["ui-select".to_string(), format!("ui-select--{}", props.size)];
        if props.error {
            classes.push("has-error".to_string());
        }
        if self.open {
            classes.push("is-open".to_string());
        }
        if props.disabled {
            classes.push("is-disabled".to_string());
        }
        classes
    }

    pub fn root_class_attr(&self, props: &Props) -> String {
        self.root_classes(props).join(" ")
    }

    pub fn option_classes(&self, props: &Props, options: &[SelectOptionData], index: usize) -> Vec<String> {
        let selected = selected_index_for(props, options);
        let option = options.get(index);
        let mut classes = vec!["ui-select__option".to_string()];
        if index as i32 == selected {
            classes.push("is-selected".to_string());
        }
        if index as i32 == self.active_index {
            classes.push("is-active".to_string());
        }
        if option.is_some_and(|option| !option.description.is_empty()) {
            classes.push("ui-select__option--with-description".to_string());
        }
        classes
    }

    pub fn display_label(&self, props: &Props) -> String {
        let options = select_options_from_values(&props.options);
        let index = selected_index_for(props, &options);
        if index >= 0 {
            options[index as usize].label.clone()
        } else {
            props.placeholder.clone()
        }
    }

    pub fn has_selected_option(&self, props: &Props) -> bool {
        let options = select_options_from_values(&props.options);
        selected_index_for(props, &options) >= 0
    }

    pub fn selected_index(&self, props: &Props) -> i32 {
        let options = select_options_from_values(&props.options);
        selected_index_for(props, &options)
    }

    pub fn has_descriptions(&self, props: &Props) -> bool {
        select_options_from_values(&props.options)
            .iter()
            .any(|option| !option.description.is_empty())
    }

    #[track_caller]
    pub fn select_el(&self, props: &Props, content: impl IntoElement) -> AnyElement {
        NativeSelect::new(ElementId::CodeLocation(*std::panic::Location::caller()), props.clone())
            .content(content).into_any_element()
    }
}

#[derive(IntoElement)]
pub struct NativeSelect {
    id: ElementId,
    props: Props,
    content: Option<AnyElement>,
    on_change: Option<super::Button::ValueCallback>,
    focus_selectors: Vec<String>,
}

impl NativeSelect {
    pub fn new(id: impl Into<ElementId>, props: Props) -> Self { Self { id: id.into(), props, content: None, on_change: None, focus_selectors: Vec::new() } }
    pub fn content(mut self, content: impl IntoElement) -> Self { self.content = Some(content.into_any_element()); self }
    pub fn focus_selector(mut self, selector: impl Into<String>) -> Self { self.focus_selectors.push(selector.into()); self }
    pub fn on_change(mut self, callback: impl Fn(Value, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(std::rc::Rc::new(callback)); self
    }
}

struct NativeSelectBinding {
    state: SelectState,
    props: Props,
    model: Value,
    value: Value,
    focus: FocusHandle,
    scroll: ScrollHandle,
    anchor: Bounds<Pixels>,
    menu: Bounds<Pixels>,
    viewport: Size<Pixels>,
    option_bounds: Vec<Bounds<Pixels>>,
    center_pending: bool,
    on_change: Option<super::Button::ValueCallback>,
    subscriptions: Vec<Subscription>,
}

impl NativeSelectBinding {
    fn effective_props(&self) -> Props { Props { modelValue: self.value.clone(), ..self.props.clone() } }
    fn open(&mut self, cx: &mut Context<Self>) {
        if self.state.open_menu(&self.effective_props(), &|_, fallback| fallback) {
            self.center_pending = true;
            cx.notify();
        }
    }
    fn close(&mut self, restore: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.state.close_menu(restore) {
            if restore { window.focus(&self.focus, cx); }
            cx.notify();
        }
    }
    fn select(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.props.disabled { return; }
        let Some(option) = select_options_from_values(&self.props.options).get(index).cloned() else { return; };
        if option.disabled { return; }
        if option.value_text() != value_to_string(&self.value) {
            self.value = option.value.clone();
            if let Some(callback) = self.on_change.clone() { callback(option.value, window, cx); }
        }
        self.close(true, window, cx);
    }
    fn keydown(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.props.disabled { return; }
        let key = event.keystroke.key.as_str();
        match key {
            "down" | "up" => {
                let props = self.effective_props();
                self.state.move_active(&props, if key == "down" { 1 } else { -1 }, &|_, fallback| fallback);
                self.center_pending = true;
            }
            "enter" | "space" => {
                if self.state.open {
                    if let Ok(index) = usize::try_from(self.state.active_index) { self.select(index, window, cx); }
                } else { self.open(cx); }
            }
            "escape" if self.state.open => self.close(false, window, cx),
            "tab" => { self.close(false, window, cx); return; }
            "home" | "end" => {
                let options = select_options_from_values(&self.props.options);
                self.state.active_index = if key == "home" { options.iter().position(|option| !option.disabled) }
                    else { options.iter().rposition(|option| !option.disabled) }.map(|index| index as i32).unwrap_or(-1);
                self.center_pending = true;
            }
            "pageup" | "pagedown" if self.state.open => {}
            _ => return,
        }
        cx.notify(); window.prevent_default(); cx.stop_propagation();
    }
}

impl RenderOnce for NativeSelect {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let props = self.props;
        let binding = window.use_keyed_state(self.id.clone(), cx, |window, cx| {
            let focus = cx.focus_handle();
            let subscriptions = vec![cx.on_focus_out(&focus, window, |this: &mut NativeSelectBinding, _, window, cx| {
                if !this.state.gesture_in_menu { this.close(false, window, cx); }
            })];
            NativeSelectBinding { state: SelectState::new("options"), props: props.clone(), model: props.modelValue.clone(),
                value: props.modelValue.clone(), focus, scroll: ScrollHandle::new(), anchor: Bounds::default(), menu: Bounds::default(),
                viewport: window.viewport_size(), option_bounds: Vec::new(), center_pending: false, on_change: None, subscriptions }
        });
        binding.update(cx, |this, cx| {
            if this.model != props.modelValue { this.model = props.modelValue.clone(); this.value = props.modelValue.clone(); }
            this.props = props.clone(); this.on_change = self.on_change;
            if props.disabled { this.close(false, window, cx); }
            this.viewport = window.viewport_size();
            let count = props.options.len();
            this.option_bounds.resize(count, Bounds::default());
            let options = select_options_from_values(&props.options);
            if usize::try_from(this.state.active_index).ok().and_then(|index| options.get(index)).is_none_or(|option| option.disabled) {
                this.state.active_index = -1;
            }
        });
        let native = binding.read(cx);
        let focus = native.focus.clone();
        let open = native.state.open;
        let effective_props = native.effective_props();
        let label = native.state.display_label(&effective_props);
        let anchor = native.anchor;
        let menu_size = native.menu.size;
        let scroll = native.scroll.clone();
        let active = native.state.active_index;
        let options = select_options_from_values(&props.options);
        let th = theme();
        let trigger = binding.downgrade();
        let keys = binding.downgrade();
        let measured = binding.downgrade();
        let selectors = super::Dialog::native_focus_selectors(&self.id, "select", &self.focus_selectors);
        let global_events = binding.downgrade();
        let mut root = div().id(self.id).relative().w_full().min_w_0()
            .when(!props.disabled, |element| element.track_focus(&focus).tab_index(0))
            .role(Role::ComboBox).aria_expanded(open).aria_label(label.clone())
            .capture_key_down(move |event, window, cx| { let _ = keys.update(cx, |this, cx| this.keydown(event, window, cx)); })
            .child(div().id("trigger").flex().items_center().gap(px(8.)).h(px(match props.size.as_str() { "xs" => 24., "sm" => 32., _ => 38. }))
                .w_full().px(px(10.)).rounded(px(6.)).border_1().border_color(if props.error { th.danger } else if open { th.accent } else { th.line_strong })
                .bg(th.raised).text_color(th.text).text_size(px(13.)).cursor_pointer()
                .when(props.disabled, |el| el.opacity(0.5))
                .child(div().flex_1().min_w_0().child(label))
                .children(super::Icon::native_icon("chevron-down", 14., th.muted))
                .on_click(move |_, window, cx| { let _ = trigger.update(cx, |this, cx| {
                    if this.props.disabled { return; }
                    window.focus(&this.focus, cx);
                    if this.state.open { this.close(false, window, cx); } else { this.open(cx); }
                }); })
                .child(canvas(move |bounds, _, cx| { let _ = measured.update(cx, |this, cx| {
                    if this.anchor != bounds { this.anchor = bounds; if this.state.open { cx.notify(); } }
                }); }, |_, (), _, _| {}).absolute().inset_0()))
            .child(super::Dialog::NativeFocusRegistration::new("focus-registration", &focus, !props.disabled).selectors(selectors))
            .child(canvas(|_, _, _| (), move |_, (), window, _| {
                let down = global_events.clone();
                window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                    if phase != DispatchPhase::Capture { return; }
                    let _ = down.update(cx, |this, cx| {
                        if !this.state.open { return; }
                        let in_menu = this.menu.contains(&event.position);
                        if in_menu { this.state.on_menu_pointer_down(); }
                        let inside = in_menu || this.anchor.contains(&event.position);
                        if this.state.on_document_pointer_down(inside) { cx.notify(); }
                        if in_menu { window.prevent_default(); }
                    });
                });
                let up = global_events.clone();
                window.on_mouse_event(move |_: &MouseUpEvent, phase, window, cx| {
                    if phase != DispatchPhase::Capture { return; }
                    let _ = up.update(cx, |this, cx| {
                        if this.state.on_document_pointer_up() { window.focus(&this.focus, cx); }
                    });
                });
                let scroll = global_events.clone();
                window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
                    if phase != DispatchPhase::Capture { return; }
                    let _ = scroll.update(cx, |this, cx| {
                        if this.state.on_wheel_or_touch(window.last_input_was_touch(), true, this.menu.contains(&event.position)) {
                            window.prevent_default(); cx.stop_propagation();
                        }
                    });
                });
            }).absolute().inset_0());
        if open {
            let viewport = window.viewport_size();
            let has_descriptions = options.iter().any(|option| !option.description.is_empty());
            let estimate = if menu_size.height > px(0.) { f32::from(menu_size.height) as f64 }
                else { options.iter().map(|option| if option.description.is_empty() { 32. } else { 50. }).sum::<f64>() + 8. };
            let layout = compute_select_menu_layout(SelectMenuAnchor { top: f32::from(anchor.top()) as f64,
                bottom: f32::from(anchor.bottom()) as f64, left: f32::from(anchor.left()) as f64,
                width: f32::from(anchor.size.width) as f64 }, estimate, f32::from(viewport.width) as f64,
                f32::from(viewport.height) as f64, 4., 8., if has_descriptions { 360. } else { 0. });
            let style_px = |key: &str| layout.style_value(key).and_then(|value| value.strip_suffix("px")).and_then(|value| value.parse::<f32>().ok());
            let width = style_px("width").unwrap_or(f32::from(anchor.size.width));
            let height = style_px("maxHeight").unwrap_or(estimate as f32).max(0.);
            let top = if layout.flip_up { f32::from(anchor.top()) - 4. - height } else { f32::from(anchor.bottom()) + 4. };
            let left = style_px("left").unwrap_or(f32::from(anchor.left()));
            let mut list = div().id("options").role(Role::ListBox).w_full().flex().flex_col();
            let mut prior_group = String::new();
            for (index, option) in options.iter().enumerate() {
                if !option.group.is_empty() && (index == 0 || prior_group != option.group) {
                    list = list.child(div().text_size(px(11.)).text_color(th.muted).px(px(8.)).py(px(6.)).child(option.group.clone()));
                }
                prior_group = option.group.clone();
                let select = binding.downgrade();
                let hover = binding.downgrade();
                let row_measure = binding.downgrade();
                let checked = option.value_text() == value_to_string(&effective_props.modelValue);
                list = list.child(div().id(index).role(Role::ListBoxOption).aria_selected(checked).aria_label(option.label.clone())
                    .flex().items_center().gap(px(8.)).px(px(8.)).py(px(7.)).rounded(px(4.))
                    .text_color(th.text).when(active == index as i32, |el| el.bg(th.hover).aria_active_descendant())
                    .when(option.disabled, |el| el.opacity(0.5)).when(!option.disabled, |el| el.cursor_pointer())
                    .children(super::Icon::native_icon(&option.icon, 14., th.muted))
                    .child(div().flex_1().min_w_0().flex().flex_col().gap(px(2.)).child(option.label.clone())
                        .when(!option.description.is_empty(), |el| el.child(div().text_size(px(11.)).text_color(th.muted).child(option.description.clone()))))
                    .children(super::Icon::native_icon(&option.trailing_icon, 14., th.muted))
                    .when(checked, |el| el.children(super::Icon::native_icon("check", 14., th.accent)))
                    .on_hover(move |hovered, _, cx| { if *hovered { let _ = hover.update(cx, |this, cx| {
                        if select_options_from_values(&this.props.options).get(index).is_some_and(|option| !option.disabled) {
                            this.state.active_index = index as i32; cx.notify();
                        }
                    }); } })
                    .on_click(move |_, window, cx| { let _ = select.update(cx, |this, cx| this.select(index, window, cx)); })
                    .child(canvas(move |bounds, _, cx| { let _ = row_measure.update(cx, |this, _| { if let Some(row) = this.option_bounds.get_mut(index) { *row = bounds; } }); }, |_, (), _, _| {}).absolute().inset_0()));
            }
            let measure_menu = binding.downgrade();
            let outside = binding.downgrade();
            let menu_content = div().relative().w(px(width)).h(px(height))
                .child(super::ScrollArea::ScrollArea::new("scroll", super::ScrollArea::Props::default(), list).track_scroll(&scroll))
                .child(canvas(move |bounds, window, cx| { let _ = measure_menu.update(cx, |this, cx| {
                    if this.menu != bounds { this.menu = bounds; cx.notify(); }
                    if this.center_pending {
                        if let Some(row) = usize::try_from(this.state.active_index).ok().and_then(|index| this.option_bounds.get(index)) {
                            if row.size.height > px(0.) {
                                let viewport = this.scroll.bounds();
                                let offset = this.scroll.offset();
                                let target = offset.y + viewport.size.height / 2. - (row.center().y - viewport.top());
                                this.scroll.set_offset(point(offset.x, target.clamp(-this.scroll.max_offset().y, px(0.))));
                                this.center_pending = false; window.refresh();
                            }
                        }
                    }
                }); }, |_, (), _, _| {}).absolute().inset_0());
            let menu = super::Menu::NativeMenu::new("menu", super::Menu::Props { role: Value::String("listbox".into()), register: true }, menu_content)
                .on_dismiss(move |window, cx| { let _ = outside.update(cx, |this, cx| this.close(false, window, cx)); });
            root = root.child(deferred(anchored().position(point(px(left), px(top))).anchor(Anchor::TopLeft).child(menu)).with_priority(200));
        }
        root.children(self.content)
    }
}

pub fn selected_index_for(props: &Props, options: &[SelectOptionData]) -> i32 {
    let current = match &props.modelValue {
        Value::Null => String::new(),
        value => value_to_string(value),
    };
    options
        .iter()
        .position(|option| option.value_text() == current)
        .map(|index| index as i32)
        .unwrap_or(-1)
}

/// `setOptionRef`: tracks whether an option row element is mounted.
pub fn set_option_ref(index: usize, mounted: bool) -> Option<usize> {
    mounted.then_some(index)
}

/// `centerActiveOption`: computes scrollTop that centers the active option inside the menu viewport.
pub fn center_active_option(
    option_top: f64,
    option_height: f64,
    menu_height: f64,
    scroll_height: f64,
) -> f64 {
    let max_scroll = (scroll_height - menu_height).max(0.0);
    let desired = option_top - (menu_height - option_height) / 2.0;
    desired.clamp(0.0, max_scroll)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn props() -> Props {
        Props {
            modelValue: json!("b"),
            options: vec![
                json!({ "value": "a", "label": "Alpha", "group": "Main" }),
                json!({ "value": "b", "label": "Beta", "group": "Main", "description": "Second" }),
                json!({ "value": "c", "label": "Gamma", "disabled": true }),
            ],
            placeholder: "Pick".into(),
            size: "md".into(),
            disabled: false,
            error: false,
        }
    }

    fn no_space(_: &str, fallback: f64) -> f64 {
        fallback
    }

    #[core::prelude::v1::test]
    fn parses_options_and_derives_labels_and_classes() {
        let props = props();
        let options = select_options_from_values(&props.options);
        assert_eq!(options.len(), 3);
        assert_eq!(options[1].description, "Second");
        assert!(options[2].disabled);
        let state = SelectState::new("list");
        assert_eq!(selected_index_for(&props, &options), 1);
        assert_eq!(state.display_label(&props), "Beta");
        assert!(state.has_selected_option(&props));
        assert!(state.has_descriptions(&props));
        assert_eq!(state.root_class_attr(&props), "ui-select ui-select--md");
        assert_eq!(
            state.option_classes(&props, &options, 1),
            vec!["ui-select__option", "is-selected", "ui-select__option--with-description"]
        );
        assert!(state.is_group_start(&options, 0));
        assert!(!state.is_group_start(&options, 1));
    }

    #[core::prelude::v1::test]
    fn open_close_scroll_lock_and_focus() {
        let props = props();
        let mut state = SelectState::new("list");
        assert!(state.open_menu(&props, &no_space));
        assert!(state.open);
        assert_eq!(state.active_index, 1);
        assert!(state.scroll_lock_attached);
        assert!(!state.open_menu(&props, &no_space));
        assert!(state.close_menu(true));
        assert!(!state.open);
        assert!(!state.scroll_lock_attached);
        assert!(state.take_trigger_focus());
        assert!(!state.take_trigger_focus());
        let disabled = Props { disabled: true, ..props.clone() };
        assert!(!state.open_menu(&disabled, &no_space));
        assert!(state.toggle_menu(&props, &no_space));
        assert!(state.open);
        assert!(!state.toggle_menu(&props, &no_space));
        assert!(!state.open);
    }

    #[core::prelude::v1::test]
    fn keyboard_navigation_skips_disabled_and_selects() {
        let props = props();
        let mut state = SelectState::new("list");
        let mut emitted = None;
        assert!(state.on_keydown(&props, "ArrowDown", &no_space, |_| {}).prevented);
        assert!(state.open);
        assert_eq!(state.active_index, 0);
        assert!(state.on_keydown(&props, "ArrowDown", &no_space, |_| {}).prevented);
        assert_eq!(state.active_index, 1);
        assert!(state.on_keydown(&props, "End", &no_space, |_| {}).prevented);
        assert_eq!(state.active_index, 1);
        assert!(state.on_keydown(&props, "Home", &no_space, |_| {}).prevented);
        assert_eq!(state.active_index, 0);
        assert!(state.on_keydown(&props, "Enter", &no_space, |value| emitted = Some(value)).prevented);
        assert_eq!(emitted, Some(json!("a")));
        assert!(!state.open);
        assert!(state.on_keydown(&props, "Escape", &no_space, |_| {}).prevented == false);
        assert!(state.on_keydown(&props, " ", &no_space, |_| {}).prevented);
        assert!(state.open);
        assert_eq!(state.on_keydown(&props, "PageDown", &no_space, |_| {}).prevented, true);
        assert_eq!(state.on_keydown(&props, "Tab", &no_space, |_| {}).prevented, false);
        assert!(!state.open);
    }

    #[core::prelude::v1::test]
    fn positioning_uses_layout_and_descriptions_min_width() {
        let props = props();
        let mut state = SelectState::new("list");
        state.open_menu(&props, &no_space);
        let layout = state.position_menu(
            &props,
            SelectMenuAnchor { top: 100.0, bottom: 130.0, left: 10.0, width: 200.0 },
            200.0,
            600.0,
            400.0,
        );
        assert!(!layout.flip_up);
        assert_eq!(state.menu_style_value("width"), Some("360px"));
        assert_eq!(state.menu_style_value("left"), Some("10px"));
        assert_eq!(state.menu_style_value("top"), Some("134px"));
    }

    #[core::prelude::v1::test]
    fn touch_gesture_keeps_scroll_locked_until_release_after_dismissal() {
        let mut state = SelectState::new("list");
        state.open_menu(&props(), &no_space);
        assert!(state.on_document_pointer_down(false));
        assert!(!state.open);
        assert!(state.scroll_lock_attached);
        assert!(state.on_wheel_or_touch(true, true, false));
        assert!(!state.on_wheel_or_touch(false, true, false));
        assert!(!state.on_document_pointer_up());
        assert!(!state.scroll_lock_attached);
        assert!(!state.on_wheel_or_touch(true, true, false));
    }

    #[core::prelude::v1::test]
    fn pointer_and_focus_lifecycle_handles_gesture_lock() {
        let props = props();
        let mut state = SelectState::new("list");
        state.open_menu(&props, &no_space);
        assert!(!state.on_document_pointer_down(true));
        assert!(state.open);
        assert!(state.on_document_pointer_down(false));
        assert!(!state.open);
        assert!(state.gesture_lock);
        state.open_menu(&props, &no_space);
        state.on_menu_pointer_down();
        assert!(state.on_document_pointer_up());
        assert!(state.take_trigger_focus());
        assert!(state.gesture_in_menu == false);
        assert!(state.on_focus_out(false, false));
        assert!(!state.open);
        state.open_menu(&props, &no_space);
        state.gesture_in_menu = true;
        assert!(!state.on_focus_out(false, false));
        assert!(state.open);
        state.gesture_in_menu = false;
        assert!(!state.on_focus_out(false, true));
        assert!(state.on_focus_out(false, false));
        assert!(!state.open);
        assert!(!state.on_document_scroll(true));
        state.open = true;
        assert!(!state.on_document_scroll(true));
        assert!(state.on_document_scroll(false));
        assert!(state.on_window_resize());
        assert!(state.on_wheel_or_touch(false, true, false));
        assert!(!state.on_wheel_or_touch(false, true, true));
        assert!(state.on_wheel_or_touch(false, false, false));
    }
}
