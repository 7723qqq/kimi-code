//! Port of `packages/app-ui/src/components/ui/Dialog.vue` (267 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;
use crate::packages::app_ui::src::composables::dialog_stack::DialogStack;

pub const TS_SOURCE: &str = "packages/app-ui/src/components/ui/Dialog.vue";
pub const TS_LINES: usize = 267;

pub const TS_FUNCTIONS: &[&str] = &[
    "close",
    "focusables",
    "resolveInitialFocus",
    "onKeydown",
    "onOverlayKeydown",
    "onWindowKeydown",
    "onOverlayMouseDown",
    "onOverlayClick",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub const FOCUSABLE_SELECTOR: &str =
    "a[href], button:not([disabled]), textarea:not([disabled]), input:not([disabled]), select:not([disabled]), [tabindex]:not([tabindex=\"-1\"])";

#[derive(Clone, Debug, PartialEq)]
pub struct Props {
    pub open: bool,
    pub title: String,
    pub ariaLabel: String,
    pub description: String,
    pub closeOnOverlay: bool,
    pub closeOnEsc: bool,
    pub forwardEsc: bool,
    pub size: String,
    pub panelClass: String,
    pub panelStyle: Value,
    pub height: String,
    pub padded: bool,
    pub hideClose: bool,
    pub level: String,
    pub initialFocus: Value,
    pub focusOnOpen: bool,
    pub topmost: bool,
}

impl Default for Props {
    fn default() -> Self {
        Self {
            open: false,
            title: String::new(),
            ariaLabel: String::new(),
            description: String::new(),
            closeOnOverlay: true,
            closeOnEsc: true,
            forwardEsc: false,
            size: "md".to_string(),
            panelClass: String::new(),
            panelStyle: Value::Null,
            height: "auto".to_string(),
            padded: true,
            hideClose: false,
            level: "raised".to_string(),
            initialFocus: Value::Null,
            focusOnOpen: true,
            topmost: false,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DialogKeyResult {
    pub prevented: bool,
    pub stop_propagation: bool,
    pub close: bool,
    pub focus: Option<DialogFocusTarget>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DialogFocusTarget {
    FirstFocusable,
    LastFocusable,
    Panel,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DialogInitialFocus {
    None,
    Selector(String),
    Callback,
    Element,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DialogState {
    pub dialog_id: u64,
    pub open: bool,
    pub previously_focused: Option<String>,
    pub overlay_mouse_down: bool,
    pub window_listener_attached: bool,
    pub focus_pending: bool,
}

impl Default for DialogState {
    fn default() -> Self {
        Self::new(1)
    }
}

impl DialogState {
    pub fn new(dialog_id: u64) -> Self {
        Self {
            dialog_id,
            open: false,
            previously_focused: None,
            overlay_mouse_down: false,
            window_listener_attached: true,
            focus_pending: false,
        }
    }

    pub fn is_top(&self, stack: &DialogStack<u64>) -> bool {
        stack.top_dialog_id() == Some(&self.dialog_id)
    }

    pub fn close(&self, emit_update_open: impl FnOnce(bool), emit_close: impl FnOnce()) {
        emit_update_open(false);
        emit_close();
    }

    pub fn sync_open(
        &mut self,
        props: &Props,
        stack: &mut DialogStack<u64>,
        previously_focused: Option<String>,
    ) {
        if props.open && !self.open {
            self.open = true;
            stack.push_dialog_with_priority(self.dialog_id, props.topmost);
            self.previously_focused = previously_focused;
            self.focus_pending = props.focusOnOpen;
        } else if !props.open && self.open {
            self.open = false;
            stack.remove_dialog(&self.dialog_id);
            self.focus_pending = false;
        }
    }

    pub fn resolve_initial_focus(&self, props: &Props, selector_result: Option<String>, callback_result: Option<String>, inside_panel: bool) -> Option<String> {
        match initial_focus_mode(&props.initialFocus) {
            DialogInitialFocus::None => None,
            DialogInitialFocus::Callback => callback_result,
            DialogInitialFocus::Selector(_) => selector_result,
            DialogInitialFocus::Element => inside_panel.then(|| "initial-focus".to_string()),
        }
    }

    pub fn finish_open_focus(
        &mut self,
        props: &Props,
        selector_result: Option<String>,
        callback_result: Option<String>,
        inside_panel: bool,
        first_focusable: Option<String>,
        panel_focusable: bool,
    ) -> Option<String> {
        if !self.focus_pending || !props.open {
            self.focus_pending = false;
            return None;
        }
        self.focus_pending = false;
        let initial = self.resolve_initial_focus(props, selector_result, callback_result, inside_panel);
        initial
            .or(first_focusable)
            .or_else(|| panel_focusable.then(|| "panel".to_string()))
    }

    pub fn on_keydown(
        &self,
        props: &Props,
        stack: &DialogStack<u64>,
        key: &str,
        shift: bool,
        focusables: &[String],
        active_inside: bool,
        active_is_first: bool,
        active_is_last: bool,
        active_is_panel: bool,
    ) -> DialogKeyResult {
        if !props.open || !self.is_top(stack) {
            return DialogKeyResult::default();
        }
        if key == "Escape" {
            if props.forwardEsc {
                return DialogKeyResult::default();
            }
            return DialogKeyResult {
                prevented: true,
                stop_propagation: true,
                close: props.closeOnEsc,
                focus: None,
            };
        }
        if key != "Tab" {
            return DialogKeyResult::default();
        }
        let first = focusables.first();
        let last = focusables.last();
        if first.is_none() || last.is_none() {
            return DialogKeyResult {
                prevented: true,
                stop_propagation: false,
                close: false,
                focus: Some(DialogFocusTarget::Panel),
            };
        }
        if !active_inside {
            return DialogKeyResult {
                prevented: true,
                stop_propagation: false,
                close: false,
                focus: Some(if shift { DialogFocusTarget::LastFocusable } else { DialogFocusTarget::FirstFocusable }),
            };
        }
        if shift && (active_is_first || active_is_panel) {
            return DialogKeyResult {
                prevented: true,
                stop_propagation: false,
                close: false,
                focus: Some(DialogFocusTarget::LastFocusable),
            };
        }
        if !shift && active_is_last {
            return DialogKeyResult {
                prevented: true,
                stop_propagation: false,
                close: false,
                focus: Some(DialogFocusTarget::FirstFocusable),
            };
        }
        DialogKeyResult::default()
    }

    pub fn on_overlay_keydown(
        &self,
        props: &Props,
        stack: &DialogStack<u64>,
        key: &str,
        shift: bool,
        focusables: &[String],
        active_inside: bool,
        active_is_first: bool,
        active_is_last: bool,
        active_is_panel: bool,
    ) -> DialogKeyResult {
        self.on_keydown(props, stack, key, shift, focusables, active_inside, active_is_first, active_is_last, active_is_panel)
    }

    pub fn on_window_keydown(
        &self,
        props: &Props,
        stack: &DialogStack<u64>,
        target_inside_overlay: bool,
        key: &str,
        shift: bool,
        focusables: &[String],
        active_inside: bool,
        active_is_first: bool,
        active_is_last: bool,
        active_is_panel: bool,
    ) -> DialogKeyResult {
        if target_inside_overlay {
            return DialogKeyResult::default();
        }
        self.on_keydown(props, stack, key, shift, focusables, active_inside, active_is_first, active_is_last, active_is_panel)
    }

    pub fn on_overlay_mousedown(&mut self, is_current_target: bool) {
        self.overlay_mouse_down = is_current_target;
    }

    pub fn on_overlay_click(&mut self, props: &Props, is_current_target: bool, emit_update_open: impl FnOnce(bool), emit_close: impl FnOnce()) -> bool {
        let should_close = props.closeOnOverlay && self.overlay_mouse_down && is_current_target;
        self.overlay_mouse_down = false;
        if should_close {
            self.close(emit_update_open, emit_close);
            true
        } else {
            false
        }
    }

    pub fn restore_focus_target(&mut self, props: &Props, connected: bool) -> Option<String> {
        if props.open {
            return None;
        }
        let previous = self.previously_focused.take()?;
        connected.then_some(previous)
    }

    pub fn on_before_unmount(&mut self, props: &Props, stack: &mut DialogStack<u64>, restore_connected: bool) -> Option<String> {
        self.window_listener_attached = false;
        if props.open {
            stack.remove_dialog(&self.dialog_id);
            self.open = false;
            if restore_connected {
                return self.previously_focused.take();
            }
            self.previously_focused = None;
        }
        None
    }

    pub fn dialog_el(
        &self,
        props: &Props,
        title: impl IntoElement,
        content: impl IntoElement,
    ) -> AnyElement {
        NativeDialog::new(("dialog", self.dialog_id as usize), props.clone(), content).head(title).into_any_element()
    }
}

#[derive(Clone)]
struct NativeFocusEntry {
    id: EntityId,
    window: WindowId,
    focus: FocusHandle,
    order: u64,
    enabled: bool,
    selectors: Vec<String>,
}

#[derive(Default)]
struct NativeFocusRegistry {
    entries: std::rc::Rc<std::cell::RefCell<Vec<NativeFocusEntry>>>,
    order: std::rc::Rc<std::cell::Cell<u64>>,
}
impl Global for NativeFocusRegistry {}

struct NativeFocusLease {
    entries: std::rc::Rc<std::cell::RefCell<Vec<NativeFocusEntry>>>,
    order: std::rc::Rc<std::cell::Cell<u64>>,
    id: EntityId,
}

impl Drop for NativeFocusLease {
    fn drop(&mut self) { self.entries.borrow_mut().retain(|entry| entry.id != self.id); }
}

pub(crate) fn native_focus_selectors(id: &ElementId, kind: &str, extra: &[String]) -> Vec<String> {
    let mut selectors = vec![kind.into(), "[tabindex]".into()];
    if let ElementId::Name(name) = id { selectors.push(format!("#{name}")); selectors.push(name.to_string()); }
    selectors.extend(extra.iter().cloned()); selectors
}

#[derive(IntoElement)]
pub(crate) struct NativeFocusRegistration {
    id: ElementId,
    focus: FocusHandle,
    enabled: bool,
    selectors: Vec<String>,
}

impl NativeFocusRegistration {
    pub(crate) fn new(id: impl Into<ElementId>, focus: &FocusHandle, enabled: bool) -> Self {
        Self { id: id.into(), focus: focus.clone(), enabled, selectors: Vec::new() }
    }

    pub(crate) fn selectors(mut self, selectors: impl IntoIterator<Item = String>) -> Self {
        self.selectors = selectors.into_iter().collect(); self
    }
}

impl RenderOnce for NativeFocusRegistration {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        if !cx.has_global::<NativeFocusRegistry>() { cx.set_global(NativeFocusRegistry::default()); }
        let registry = cx.global::<NativeFocusRegistry>();
        let entries = registry.entries.clone();
        let order = registry.order.clone();
        let lease = window.use_keyed_state(self.id, cx, |_, cx| NativeFocusLease { entries, order, id: cx.entity_id() });
        let focus = self.focus;
        let window_id = window.window_handle().window_id();
        let enabled = self.enabled;
        let selectors = self.selectors;
        canvas(move |_, _, cx| {
            lease.update(cx, |lease, _| {
                let order = lease.order.get().wrapping_add(1);
                lease.order.set(order);
                let mut entries = lease.entries.borrow_mut();
                if let Some(entry) = entries.iter_mut().find(|entry| entry.id == lease.id) {
                    entry.focus = focus.clone(); entry.enabled = enabled; entry.order = order; entry.selectors = selectors.clone();
                } else {
                    entries.push(NativeFocusEntry { id: lease.id, window: window_id, focus: focus.clone(), enabled, order, selectors: selectors.clone() });
                }
            });
        }, |_, (), _, _| {}).absolute().size_0()
    }
}

fn native_focus_order(panel: &FocusHandle, window: &Window, cx: &App) -> Vec<FocusHandle> {
    if !cx.has_global::<NativeFocusRegistry>() { return Vec::new(); }
    let registry = cx.global::<NativeFocusRegistry>();
    let entries = registry.entries.borrow();
    let mut matching: Vec<_> = entries.iter().filter(|entry| entry.enabled
        && entry.window == window.window_handle().window_id() && entry.focus.is_rendered(window)
        && panel.contains(&entry.focus, window)).collect();
    matching.sort_by_key(|entry| (entry.focus.tab_index, entry.order));
    matching.into_iter().map(|entry| entry.focus.clone()).collect()
}

pub type NativeFocusResolver = std::rc::Rc<dyn Fn(&mut Window, &mut App) -> Option<FocusHandle>>;
pub type NativePanelStyle = std::rc::Rc<dyn Fn(gpui_kit::Stateful<Div>) -> gpui_kit::Stateful<Div>>;

type NativeResourceMap<T> = std::rc::Rc<std::cell::RefCell<std::collections::HashMap<String, (u64, T)>>>;

#[derive(Default)]
struct NativeDialogResources {
    focuses: NativeResourceMap<NativeFocusResolver>,
    classes: NativeResourceMap<NativePanelStyle>,
    generation: u64,
}
impl Global for NativeDialogResources {}

#[must_use]
pub struct NativeDialogRegistration { release: Option<Box<dyn FnOnce()>> }
impl Drop for NativeDialogRegistration {
    fn drop(&mut self) { if let Some(release) = self.release.take() { release(); } }
}

fn native_register_resource<T: 'static>(map: NativeResourceMap<T>, key: String, generation: u64, value: T) -> NativeDialogRegistration {
    map.borrow_mut().insert(key.clone(), (generation, value));
    NativeDialogRegistration { release: Some(Box::new(move || {
        let current = map.borrow().get(&key).is_some_and(|(current, _)| *current == generation);
        if current { map.borrow_mut().remove(&key); }
    })) }
}

pub fn register_native_dialog_focus(token: impl Into<String>, resolver: NativeFocusResolver, cx: &mut App) -> NativeDialogRegistration {
    if !cx.has_global::<NativeDialogResources>() { cx.set_global(NativeDialogResources::default()); }
    let resources = cx.global_mut::<NativeDialogResources>(); resources.generation = resources.generation.wrapping_add(1);
    native_register_resource(resources.focuses.clone(), token.into(), resources.generation, resolver)
}

pub fn register_native_dialog_class(name: impl Into<String>, style: NativePanelStyle, cx: &mut App) -> NativeDialogRegistration {
    if !cx.has_global::<NativeDialogResources>() { cx.set_global(NativeDialogResources::default()); }
    let resources = cx.global_mut::<NativeDialogResources>(); resources.generation = resources.generation.wrapping_add(1);
    native_register_resource(resources.classes.clone(), name.into(), resources.generation, style)
}

fn native_selector_focus(selector: &str, panel: &FocusHandle, window: &Window, cx: &App) -> Option<FocusHandle> {
    if !cx.has_global::<NativeFocusRegistry>() { return None; }
    let registry = cx.global::<NativeFocusRegistry>();
    let entries = registry.entries.borrow();
    let mut matching: Vec<_> = entries.iter().filter(|entry| entry.enabled && entry.window == window.window_handle().window_id()
        && entry.focus.is_rendered(window) && panel.contains(&entry.focus, window)
        && selector.split(',').any(|selector| entry.selectors.iter().any(|value| value == selector.trim()))).collect();
    matching.sort_by_key(|entry| entry.order);
    matching.first().map(|entry| entry.focus.clone())
}

pub fn native_panel_style_values(value: &Value) -> std::collections::BTreeMap<String, String> {
    let mut values = std::collections::BTreeMap::new();
    match value {
        Value::Array(styles) => for style in styles { values.extend(native_panel_style_values(style)); },
        Value::Object(styles) => for (key, value) in styles {
            if let Some(value) = value.as_str().map(str::to_string).or_else(|| value.as_f64().map(|value| format!("{value}px"))) {
                values.insert(key.replace('-', "").to_lowercase(), value);
            }
        },
        Value::String(styles) => for declaration in styles.split(';') {
            if let Some((key, value)) = declaration.split_once(':') { values.insert(key.trim().replace('-', "").to_lowercase(), value.trim().to_string()); }
        },
        _ => {}
    }
    values
}

fn native_panel_length(value: &str, viewport: Size<Pixels>, horizontal: bool) -> Option<f32> {
    fn split_top(value: &str, delimiter: char) -> Vec<&str> {
        let mut depth = 0usize; let mut start = 0; let mut parts = Vec::new();
        for (index, character) in value.char_indices() {
            match character { '(' => depth += 1, ')' => depth = depth.saturating_sub(1), _ => {} }
            if depth == 0 && character == delimiter { parts.push(value[start..index].trim()); start = index + character.len_utf8(); }
        }
        parts.push(value[start..].trim()); parts
    }
    let value = value.trim();
    for function in ["min", "max", "clamp"] {
        if let Some(body) = value.strip_prefix(function).and_then(|value| value.strip_prefix('(')).and_then(|value| value.strip_suffix(')')) {
            let values: Vec<_> = split_top(body, ',').into_iter().map(|value| native_panel_length(value, viewport, horizontal)).collect::<Option<_>>()?;
            return match function { "min" => values.into_iter().reduce(f32::min), "max" => values.into_iter().reduce(f32::max),
                "clamp" if values.len() == 3 => Some(values[1].min(values[2]).max(values[0])), _ => None };
        }
    }
    if let Some(body) = value.strip_prefix("calc(").and_then(|value| value.strip_suffix(')')) {
        let mut depth = 0usize;
        for (index, character) in body.char_indices().rev() {
            match character { ')' => depth += 1, '(' => depth = depth.saturating_sub(1), _ => {} }
            if depth == 0 && index > 0 && matches!(character, '+' | '-') && body.as_bytes()[index - 1].is_ascii_whitespace() {
                let left = native_panel_length(&body[..index], viewport, horizontal)?;
                let right = native_panel_length(&body[index + 1..], viewport, horizontal)?;
                return Some(if character == '+' { left + right } else { left - right });
            }
        }
        for (index, character) in body.char_indices().rev() {
            match character { ')' => depth += 1, '(' => depth = depth.saturating_sub(1), _ => {} }
            if depth == 0 && matches!(character, '*' | '/') {
                let left = native_panel_length(&body[..index], viewport, horizontal)?;
                let right = body[index + 1..].trim().parse::<f32>().ok().filter(|value| value.is_finite())?;
                return if character == '*' { Some(left * right) } else { (right != 0.).then_some(left / right) };
            }
        }
        return native_panel_length(body, viewport, horizontal);
    }
    let (number, unit) = if let Some(number) = value.strip_suffix("px") { (number, 1.) }
        else if let Some(number) = value.strip_suffix("rem") { (number, 16.) }
        else if let Some(number) = value.strip_suffix("vw") { (number, f32::from(viewport.width) / 100.) }
        else if let Some(number) = value.strip_suffix("vh") { (number, f32::from(viewport.height) / 100.) }
        else if let Some(number) = value.strip_suffix('%') { (number, f32::from(if horizontal { viewport.width } else { viewport.height }) / 100.) }
        else { (value, 1.) };
    number.trim().parse::<f32>().ok().filter(|number| number.is_finite()).map(|number| number * unit)
}

fn native_panel_styles(mut panel: gpui_kit::Stateful<Div>, props: &Props, viewport: Size<Pixels>, cx: &App) -> gpui_kit::Stateful<Div> {
    for class in props.panelClass.split_whitespace() {
        panel = match class {
            "we-panel" => panel.w(px(540.)).max_w(viewport.width),
            "pmad-panel" => panel.w(px(460.)).max_w(viewport.width),
            "wsb-panel" => panel.w(px(320.)).max_w(px((f32::from(viewport.width) - 32.).max(0.))).overflow_hidden(),
            "wce-panel" => panel.w_auto().min_w(px(256.)).max_w(px(416.0_f32.min((f32::from(viewport.width) - 32.).max(0.)))).gap(px(2.)),
            "model-switch-confirm-dialog" => panel.rounded(px(16.)),
            _ => panel,
        };
        if cx.has_global::<NativeDialogResources>() {
            let style = cx.global::<NativeDialogResources>().classes.borrow().get(class).map(|(_, style)| style.clone());
            if let Some(style) = style { panel = style(panel); }
        }
    }
    for (key, value) in native_panel_style_values(&props.panelStyle) {
        if let Some(length) = native_panel_length(&value, viewport, matches!(key.as_str(), "width" | "minwidth" | "maxwidth" | "left" | "right" | "padding" | "paddingleft" | "paddingright")) {
            panel = match key.as_str() {
                "width" => panel.w(px(length)), "minwidth" => panel.min_w(px(length)), "maxwidth" => panel.max_w(px(length)),
                "height" => panel.h(px(length)), "minheight" => panel.min_h(px(length)), "maxheight" => panel.max_h(px(length)),
                "padding" => panel.p(px(length)), "paddingtop" => panel.pt(px(length)), "paddingright" => panel.pr(px(length)),
                "paddingbottom" => panel.pb(px(length)), "paddingleft" => panel.pl(px(length)), "gap" => panel.gap(px(length)),
                "borderradius" => panel.rounded(px(length)), "borderwidth" => panel.border(px(length)),
                "top" => panel.top(px(length)), "left" => panel.left(px(length)), "right" => panel.right(px(length)), "bottom" => panel.bottom(px(length)),
                "fontsize" => panel.text_size(px(length)), "lineheight" => panel.line_height(px(length)),
                "opacity" => panel.opacity(length), _ => panel,
            };
        } else {
            panel = match (key.as_str(), value.as_str()) {
                ("width", "auto" | "max-content") => panel.w_auto(), ("height", "auto") => panel.h_auto(),
                ("overflow", "hidden") => panel.overflow_hidden(), ("display", "flex") => panel.flex(),
                ("flexdirection", "row") => panel.flex_row(), ("flexdirection", "column") => panel.flex_col(), _ => panel,
            };
        }
    }
    panel
}

#[derive(Default)]
struct NativeDialogRegistry {
    stacks: std::collections::HashMap<WindowId, DialogStack<EntityId>>,
    dialogs: Vec<(EntityId, WeakEntity<NativeDialogBinding>)>,
}
impl Global for NativeDialogRegistry {}

struct NativeDialogBinding {
    props: Props,
    id: EntityId,
    window: WindowId,
    focus: FocusHandle,
    previous: Option<FocusHandle>,
    initial_focus: Option<FocusHandle>,
    initial_focus_resolver: Option<NativeFocusResolver>,
    focus_order: Vec<FocusHandle>,
    panel_bounds: Bounds<Pixels>,
    overlay_pressed: bool,
    update_open: Option<super::Button::BoolCallback>,
    close: Option<super::Button::ActionCallback>,
}

impl NativeDialogBinding {
    fn is_top(&self, cx: &App) -> bool {
        cx.global::<NativeDialogRegistry>().stacks.get(&self.window).and_then(DialogStack::top_dialog_id) == Some(&self.id)
    }

    fn close(&self, window: &mut Window, cx: &mut App) {
        if let Some(callback) = &self.update_open { callback(false, window, cx); }
        if let Some(callback) = &self.close { callback(window, cx); }
    }

    fn focusables(&self, window: &Window, cx: &App) -> Vec<FocusHandle> {
        let mut order = self.focus_order.iter().filter(|focus| focus.is_rendered(window)).cloned().collect::<Vec<_>>();
        for focus in native_focus_order(&self.focus, window, cx) {
            if !order.contains(&focus) { order.push(focus); }
        }
        order
    }

    fn initial_target(&self, window: &mut Window, cx: &mut App) -> Option<FocusHandle> {
        let token = self.props.initialFocus.get("token").and_then(Value::as_str);
        let resolver = token.and_then(|token| cx.try_global::<NativeDialogResources>().and_then(|resources| resources.focuses.borrow().get(token).map(|(_, resolver)| resolver.clone())));
        match initial_focus_mode(&self.props.initialFocus) {
            DialogInitialFocus::Selector(selector) => native_selector_focus(&selector, &self.focus, window, cx),
            DialogInitialFocus::Callback => self.initial_focus_resolver.clone().or(resolver).and_then(|resolver| resolver(window, cx)),
            DialogInitialFocus::Element => self.initial_focus.clone().or_else(|| resolver.and_then(|resolver| resolver(window, cx)))
                .filter(|focus| focus.is_rendered(window) && self.focus.contains(focus, window)),
            DialogInitialFocus::None => self.initial_focus.clone().filter(|focus| focus.is_rendered(window) && self.focus.contains(focus, window)),
        }
    }

    fn keydown(&self, event: &KeyDownEvent, window: &mut Window, cx: &mut App) -> bool {
        if !self.props.open || !self.is_top(cx) { return false; }
        match event.keystroke.key.as_str() {
            "escape" => {
                if self.props.forwardEsc { return false; }
                if self.props.closeOnEsc { self.close(window, cx); }
            }
            "tab" => {
                let order = self.focusables(window, cx);
                let active = window.focused(cx);
                let shift = event.keystroke.modifiers.shift;
                let target = if order.is_empty() { Some(self.focus.clone()) }
                    else if let Some(index) = active.as_ref().and_then(|active| order.iter().position(|focus| focus == active)) {
                        if shift && index == 0 { order.last().cloned() }
                        else if !shift && index + 1 == order.len() { order.first().cloned() }
                        else { return false; }
                    } else if active.as_ref().is_some_and(|active| self.focus.contains(active, window)) {
                        if !shift { return false; } else { order.last().cloned() }
                    } else if shift { order.last().cloned() } else { order.first().cloned() };
                if let Some(target) = target { window.focus(&target, cx); }
            }
            _ => return false,
        }
        window.prevent_default(); cx.stop_propagation(); true
    }
}

pub fn native_interactive_focus(window: &Window, cx: &App) -> bool {
    let Some(active) = window.focused(cx) else { return false; };
    if !cx.has_global::<NativeFocusRegistry>() { return false; }
    cx.global::<NativeFocusRegistry>().entries.borrow().iter().any(|entry| entry.enabled
        && entry.window == window.window_handle().window_id() && entry.focus.is_rendered(window)
        && (entry.focus == active || entry.focus.contains(&active, window)))
}

pub fn native_open_dialog_count(window: &Window, cx: &App) -> usize {
    if !cx.has_global::<NativeDialogRegistry>() { return 0; }
    cx.global::<NativeDialogRegistry>().stacks.get(&window.window_handle().window_id()).map(DialogStack::open_dialog_count).unwrap_or(0)
}

pub fn dispatch_native_dialog_keydown(event: &KeyDownEvent, window: &mut Window, cx: &mut App) -> bool {
    if !cx.has_global::<NativeDialogRegistry>() { return false; }
    let window_id = window.window_handle().window_id();
    let registry = cx.global::<NativeDialogRegistry>();
    let top = registry.stacks.get(&window_id).and_then(DialogStack::top_dialog_id);
    let dialog = registry.dialogs.iter().find(|(id, _)| Some(id) == top).map(|(_, dialog)| dialog.clone());
    dialog.and_then(|dialog| dialog.update(cx, |dialog, cx| dialog.keydown(event, window, cx)).ok()).unwrap_or(false)
}

#[derive(IntoElement)]
pub struct NativeDialog {
    id: ElementId,
    props: Props,
    content: AnyElement,
    head: Option<AnyElement>,
    foot: Option<AnyElement>,
    initial_focus: Option<FocusHandle>,
    initial_focus_resolver: Option<NativeFocusResolver>,
    focus_order: Vec<FocusHandle>,
    update_open: Option<super::Button::BoolCallback>,
    close: Option<super::Button::ActionCallback>,
}

impl NativeDialog {
    pub fn new(id: impl Into<ElementId>, props: Props, content: impl IntoElement) -> Self {
        Self { id: id.into(), props, content: content.into_any_element(), head: None, foot: None,
            initial_focus: None, initial_focus_resolver: None, focus_order: Vec::new(), update_open: None, close: None }
    }
    pub fn head(mut self, head: impl IntoElement) -> Self { self.head = Some(head.into_any_element()); self }
    pub fn foot(mut self, foot: impl IntoElement) -> Self { self.foot = Some(foot.into_any_element()); self }
    pub fn initial_focus(mut self, focus: &FocusHandle) -> Self { self.initial_focus = Some(focus.clone()); self }
    pub fn initial_focus_resolver(mut self, resolver: impl Fn(&mut Window, &mut App) -> Option<FocusHandle> + 'static) -> Self {
        self.props.initialFocus = Value::Bool(true);
        self.initial_focus_resolver = Some(std::rc::Rc::new(resolver)); self
    }
    pub fn focus_order(mut self, focus: Vec<FocusHandle>) -> Self { self.focus_order = focus; self }
    pub fn on_update_open(mut self, callback: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self { self.update_open = Some(std::rc::Rc::new(callback)); self }
    pub fn on_close(mut self, callback: impl Fn(&mut Window, &mut App) + 'static) -> Self { self.close = Some(std::rc::Rc::new(callback)); self }
}

impl RenderOnce for NativeDialog {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let props = self.props;
        if !props.open { return div().into_any_element(); }
        if !cx.has_global::<NativeDialogRegistry>() { cx.set_global(NativeDialogRegistry::default()); }
        let binding = window.use_keyed_state(self.id.clone(), cx, |window, cx| {
            let id = cx.entity_id();
            let window_id = window.window_handle().window_id();
            let focus = cx.focus_handle();
            let previous = window.focused(cx);
            let weak = cx.weak_entity();
            let registry = cx.global_mut::<NativeDialogRegistry>();
            registry.stacks.entry(window_id).or_insert_with(DialogStack::new).push_dialog_with_priority(id, props.topmost);
            registry.dialogs.push((id, weak.clone()));
            cx.on_release_in(window, |this: &mut NativeDialogBinding, window, cx| {
                let was_top = this.is_top(cx);
                let registry = cx.global_mut::<NativeDialogRegistry>();
                registry.dialogs.retain(|(id, _)| id != &this.id);
                if let Some(stack) = registry.stacks.get_mut(&this.window) { stack.remove_dialog(&this.id); }
                registry.stacks.retain(|_, stack| stack.open_dialog_count() > 0);
                if was_top {
                    if let Some(previous) = this.previous.take().filter(|focus| focus.is_rendered(window)) { window.focus(&previous, cx); }
                }
            }).detach();
            if props.focusOnOpen {
                window.on_next_frame(move |window, cx| {
                    let _ = weak.update(cx, |this: &mut NativeDialogBinding, cx| {
                        if !this.props.open || !this.is_top(cx) { return; }
                        let target = this.initial_target(window, cx)
                            .or_else(|| this.focusables(window, cx).first().cloned()).unwrap_or_else(|| this.focus.clone());
                        window.focus(&target, cx);
                    });
                });
            }
            NativeDialogBinding { props: props.clone(), id, window: window_id, focus, previous,
                initial_focus: self.initial_focus.clone(), initial_focus_resolver: self.initial_focus_resolver.clone(), focus_order: self.focus_order.clone(), panel_bounds: Bounds::default(),
                overlay_pressed: false, update_open: None, close: None }
        });
        binding.update(cx, |this, _| { this.props = props.clone(); this.initial_focus = self.initial_focus;
            this.initial_focus_resolver = self.initial_focus_resolver;
            this.focus_order = self.focus_order; this.update_open = self.update_open; this.close = self.close; });
        let native = binding.read(cx);
        let top = native.is_top(cx);
        let focus = native.focus.clone();
        let measured = binding.downgrade();
        let keys = binding.downgrade();
        let close = binding.downgrade();
        let down = binding.downgrade();
        let up = binding.downgrade();
        let th = theme();
        let viewport = window.viewport_size();
        let mobile = viewport.width <= px(640.);
        let model_switch = props.panelClass.split_whitespace().any(|class| class == "model-switch-confirm-dialog");
        let pasted_text = props.panelClass.split_whitespace().any(|class| class == "pasted-text-dialog");
        let width: f32 = match props.size.as_str() { "sm" => 360., "lg" => 640., "xl" => 900., _ => 540. };
        let max_height = if mobile { f32::from(viewport.height) * 0.86 } else { (f32::from(viewport.height) * 0.88).min(f32::from(viewport.height) - 64.).max(0.) };
        let mut panel = div().id("panel").role(Role::Dialog).track_focus(&focus).tab_index(0).tab_stop(false)
            .aria_label(if props.ariaLabel.is_empty() { props.title.clone() } else { props.ariaLabel.clone() })
            .flex().flex_col().w(px(if mobile { f32::from(viewport.width) } else { width.min(f32::from(viewport.width) - 48.).max(0.) }))
            .max_h(px(max_height)).rounded(px(18.)).border_1().border_color(th.line)
            .bg(if props.level == "grouped" { th.bg } else { th.raised }).shadow(sheet_shadow()).overflow_hidden()
            .when(props.height == "fixed", |el| el.h(px(680.0_f32.min(max_height))))
            .on_key_down(move |event, window, cx| { let _ = keys.update(cx, |this, cx| this.keydown(event, window, cx)); });
        if self.head.is_some() || !props.title.is_empty() {
            let head = self.head.unwrap_or_else(|| div().flex_1().min_w_0().flex().flex_col().gap(px(4.))
                .child(div().text_size(px(16.)).text_color(th.text).child(props.title.clone()))
                .when(!props.description.is_empty(), |el| el.child(div().text_size(px(13.)).text_color(th.muted).child(props.description.clone())))
                .into_any_element());
            let mut header = div().flex_none().flex().items_start().gap(px(12.)).px(px(if mobile { 14. } else { 20. }))
                .py(px(13.)).border_b_1().border_color(th.line)
                .when(model_switch, |el| el.px(px(24.)).pt(px(24.)).pb(px(0.)).border_b_0()).child(head);
            if !props.hideClose {
                let locale = crate::apps::desktop::src::main::app::ui_state::initial_locale();
                let button = super::Button::NativeButton::new("close", super::Button::Props { variant: "ghost".into(), size: "xs".into(), disabled: !top, ..Default::default() },
                    super::Icon::native_icon("close", 14., th.muted).unwrap_or_else(|| div().into_any_element()))
                    .label(t(locale, "common.close")).on_click(move |window, cx| { let _ = close.update(cx, |this, cx| { if this.is_top(cx) { this.close(window, cx); } }); });
                header = header.child(button);
            }
            panel = panel.child(header);
        }
        panel = panel.child(div().id("body").flex_1().min_h_0().overflow_y_scroll().text_color(th.text)
            .when(props.padded, |el| el.p(px(if mobile { 14. } else { 22. })))
            .when(model_switch, |el| el.px(px(24.)).pt(px(16.)).pb(px(0.)))
            .when(pasted_text, |el| el.pb(px(4.))).child(self.content))
            .children(self.foot.map(|foot| div().flex_none().flex().justify_end().gap(px(8.)).p(px(if mobile { 14. } else { 22. }))
                .when(model_switch, |el| el.px(px(24.)).pt(px(16.)).pb(px(24.)).border_t_0()).child(foot)))
            .child(canvas(move |bounds, _, cx| { let _ = measured.update(cx, |this, _| { this.panel_bounds = bounds; }); }, |_, (), _, _| {}).absolute().inset_0());
        panel = native_panel_styles(panel, &props, viewport, cx);
        let overlay = div().id(self.id).absolute().top_0().left_0().w(viewport.width).h(viewport.height)
            .flex().items_center().justify_center().bg(th.scrim).occlude()
            .when(mobile, |el| el.justify_end().flex_col())
            .capture_any_mouse_down(move |event, _, cx| { let _ = down.update(cx, |this, _| { this.overlay_pressed = !this.panel_bounds.contains(&event.position); }); })
            .on_mouse_up(MouseButton::Left, move |event, window, cx| { let _ = up.update(cx, |this, cx| {
                let pressed = std::mem::take(&mut this.overlay_pressed);
                if top && this.props.closeOnOverlay && pressed && !this.panel_bounds.contains(&event.position) { this.close(window, cx); }
            }); })
            .child(panel);
        deferred(overlay).with_priority(if props.topmost { 1000 } else { 100 }).into_any_element()
    }
}

pub fn initial_focus_mode(value: &Value) -> DialogInitialFocus {
    match value {
        Value::String(selector) if !selector.is_empty() => DialogInitialFocus::Selector(selector.clone()),
        Value::String(_) => DialogInitialFocus::None,
        Value::Bool(true) => DialogInitialFocus::Callback,
        Value::Bool(false) | Value::Null => DialogInitialFocus::None,
        Value::Object(map) => match map.get("kind").and_then(Value::as_str) {
            Some("callback") => DialogInitialFocus::Callback,
            Some("element") => DialogInitialFocus::Element,
            Some("selector") => map
                .get("selector")
                .and_then(Value::as_str)
                .filter(|selector| !selector.is_empty())
                .map(|selector| DialogInitialFocus::Selector(selector.to_string()))
                .unwrap_or(DialogInitialFocus::None),
            _ => DialogInitialFocus::Element,
        },
        _ => DialogInitialFocus::Element,
    }
}

pub fn on_overlay_mouse_down(target_is_overlay: bool, dismissible: bool) -> bool {
    target_is_overlay && dismissible
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn registration_release_preserves_a_newer_owner_with_the_same_token() {
        let map: NativeResourceMap<String> = Default::default();
        let old = native_register_resource(map.clone(), "confirm".into(), 1, "old".into());
        let current = native_register_resource(map.clone(), "confirm".into(), 2, "current".into());
        drop(old);
        assert_eq!(map.borrow().get("confirm").map(|(_, value)| value.as_str()), Some("current"));
        drop(current);
        assert!(map.borrow().is_empty());
    }

    #[core::prelude::v1::test]
    fn panel_styles_merge_in_order_and_resolve_viewport_calculations() {
        let values = native_panel_style_values(&serde_json::json!([
            { "maxWidth": "min(640px, calc(100vw - 32px))", "padding": 8 },
            "padding: 12px; width: clamp(240px, 50vw, 900px)",
        ]));
        assert_eq!(values.get("padding").map(String::as_str), Some("12px"));
        let viewport = size(px(800.), px(600.));
        assert_eq!(native_panel_length(&values["maxwidth"], viewport, true), Some(640.));
        assert_eq!(native_panel_length(&values["width"], viewport, true), Some(400.));
        assert_eq!(native_panel_length("calc(100vh - 64px)", viewport, false), Some(536.));
        assert_eq!(native_panel_length("calc(20px / 0)", viewport, true), None);
    }

    fn open_props() -> Props {
        Props { open: true, ..Props::default() }
    }

    #[core::prelude::v1::test]
    fn open_close_and_focus_restoration_tracks_stack_and_previous_focus() {
        let props = Props::default();
        let mut state = DialogState::new(7);
        let mut stack: DialogStack<u64> = DialogStack::new();
        state.sync_open(&open_props(), &mut stack, Some("trigger".into()));
        assert!(state.open);
        assert!(state.is_top(&stack));
        assert_eq!(stack.open_dialog_count(), 1);
        assert!(state.focus_pending);
        let target = state.finish_open_focus(&open_props(), None, None, false, Some("first".into()), true);
        assert_eq!(target.as_deref(), Some("first"));
        assert!(!state.focus_pending);
        let mut updated = None;
        let mut closed = false;
        state.close(|value| updated = Some(value), || closed = true);
        assert_eq!(updated, Some(false));
        assert!(closed);
        state.sync_open(&props, &mut stack, None);
        assert!(!state.open);
        assert_eq!(stack.open_dialog_count(), 0);
        assert_eq!(state.restore_focus_target(&props, true).as_deref(), Some("trigger"));
        assert_eq!(state.restore_focus_target(&props, true), None);
    }

    #[core::prelude::v1::test]
    fn escape_closes_top_most_dialog_unless_forwarded_or_disabled() {
        let mut stack: DialogStack<u64> = DialogStack::new();
        let mut state = DialogState::new(1);
        let props = open_props();
        state.sync_open(&props, &mut stack, None);
        let result = state.on_keydown(&props, &stack, "Escape", false, &[], true, false, false, false);
        assert!(result.prevented && result.stop_propagation && result.close);
        let forwarded = Props { forwardEsc: true, ..props.clone() };
        assert_eq!(state.on_keydown(&forwarded, &stack, "Escape", false, &[], true, false, false, false), DialogKeyResult::default());
        let disabled = Props { closeOnEsc: false, ..props.clone() };
        let result = state.on_keydown(&disabled, &stack, "Escape", false, &[], true, false, false, false);
        assert!(result.prevented && result.stop_propagation && !result.close);
        let mut other_state = DialogState::new(2);
        other_state.open = true;
        assert_eq!(other_state.on_keydown(&props, &stack, "Escape", false, &[], true, false, false, false), DialogKeyResult::default());
    }

    #[core::prelude::v1::test]
    fn tab_traps_focus_across_edges_and_handles_empty_list() {
        let mut stack: DialogStack<u64> = DialogStack::new();
        let mut state = DialogState::new(1);
        let props = open_props();
        state.sync_open(&props, &mut stack, None);
        let focusables = vec!["first".to_string(), "last".to_string()];
        let empty = state.on_keydown(&props, &stack, "Tab", false, &[], true, false, false, false);
        assert_eq!(empty.focus, Some(DialogFocusTarget::Panel));
        let outside = state.on_keydown(&props, &stack, "Tab", true, &focusables, false, false, false, false);
        assert_eq!(outside.focus, Some(DialogFocusTarget::LastFocusable));
        let first_shift = state.on_keydown(&props, &stack, "Tab", true, &focusables, true, true, false, false);
        assert_eq!(first_shift.focus, Some(DialogFocusTarget::LastFocusable));
        let last_tab = state.on_keydown(&props, &stack, "Tab", false, &focusables, true, false, true, false);
        assert_eq!(last_tab.focus, Some(DialogFocusTarget::FirstFocusable));
        assert_eq!(state.on_keydown(&props, &stack, "a", false, &focusables, true, false, false, false), DialogKeyResult::default());
        let inside = state.on_keydown(&props, &stack, "Tab", false, &focusables, true, false, false, false);
        assert_eq!(inside.focus, None);
    }

    #[core::prelude::v1::test]
    fn overlay_mousedown_gate_closes_and_resets_flag() {
        let props = open_props();
        let mut state = DialogState::new(1);
        state.on_overlay_mousedown(true);
        let mut opened = None;
        let mut closed = false;
        assert!(state.on_overlay_click(&props, true, |value| opened = Some(value), || closed = true));
        assert_eq!(opened, Some(false));
        assert!(closed);
        assert!(!state.overlay_mouse_down);
        state.on_overlay_mousedown(false);
        assert!(!state.on_overlay_click(&props, true, |_| {}, || panic!("must not close")));
        let disabled = Props { closeOnOverlay: false, ..props };
        state.on_overlay_mousedown(true);
        assert!(!state.on_overlay_click(&disabled, true, |_| {}, || panic!("overlay close disabled")));
    }

    #[core::prelude::v1::test]
    fn initial_focus_modes_and_window_keydown_forwarding() {
        assert_eq!(initial_focus_mode(&Value::Null), DialogInitialFocus::None);
        assert_eq!(initial_focus_mode(&Value::String("#ok".into())), DialogInitialFocus::Selector("#ok".into()));
        assert_eq!(initial_focus_mode(&Value::Bool(true)), DialogInitialFocus::Callback);
        assert_eq!(initial_focus_mode(&Value::Object(serde_json::Map::new())), DialogInitialFocus::Element);
        let props = Props { initialFocus: Value::String("#ok".into()), ..open_props() };
        let mut state = DialogState::new(1);
        let mut stack: DialogStack<u64> = DialogStack::new();
        state.sync_open(&props, &mut stack, Some("prev".into()));
        let target = state.finish_open_focus(&props, Some("resolved".into()), None, false, None, true);
        assert_eq!(target.as_deref(), Some("resolved"));
        state.sync_open(&Props { open: false, ..props.clone() }, &mut stack, None);
        state.sync_open(&props, &mut stack, Some("prev".into()));
        let result = state.on_window_keydown(&props, &stack, true, "Escape", false, &[], true, false, false, false);
        assert_eq!(result, DialogKeyResult::default());
        let result = state.on_window_keydown(&props, &stack, false, "Escape", false, &[], true, false, false, false);
        assert!(result.close);
        let restored = state.on_before_unmount(&props, &mut stack, true);
        assert_eq!(restored.as_deref(), Some("prev"));
        assert!(!state.window_listener_attached);
        assert_eq!(stack.open_dialog_count(), 0);
    }
}
