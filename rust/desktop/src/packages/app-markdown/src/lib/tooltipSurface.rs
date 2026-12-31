//! Port of `packages/app-markdown/src/lib/tooltipSurface.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use std::rc::Rc;
use std::cell::RefCell;

pub const TS_SOURCE: &str = "packages/app-markdown/src/lib/tooltipSurface.ts";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TooltipDomEventKind { PointerMove, MouseOut, FocusIn, FocusOut, Click }

#[derive(Clone, Debug, PartialEq)]
pub enum TooltipDomEvent {
    PointerMove { target: Option<u64>, client_x: f64, client_y: f64, synthetic: bool },
    MouseOut { target: Option<u64>, related: Option<u64> },
    FocusIn { target: Option<u64>, focus_visible: bool },
    FocusOut { target: Option<u64> },
    Click,
    Resize,
    MenuOpen(bool),
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TooltipRect { pub left: f64, pub top: f64, pub width: f64, pub height: f64, pub bottom: f64 }

pub type TooltipDocCallback = Box<dyn FnMut(&mut dyn TooltipHost, TooltipDomEvent)>;
pub type TooltipVoidCallback = Box<dyn FnMut(&mut dyn TooltipHost)>;
pub type TooltipBoolCallback = Box<dyn FnMut(&mut dyn TooltipHost, bool)>;

/// Host surface for the tooltip DOM. The desktop renderer provides the
/// implementation backed by DOM nodes; tests use an in-memory host.
pub trait TooltipHost {
    fn ensure_pointer_tracking(&mut self) {}
    fn has_document(&self) -> bool { true }
    fn has_style(&mut self, style_id: &str) -> bool;
    fn append_style(&mut self, style_id: &str, style_text: &str);
    fn create_bubble(&mut self, bubble_class: &str) -> Option<u64>;
    fn append_to_body(&mut self, bubble: u64);
    fn set_attribute(&mut self, bubble: u64, name: &str, value: &str);
    fn add_document_listener(&mut self, kind: TooltipDomEventKind, callback: TooltipDocCallback);
    fn add_window_resize_listener(&mut self, callback: TooltipVoidCallback);
    fn watch_any_menu_open(&mut self, callback: TooltipBoolCallback);

