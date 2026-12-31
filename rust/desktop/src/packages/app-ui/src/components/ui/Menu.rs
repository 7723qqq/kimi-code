//! Port of `packages/app-ui/src/components/ui/Menu.vue` (39 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;
use crate::packages::app_ui::src::composables::menu_stack::MenuStack;

pub const TS_SOURCE: &str = "packages/app-ui/src/components/ui/Menu.vue";
pub const TS_LINES: usize = 39;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, PartialEq)]
pub struct Props {
    pub role: Value,
    pub register: bool,
}

impl Default for Props {
    fn default() -> Self {
        Self { role: Value::String("menu".into()), register: true }
    }
}

impl Props {
    pub fn role_name(&self) -> &str {
        self.role.as_str().unwrap_or("menu")
    }

    pub fn classes(&self) -> &'static str {
        "ui-menu"
    }

    #[track_caller]
    pub fn menu_el(&self, content: impl IntoElement) -> AnyElement {
        NativeMenu::new(ElementId::CodeLocation(*std::panic::Location::caller()), self.clone(), content).into_any_element()
    }
}

#[derive(Clone)]
struct NativeMenuSurface {
    id: EntityId,
    window: WindowId,
    bounds: Bounds<Pixels>,
}

#[derive(Default)]
struct NativeMenuRegistry(std::rc::Rc<std::cell::RefCell<Vec<NativeMenuSurface>>>);
impl Global for NativeMenuRegistry {}

pub(crate) struct NativeMenuLease {
    registry: std::rc::Rc<std::cell::RefCell<Vec<NativeMenuSurface>>>,
    id: EntityId,
    window: WindowId,
}

impl NativeMenuLease {
    pub(crate) fn new(id: EntityId, window: &Window, cx: &mut App) -> Self {
        if !cx.has_global::<NativeMenuRegistry>() { cx.set_global(NativeMenuRegistry::default()); }
        Self { registry: cx.global::<NativeMenuRegistry>().0.clone(), id, window: window.window_handle().window_id() }
    }

    pub(crate) fn measure(&self, bounds: Bounds<Pixels>, register: bool) {
        let mut registry = self.registry.borrow_mut();
        let existing = registry.iter().position(|surface| surface.id == self.id);
        if !register {
            if let Some(index) = existing { registry.remove(index); }
        } else if let Some(index) = existing { registry[index].bounds = bounds; }
        else { registry.push(NativeMenuSurface { id: self.id, window: self.window, bounds }); }
    }
}

impl Drop for NativeMenuLease {
    fn drop(&mut self) { self.registry.borrow_mut().retain(|surface| surface.id != self.id); }
}

pub(crate) fn native_menu_suppresses(anchor: Bounds<Pixels>, window: &Window, cx: &App) -> bool {
    if !cx.has_global::<NativeMenuRegistry>() { return false; }
    let registry = cx.global::<NativeMenuRegistry>().0.borrow();
    let surfaces: Vec<_> = registry.iter().filter(|surface| surface.window == window.window_handle().window_id()).collect();
    !surfaces.is_empty() && !surfaces.iter().any(|surface| surface.bounds.contains(&anchor.center()))
}

struct NativeMenuState {
    lease: NativeMenuLease,
    focus: FocusHandle,
    previous_focus: Option<FocusHandle>,
    restore: bool,
}

#[derive(IntoElement)]
pub struct NativeMenu {
    id: ElementId,
    props: Props,
    content: AnyElement,
    on_dismiss: Option<super::Button::ActionCallback>,
    focus_on_open: bool,
}

impl NativeMenu {
    pub fn new(id: impl Into<ElementId>, props: Props, content: impl IntoElement) -> Self {
        Self { id: id.into(), props, content: content.into_any_element(), on_dismiss: None, focus_on_open: false }
    }
    pub fn on_dismiss(mut self, callback: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_dismiss = Some(std::rc::Rc::new(callback)); self
    }
    pub fn focus_on_open(mut self, enabled: bool) -> Self { self.focus_on_open = enabled; self }
}

