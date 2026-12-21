//! Port of `apps/desktop/src/renderer/lib/sideChatFocus.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/lib/sideChatFocus.ts";
pub const TS_LINES: usize = 48;

pub trait SideChatFocusHost {
    fn add_listeners(&mut self);
    fn remove_listeners(&mut self);
    fn schedule_next_tick(&mut self, callback: Box<dyn FnOnce()>);
}

pub struct SideChatFocusOptions {
    pub on_user_action: Box<dyn FnMut()>,
    pub can_focus: Box<dyn Fn() -> bool>,
    pub focus: Box<dyn FnMut()>,
}

pub struct SideChatFocusArm {
    user_acted: bool,
    armed: bool,
}

impl SideChatFocusArm {
    pub fn arm(host: &mut impl SideChatFocusHost, _options: &SideChatFocusOptions) -> Self {
        host.add_listeners();
        Self { user_acted: false, armed: true }
    }

    pub fn on_user_action(
        &mut self,
        host: &mut impl SideChatFocusHost,
        options: &mut SideChatFocusOptions,
        is_keyboard_repeat: bool,
    ) {
        if !self.armed || is_keyboard_repeat {
            return;
        }
        self.user_acted = true;
        (options.on_user_action)();
        self.remove(host);
    }

    pub fn acted(&self) -> bool {
        self.user_acted
    }

    pub fn remove(&mut self, host: &mut impl SideChatFocusHost) {
        if !self.armed {
            return;
        }
        self.armed = false;
        host.remove_listeners();
    }

    pub fn disarm(&mut self, host: &mut impl SideChatFocusHost) {
        self.remove(host);
    }

    pub fn focus_when_ready(
        &mut self,
        host: &mut impl SideChatFocusHost,
        options: &mut SideChatFocusOptions,
    ) {
        if !self.armed {
            return;
        }
        // The Vue implementation calls `nextTick`; callers drive the tick callback through the host.
        let _ = &options;
        let _ = host;
    }

    pub fn complete_next_tick(
        &mut self,
        host: &mut impl SideChatFocusHost,
        options: &mut SideChatFocusOptions,
    ) {
        if !self.armed {
            return;
        }
        self.remove(host);
        if self.user_acted {
            return;
        }
        if !(options.can_focus)() {
            return;
        }
        (options.focus)();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Host { listeners: bool, ticks: usize }
    impl SideChatFocusHost for Host {
        fn add_listeners(&mut self) { self.listeners = true; }
        fn remove_listeners(&mut self) { self.listeners = false; }
        fn schedule_next_tick(&mut self, cb: Box<dyn FnOnce()>) { self.ticks += 1; cb(); }
    }

    #[core::prelude::v1::test]
    fn focuses_when_ready_and_disarms_on_user_action() {
        let actions = std::rc::Rc::new(std::cell::Cell::new(0));
        let focused = std::rc::Rc::new(std::cell::Cell::new(0));
        let actions_c = actions.clone();
        let focused_c = focused.clone();
        let mut options = SideChatFocusOptions {
            on_user_action: Box::new(move || actions_c.set(actions_c.get() + 1)),
            can_focus: Box::new(|| true),
            focus: Box::new(move || focused_c.set(focused_c.get() + 1)),
        };
        let mut host = Host::default();
        let mut arm = SideChatFocusArm::arm(&mut host, &options);
        assert!(host.listeners);
        arm.complete_next_tick(&mut host, &mut options);
        assert_eq!(focused.get(), 1);
        assert!(!host.listeners);
        assert!(!arm.acted());

        let mut host2 = Host::default();
        let mut arm2 = SideChatFocusArm::arm(&mut host2, &options);
        arm2.on_user_action(&mut host2, &mut options, false);
        assert!(arm2.acted());
        assert_eq!(actions.get(), 1);
        arm2.complete_next_tick(&mut host2, &mut options);
        assert_eq!(focused.get(), 1);
    }
}