    fn set_text(&mut self, bubble: u64, text: &str);
    fn set_style_property(&mut self, bubble: u64, property: &str, value: &str);
    fn add_class(&mut self, bubble: u64, class_name: &str);
    fn remove_class(&mut self, bubble: u64, class_name: &str);
    fn element_connected(&mut self, element: u64) -> bool;
    fn closest_tip_owner(&mut self, target: u64) -> Option<u64>;
    fn contains(&mut self, ancestor: u64, node: u64) -> bool;
    fn bounding_rect(&mut self, element: u64) -> TooltipRect;
    fn offset_size(&mut self, element: u64) -> (f64, f64);
    fn viewport_size(&mut self) -> (f64, f64);
    fn computed_token_px(&mut self, name: &str) -> Option<f64>;
    fn read_tip_text(&mut self, element: u64) -> Option<String>;
    fn element_matches_focus_visible(&mut self, element: u64) -> bool;
    fn any_menu_open(&mut self) -> bool;
    fn set_timeout(&mut self, delay_ms: u64, callback: TooltipVoidCallback) -> u64;
    fn clear_timeout(&mut self, timer: u64);
}

#[derive(Default)]
pub struct DesktopTooltipHost {
    pub next_id: u64,
    pub styles: std::collections::BTreeSet<String>,
    pub active_timers: std::collections::BTreeSet<u64>,
    pub menu_open: bool,
}

impl TooltipHost for DesktopTooltipHost {
    fn has_document(&self) -> bool { false }
    fn has_style(&mut self, style_id: &str) -> bool { self.styles.contains(style_id) }
    fn append_style(&mut self, style_id: &str, _style_text: &str) { self.styles.insert(style_id.to_string()); }
    fn create_bubble(&mut self, _bubble_class: &str) -> Option<u64> {
        self.next_id += 1;
        Some(self.next_id)
    }
    fn append_to_body(&mut self, _bubble: u64) {}
    fn set_attribute(&mut self, _bubble: u64, _name: &str, _value: &str) {}
    fn add_document_listener(&mut self, _kind: TooltipDomEventKind, _callback: TooltipDocCallback) {}
    fn add_window_resize_listener(&mut self, _callback: TooltipVoidCallback) {}
    fn watch_any_menu_open(&mut self, _callback: TooltipBoolCallback) {}
    fn set_text(&mut self, _bubble: u64, _text: &str) {}
    fn set_style_property(&mut self, _bubble: u64, _property: &str, _value: &str) {}
    fn add_class(&mut self, _bubble: u64, _class_name: &str) {}
    fn remove_class(&mut self, _bubble: u64, _class_name: &str) {}
    fn element_connected(&mut self, _element: u64) -> bool { false }
    fn closest_tip_owner(&mut self, _target: u64) -> Option<u64> { None }
    fn contains(&mut self, _ancestor: u64, _node: u64) -> bool { false }
    fn bounding_rect(&mut self, _element: u64) -> TooltipRect { TooltipRect::default() }
    fn offset_size(&mut self, _element: u64) -> (f64, f64) { (0.0, 0.0) }
    fn viewport_size(&mut self) -> (f64, f64) { (0.0, 0.0) }
    fn computed_token_px(&mut self, _name: &str) -> Option<f64> { None }
    fn read_tip_text(&mut self, _element: u64) -> Option<String> { None }
    fn element_matches_focus_visible(&mut self, _element: u64) -> bool { false }
    fn any_menu_open(&mut self) -> bool { self.menu_open }
    fn set_timeout(&mut self, _delay_ms: u64, _callback: TooltipVoidCallback) -> u64 {
        self.next_id += 1;
        self.active_timers.insert(self.next_id);
        self.next_id
    }
    fn clear_timeout(&mut self, timer: u64) {
        self.active_timers.remove(&timer);
    }
}

pub struct TooltipSurfaceOptions {
    pub started: bool,
    pub style_id: String,
    pub style_text: String,
    pub bubble_class: String,
    pub on_pointer_move: Box<dyn FnMut(&mut dyn TooltipHost, TooltipDomEvent)>,
    pub on_mouseout: Box<dyn FnMut(&mut dyn TooltipHost, TooltipDomEvent)>,
    pub on_focusin: Box<dyn FnMut(&mut dyn TooltipHost, TooltipDomEvent)>,
    pub on_focusout: Box<dyn FnMut(&mut dyn TooltipHost, TooltipDomEvent)>,
    pub hide: Box<dyn FnMut(&mut dyn TooltipHost)>,
}

pub fn mount_tooltip_surface(options: TooltipSurfaceOptions, host: &mut dyn TooltipHost) -> Option<u64> {
    if options.started || !host.has_document() { return None; }
    host.ensure_pointer_tracking();
    if !host.has_style(&options.style_id) {
        host.append_style(&options.style_id, &options.style_text);
    }
    let bubble = host.create_bubble(&options.bubble_class)?;
    host.set_attribute(bubble, "aria-hidden", "true");

    let mut on_pointer_move = options.on_pointer_move;
    host.add_document_listener(
        TooltipDomEventKind::PointerMove,
        Box::new(move |host, event| on_pointer_move(host, event)),
    );
    let mut on_mouseout = options.on_mouseout;
    host.add_document_listener(
        TooltipDomEventKind::MouseOut,
        Box::new(move |host, event| on_mouseout(host, event)),
    );
    let mut on_focusin = options.on_focusin;
    host.add_document_listener(
        TooltipDomEventKind::FocusIn,
        Box::new(move |host, event| on_focusin(host, event)),
    );
    let mut on_focusout = options.on_focusout;
    host.add_document_listener(
        TooltipDomEventKind::FocusOut,
        Box::new(move |host, event| on_focusout(host, event)),
    );
    let hide = Rc::new(RefCell::new(options.hide));
    let resize_hide = hide.clone();
    host.add_window_resize_listener(Box::new(move |host| (resize_hide.borrow_mut())(host)));
    host.watch_any_menu_open(Box::new(move |host, open| {
        if open { (hide.borrow_mut())(host); }
    }));
    Some(bubble)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    pub struct FakeHost {
        pub styles: HashMap<String, String>,
        pub attrs: HashMap<u64, HashMap<String, String>>,
        pub body: Vec<u64>,
        pub doc_listeners: HashMap<TooltipDomEventKind, Vec<TooltipDocCallback>>,
        pub resize_listeners: Vec<TooltipVoidCallback>,
        pub menu_listeners: Vec<TooltipBoolCallback>,
        pub next: u64,
        pub pointer_tracking: usize,
        pub bubble_class: String,
    }
    impl FakeHost {
        pub fn new() -> Self {
            Self { styles: HashMap::new(), attrs: HashMap::new(), body: vec![], doc_listeners: HashMap::new(), resize_listeners: vec![], menu_listeners: vec![], next: 100, pointer_tracking: 0, bubble_class: String::new() }
        }
        pub fn dispatch(&mut self, kind: TooltipDomEventKind, event: TooltipDomEvent) {
            let mut list = self.doc_listeners.remove(&kind).unwrap_or_default();
            for callback in list.iter_mut() { callback(self, event.clone()); }
            self.doc_listeners.insert(kind, list);
        }
        pub fn resize(&mut self) { let mut list = std::mem::take(&mut self.resize_listeners); for callback in list.iter_mut() { callback(self); } self.resize_listeners = list; }
        pub fn menu(&mut self, open: bool) { let mut list = std::mem::take(&mut self.menu_listeners); for callback in list.iter_mut() { callback(self, open); } self.menu_listeners = list; }
    }
    impl TooltipHost for FakeHost {
        fn ensure_pointer_tracking(&mut self) { self.pointer_tracking += 1; }
        fn has_style(&mut self, style_id: &str) -> bool { self.styles.contains_key(style_id) }
        fn append_style(&mut self, style_id: &str, style_text: &str) { self.styles.insert(style_id.into(), style_text.into()); }
        fn create_bubble(&mut self, bubble_class: &str) -> Option<u64> {
            self.next += 1;
            self.bubble_class = format!("ui-tip-surface {bubble_class}");
            self.attrs.insert(self.next, HashMap::new());
            Some(self.next)
        }
        fn append_to_body(&mut self, bubble: u64) { self.body.push(bubble); }
        fn set_attribute(&mut self, bubble: u64, name: &str, value: &str) { self.attrs.entry(bubble).or_default().insert(name.into(), value.into()); }
        fn add_document_listener(&mut self, kind: TooltipDomEventKind, callback: TooltipDocCallback) { self.doc_listeners.entry(kind).or_default().push(callback); }
        fn add_window_resize_listener(&mut self, callback: TooltipVoidCallback) { self.resize_listeners.push(callback); }
        fn watch_any_menu_open(&mut self, callback: TooltipBoolCallback) { self.menu_listeners.push(callback); }
        fn set_text(&mut self, _: u64, _: &str) {}
        fn set_style_property(&mut self, _: u64, _: &str, _: &str) {}
        fn add_class(&mut self, _: u64, _: &str) {}
        fn remove_class(&mut self, _: u64, _: &str) {}
        fn element_connected(&mut self, _: u64) -> bool { true }
        fn closest_tip_owner(&mut self, _: u64) -> Option<u64> { None }
        fn contains(&mut self, _: u64, _: u64) -> bool { false }
        fn bounding_rect(&mut self, _: u64) -> TooltipRect { TooltipRect::default() }
        fn offset_size(&mut self, _: u64) -> (f64, f64) { (0.0, 0.0) }
        fn viewport_size(&mut self) -> (f64, f64) { (0.0, 0.0) }
        fn computed_token_px(&mut self, _: &str) -> Option<f64> { None }
        fn read_tip_text(&mut self, _: u64) -> Option<String> { None }
        fn element_matches_focus_visible(&mut self, _: u64) -> bool { false }
        fn any_menu_open(&mut self) -> bool { false }
        fn set_timeout(&mut self, _: u64, _: TooltipVoidCallback) -> u64 { 0 }
        fn clear_timeout(&mut self, _: u64) {}
    }

    #[core::prelude::v1::test]
    fn mounts_once_and_wires_listeners() {
        let mut host = FakeHost::new();
        let calls = Rc::new(RefCell::new(Vec::<String>::new()));
        let c = calls.clone();
        let opts = TooltipSurfaceOptions {
            started: false,
            style_id: "style".into(),
            style_text: "css".into(),
            bubble_class: "bubble".into(),
            on_pointer_move: Box::new({ let c = calls.clone(); move |_, _| c.borrow_mut().push("move".into()) }),
            on_mouseout: Box::new({ let c = calls.clone(); move |_, _| c.borrow_mut().push("out".into()) }),
            on_focusin: Box::new({ let c = calls.clone(); move |_, _| c.borrow_mut().push("in".into()) }),
            on_focusout: Box::new({ let c = calls.clone(); move |_, _| c.borrow_mut().push("focusout".into()) }),
            hide: Box::new({ let c = c.clone(); move |_| c.borrow_mut().push("hide".into()) }),
        };
        let bubble = mount_tooltip_surface(opts, &mut host).unwrap();
        assert_eq!(host.pointer_tracking, 1);
        assert_eq!(host.styles["style"], "css");
        assert_eq!(host.bubble_class, "ui-tip-surface bubble");
        assert_eq!(host.attrs[&bubble]["aria-hidden"], "true");
        host.dispatch(TooltipDomEventKind::PointerMove, TooltipDomEvent::PointerMove { target: None, client_x: 0.0, client_y: 0.0, synthetic: false });
        host.dispatch(TooltipDomEventKind::MouseOut, TooltipDomEvent::MouseOut { target: None, related: None });
        host.dispatch(TooltipDomEventKind::FocusIn, TooltipDomEvent::FocusIn { target: None, focus_visible: true });
        host.dispatch(TooltipDomEventKind::FocusOut, TooltipDomEvent::FocusOut { target: None });
        host.resize();
        host.menu(false);
        host.menu(true);
        assert_eq!(*calls.borrow(), vec!["move", "out", "in", "focusout", "hide", "hide"]);
        let again = TooltipSurfaceOptions {
            started: true, style_id: "style".into(), style_text: "css".into(), bubble_class: "bubble".into(),
            on_pointer_move: Box::new(|_, _| {}), on_mouseout: Box::new(|_, _| {}), on_focusin: Box::new(|_, _| {}), on_focusout: Box::new(|_, _| {}), hide: Box::new(|_| {}),
        };
        assert!(mount_tooltip_surface(again, &mut host).is_none());
    }
}