impl RenderOnce for NativeMenu {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = window.use_keyed_state(self.id.clone(), cx, |window, cx| {
            let focus = cx.focus_handle();
            let previous_focus = window.focused(cx);
            if self.focus_on_open {
                let focus = focus.clone();
                window.on_next_frame(move |window, cx| { window.focus(&focus, cx); window.focus_next(cx); });
            }
            NativeMenuState { lease: NativeMenuLease::new(cx.entity_id(), window, cx), focus, previous_focus, restore: false }
        });
        let focus = state.read(cx).focus.clone();
        let measured = state.downgrade();
        let register = self.props.register;
        let dismiss = self.on_dismiss;
        let outside = dismiss.clone();
        let dismissed = state.downgrade();
        let keyboard = state.downgrade();
        let th = theme();
        div().id(self.id).role(if self.props.role_name() == "listbox" { Role::ListBox } else { Role::Menu })
            .track_focus(&focus).tab_group().tab_index(0).tab_stop(false)
            .flex().flex_col().min_w(px(160.)).p(px(4.)).rounded(px(8.)).border_1().border_color(th.line)
            .bg(th.raised).text_color(th.text).shadow_lg().occlude().child(self.content)
            .on_mouse_down_out(move |_, window, cx| {
                if let Some(callback) = &outside { callback(window, cx); }
                let _ = dismissed.update(cx, |this, _| { this.restore = false; });
            })
            .on_key_down(move |event, window, cx| {
                match event.keystroke.key.as_str() {
                    "down" => { window.focus_next(cx); window.prevent_default(); cx.stop_propagation(); }
                    "up" => { window.focus_prev(cx); window.prevent_default(); cx.stop_propagation(); }
                    "escape" => {
                        let previous = keyboard.read_with(cx, |this, _| this.previous_focus.clone()).ok().flatten();
                        if let Some(previous) = previous { window.focus(&previous, cx); }
                        if let Some(callback) = &dismiss { callback(window, cx); }
                        window.prevent_default(); cx.stop_propagation();
                    }
                    _ => {}
                }
            })
            .child(canvas(move |bounds, _, cx| {
                let _ = measured.update(cx, |this, _| { this.lease.measure(bounds, register); });
            }, |_, (), _, _| {}).absolute().inset_0())
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MenuRegistration {
    pub token: Option<u64>,
    pub mounted: bool,
}

impl MenuRegistration {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn mount<T>(&mut self, props: &Props, stack: &mut MenuStack<T>, surface: Option<T>, has_element: bool) -> Option<u64> {
        self.mounted = true;
        if let Some(token) = self.token.take() { stack.release_menu_surface(token); }
        if !props.register || !has_element { return None; }
        let Some(surface) = surface else { return None; };
        let token = stack.register_menu_surface(surface);
        self.token = Some(token);
        Some(token)
    }

    pub fn unmount<T>(&mut self, stack: &mut MenuStack<T>) -> bool {
        self.mounted = false;
        match self.token.take() {
            Some(token) => stack.release_menu_surface(token),
            None => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn registers_and_releases_menu_surface() {
        let mut stack: MenuStack<&str> = MenuStack::new();
        let mut registration = MenuRegistration::new();
        let props = Props::default();
        let token = registration.mount(&props, &mut stack, Some("surface"), true).unwrap();
        assert_eq!(stack.open_menu_count(), 1);
        assert!(registration.unmount(&mut stack));
        assert_eq!(stack.open_menu_count(), 0);
        assert_eq!(registration.token, None);
        assert!(!registration.unmount(&mut stack));
        assert!(stack.release_token(token) == false);
    }

    #[core::prelude::v1::test]
    fn skips_registration_when_disabled_or_no_element() {
        let mut stack: MenuStack<&str> = MenuStack::new();
        let mut registration = MenuRegistration::new();
        let disabled = Props { register: false, ..Props::default() };
        assert_eq!(registration.mount(&disabled, &mut stack, Some("surface"), true), None);
        assert!(registration.mounted);
        assert_eq!(registration.unmount(&mut stack), false);
        let enabled = Props::default();
        assert_eq!(registration.mount(&enabled, &mut stack, Some("surface"), false), None);
        assert_eq!(stack.open_menu_count(), 0);
        let props = Props { role: Value::String("listbox".into()), register: true };
        assert_eq!(props.role_name(), "listbox");
        assert_eq!(props.classes(), "ui-menu");
    }
}
