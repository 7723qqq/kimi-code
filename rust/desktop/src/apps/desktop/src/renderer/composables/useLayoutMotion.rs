//! Port of `apps/desktop/src/renderer/composables/useLayoutMotion.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/composables/useLayoutMotion.ts";
pub const TS_LINES: usize = 66;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanelDock {
    Hidden,
    Docked,
    Expanded,
}

impl PanelDock {
    pub fn as_str(self) -> &'static str {
        match self { Self::Hidden => "hidden", Self::Docked => "docked", Self::Expanded => "expanded" }
    }
}

pub fn panel_dock(visible: bool, expanded: bool) -> PanelDock {
    if !visible { PanelDock::Hidden } else if expanded { PanelDock::Expanded } else { PanelDock::Docked }
}

pub type StartProps = &'static str;

pub trait LayoutTransition {
    fn moving(&self) -> bool;
    fn start(&mut self, element: Option<&str>, prop: StartProps);
    fn finish(&mut self);
    fn on_transition_end(&mut self, target: Option<&str>);
    fn on_stopped(&mut self, callback: Box<dyn FnOnce()>);
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MotionInputs {
    pub mobile: bool,
    pub sidebar_collapsed: bool,
    pub panel_visible: bool,
    pub panel_expanded: bool,
    pub panel_animate: bool,
    pub terminal_context: String,
    pub terminal_open: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MotionState {
    pub sidebar_collapsed: bool,
    pub dock: PanelDock,
    pub terminal_context: String,
    pub terminal_open: bool,
}

impl MotionState {
    pub fn from_inputs(input: &MotionInputs) -> Self {
        Self {
            sidebar_collapsed: input.sidebar_collapsed,
            dock: panel_dock(input.panel_visible, input.panel_expanded),
            terminal_context: input.terminal_context.clone(),
            terminal_open: input.terminal_open,
        }
    }
}

pub struct LayoutMotionController {
    pub horizontal: Box<dyn LayoutTransition>,
    pub vertical: Box<dyn LayoutTransition>,
    pub state: MotionState,
}

impl LayoutMotionController {
    pub fn new(
        initial: &MotionInputs,
        horizontal: Box<dyn LayoutTransition>,
        vertical: Box<dyn LayoutTransition>,
    ) -> Self {
        Self { horizontal, vertical, state: MotionState::from_inputs(initial) }
    }

    pub fn update_horizontal(&mut self, input: &MotionInputs, next: &MotionState, sidebar_element: Option<&str>, panel_element: Option<&str>) {
        let was_collapsed = self.state.sidebar_collapsed;
        let was_dock = self.state.dock;
        let collapsed = next.sidebar_collapsed;
        let dock = next.dock;
        if input.mobile {
            self.horizontal.finish();
        } else if dock != was_dock {
            let slides = dock != PanelDock::Expanded && was_dock != PanelDock::Expanded;
            if slides && input.panel_animate {
                self.horizontal.start(panel_element, "width");
            } else {
                self.horizontal.finish();
            }
        } else if collapsed != was_collapsed {
            self.horizontal.start(sidebar_element, "width");
        }
    }

    pub fn update_vertical(&mut self, input: &MotionInputs, next: &MotionState, terminal_element: Option<&str>) {
        let was_context = self.state.terminal_context.clone();
        let was_open = self.state.terminal_open;
        if !input.mobile && next.terminal_context == was_context && next.terminal_open != was_open {
            self.vertical.start(terminal_element, "height");
        } else {
            self.vertical.finish();
        }
    }

    pub fn apply(&mut self, input: &MotionInputs, sidebar_element: Option<&str>, panel_element: Option<&str>, terminal_element: Option<&str>) {
        let next = MotionState::from_inputs(input);
        self.update_horizontal(input, &next, sidebar_element, panel_element);
        self.update_vertical(input, &next, terminal_element);
        self.state = next;
    }

    pub fn on_transition_end(&mut self, target: Option<&str>) {
        self.horizontal.on_transition_end(target);
        self.vertical.on_transition_end(target);
    }

    pub fn layout_moving(&self) -> bool { self.horizontal.moving() }
    pub fn terminal_moving(&self) -> bool { self.vertical.moving() }

    pub fn when_layout_settled(&mut self, resolved: impl FnOnce() + 'static) -> bool {
        if !self.horizontal.moving() {
            resolved();
            return true;
        }
        self.horizontal.on_stopped(Box::new(resolved));
        false
    }
}

pub fn has_running_transition(states: &[(&str, bool)]) -> bool {
    states
        .iter()
        .any(|(play_state, pending)| *play_state == "running" || *pending)
}

pub fn same_rounded_rect(a: (f64, f64, f64, f64), b: (f64, f64, f64, f64)) -> bool {
    a.0.round() == b.0.round()
        && a.1.round() == b.1.round()
        && a.2.round() == b.2.round()
        && a.3.round() == b.3.round()
}

pub fn next_frame(callback: impl FnOnce()) {
    callback();
}

pub fn use_layout_motion(
    initial: &MotionInputs,
    horizontal: Box<dyn LayoutTransition>,
    vertical: Box<dyn LayoutTransition>,
) -> LayoutMotionController {
    LayoutMotionController::new(initial, horizontal, vertical)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Trans { moving: bool, calls: Vec<String>, stopped: Vec<Box<dyn FnOnce()>> }
    impl LayoutTransition for Trans {
        fn moving(&self) -> bool { self.moving }
        fn start(&mut self, element: Option<&str>, prop: StartProps) {
            self.calls.push(format!("start:{}:{prop}", element.unwrap_or("")));
            self.moving = true;
        }
        fn finish(&mut self) { self.calls.push("finish".into()); self.moving = false; for cb in self.stopped.drain(..) { cb(); } }
        fn on_transition_end(&mut self, target: Option<&str>) { self.calls.push(format!("end:{}", target.unwrap_or(""))); }
        fn on_stopped(&mut self, callback: Box<dyn FnOnce()>) { self.stopped.push(callback); }
    }

    #[core::prelude::v1::test]
    fn dock_and_terminal_motion_rules() {
        assert_eq!(panel_dock(false, true), PanelDock::Hidden);
        assert_eq!(panel_dock(true, true), PanelDock::Expanded);
        assert_eq!(panel_dock(true, false), PanelDock::Docked);
        let base = MotionInputs { mobile: false, sidebar_collapsed: false, panel_visible: true, panel_expanded: false, panel_animate: true, terminal_context: "a".into(), terminal_open: false };
        let mut ctrl = LayoutMotionController::new(&base, Box::new(Trans::default()), Box::new(Trans::default()));
        ctrl.apply(&MotionInputs { panel_visible: false, ..base.clone() }, Some("side"), Some("panel"), Some("term"));
        let settled = std::rc::Rc::new(std::cell::Cell::new(false));
        let s2 = settled.clone();
        assert!(!ctrl.when_layout_settled(move || s2.set(true)));
        ctrl.apply(&MotionInputs { panel_visible: true, panel_expanded: true, ..base.clone() }, Some("side"), Some("panel"), Some("term"));
        assert!(settled.get());
        ctrl.apply(&MotionInputs { terminal_open: true, ..base.clone() }, Some("side"), Some("panel"), Some("term"));
        ctrl.apply(&MotionInputs { mobile: true, terminal_context: "b".into(), ..base.clone() }, None, None, None);
        assert!(!ctrl.layout_moving());
        assert!(!ctrl.terminal_moving());
    }
}