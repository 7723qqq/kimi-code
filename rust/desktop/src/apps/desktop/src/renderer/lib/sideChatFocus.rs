use crate::prelude::*;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;

pub trait SideChatFocusHost: Clone + 'static {
    fn add_listeners(&mut self);
    fn remove_listeners(&mut self);
    fn schedule_next_tick(&mut self, callback: Box<dyn FnOnce()>);
    fn listener_cleanup(&self) -> Box<dyn FnMut()>;
}

#[derive(Default)]
struct DesktopFocusHostState {
    listening: bool,
    ticks_run: u64,
    callbacks: VecDeque<Box<dyn FnOnce()>>,
}

#[derive(Clone, Default)]
pub struct DesktopSideChatFocusHost(Rc<RefCell<DesktopFocusHostState>>);

impl DesktopSideChatFocusHost {
    pub fn listening(&self) -> bool { self.0.borrow().listening }

    pub fn run_next_tick(&mut self) {
        let callbacks = {
            let mut state = self.0.borrow_mut();
            state.ticks_run = state.ticks_run.saturating_add(1);
            std::mem::take(&mut state.callbacks)
        };
        for callback in callbacks { callback(); }
    }
}

impl SideChatFocusHost for DesktopSideChatFocusHost {
    fn add_listeners(&mut self) { self.0.borrow_mut().listening = true; }
    fn remove_listeners(&mut self) { self.0.borrow_mut().listening = false; }
    fn schedule_next_tick(&mut self, callback: Box<dyn FnOnce()>) {
        self.0.borrow_mut().callbacks.push_back(callback);
    }
    fn listener_cleanup(&self) -> Box<dyn FnMut()> {
        let weak = Rc::downgrade(&self.0);
        Box::new(move || { if let Some(state) = weak.upgrade() { state.borrow_mut().listening = false; } })
    }
}

pub struct SideChatFocusOptions {
    pub on_user_action: Box<dyn FnMut()>,
    pub can_focus: Box<dyn Fn() -> bool>,
    pub focus: Box<dyn FnMut()>,
}

#[derive(Default)]
struct FocusState {
    user_acted: bool,
    armed: bool,
    scheduled: bool,
}

pub struct SideChatFocusArm {
    state: Rc<RefCell<FocusState>>,
    options: Rc<RefCell<SideChatFocusOptions>>,
    remove_listeners: Box<dyn FnMut()>,
}

impl SideChatFocusArm {
    pub fn arm(host: &mut impl SideChatFocusHost, options: SideChatFocusOptions) -> Self {
        host.add_listeners();
        Self {
            state: Rc::new(RefCell::new(FocusState { armed: true, ..Default::default() })),
            options: Rc::new(RefCell::new(options)),
            remove_listeners: host.listener_cleanup(),
        }
    }

    pub fn on_user_action(&mut self, host: &mut impl SideChatFocusHost, is_keyboard_repeat: bool) {
        if !self.state.borrow().armed || is_keyboard_repeat { return; }
        self.state.borrow_mut().user_acted = true;
        (self.options.borrow_mut().on_user_action)();
        self.disarm(host);
    }

    pub fn acted(&self) -> bool { self.state.borrow().user_acted }

    pub fn disarm(&mut self, host: &mut impl SideChatFocusHost) {
        if !self.state.borrow().armed { return; }
        self.state.borrow_mut().armed = false;
        host.remove_listeners();
    }

    pub fn focus_when_ready(&mut self, host: &mut impl SideChatFocusHost) {
        {
            let mut state = self.state.borrow_mut();
            if !state.armed || state.scheduled { return; }
            state.scheduled = true;
        }
        let state = self.state.clone();
        let options = self.options.clone();
        let mut remove_listeners = host.listener_cleanup();
        host.schedule_next_tick(Box::new(move || {
            let acted = {
                let mut state = state.borrow_mut();
                if !state.armed { return; }
                state.armed = false;
                state.user_acted
            };
            remove_listeners();
            let mut options = options.borrow_mut();
            if !acted && (options.can_focus)() { (options.focus)(); }
        }));
    }
}

impl Drop for SideChatFocusArm {
    fn drop(&mut self) {
        self.state.borrow_mut().armed = false;
        (self.remove_listeners)();
    }
}

pub fn arm_side_chat_focus(host: &mut impl SideChatFocusHost, options: SideChatFocusOptions) -> SideChatFocusArm {
    SideChatFocusArm::arm(host, options)
}

#[derive(Clone, PartialEq, Eq)]
struct NativeFocusKey {
    session: Option<String>,
    tab: Option<usize>,
    sequence: u64,
}

struct NativeSideChatFocus {
    owner: WeakEntity<Desktop>,
    key: NativeFocusKey,
    host: DesktopSideChatFocusHost,
    arm: SideChatFocusArm,
    requested: Rc<Cell<bool>>,
    eligible: Rc<Cell<bool>>,
    scheduled: bool,
}

thread_local! {
    static NATIVE_FOCUS: RefCell<HashMap<EntityId, NativeSideChatFocus>> = RefCell::new(HashMap::new());
    static INTERACTIONS: RefCell<HashMap<EntityId, (WeakEntity<Desktop>, u64)>> = RefCell::new(HashMap::new());
}

fn native_key(desktop: &Desktop) -> NativeFocusKey {
    NativeFocusKey {
        session: desktop.selected.clone(),
        tab: desktop.panel_active_tab,
        sequence: desktop.panel_active_tab.and_then(|index| desktop.panel_tabs.get(index)).map(|tab| tab.seq).unwrap_or(0),
    }
}

fn native_eligible(desktop: &Desktop, window: &Window) -> bool {
    desktop.panel_open && desktop.panel_page == PanelPage::SideChat && desktop.side_loaded
        && desktop.side_agent.is_some() && desktop.side_session == desktop.selected
        && window.is_window_active() && f32::from(window.viewport_size().width) > MOBILE_MAX_W
        && !desktop.runtime_env_open && !desktop.pr_preview_modal.props.open && !desktop.quit_confirm_pending
        && !desktop.screenshot_active && desktop.media_viewer.is_none() && !desktop.search_open && !desktop.help_open
        && !super::browserOverlayDialog::browser_overlay_app_dialog_open()
        && !crate::apps::desktop::src::renderer::components::feedback::GlobalFeedbackDialog::native_global_feedback_open()
        && !crate::apps::desktop::src::renderer::components::feedback::FeedbackLogin::login_open()
}

pub fn native_interaction_version(owner: EntityId) -> u64 {
    INTERACTIONS.with_borrow(|entries| entries.get(&owner).map(|(_, version)| *version).unwrap_or(0))
}

pub fn native_side_chat_user_action(owner: EntityId, repeat: bool) {
    if !repeat { INTERACTIONS.with_borrow_mut(|entries| { if let Some((_, version)) = entries.get_mut(&owner) { *version = version.saturating_add(1); } }); }
    NATIVE_FOCUS.with_borrow_mut(|entries| {
        if let Some(entry) = entries.get_mut(&owner) { entry.arm.on_user_action(&mut entry.host, repeat); }
    });
}

impl Desktop {
    pub(crate) fn sync_native_side_chat_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let owner = cx.entity_id();
        INTERACTIONS.with_borrow_mut(|entries| { entries.retain(|_, (owner, _)| owner.upgrade().is_some()); entries.entry(owner).or_insert_with(|| (cx.weak_entity(), 0)); });
        let active = self.panel_open && self.panel_page == PanelPage::SideChat;
        let key = native_key(self);
        let eligible = native_eligible(self, window);
        let scheduled = NATIVE_FOCUS.with_borrow_mut(|entries| {
            entries.retain(|_, entry| entry.owner.upgrade().is_some());
            if !active { entries.remove(&owner); return None; }
            if entries.get(&owner).is_none_or(|entry| entry.key != key) {
                let requested = Rc::new(Cell::new(false));
                let eligible = Rc::new(Cell::new(eligible));
                let mut host = DesktopSideChatFocusHost::default();
                let action_request = requested.clone();
                let focus_request = requested.clone();
                let can_focus = eligible.clone();
                let arm = arm_side_chat_focus(&mut host, SideChatFocusOptions {
                    on_user_action: Box::new(move || action_request.set(false)),
                    can_focus: Box::new(move || can_focus.get()),
                    focus: Box::new(move || focus_request.set(true)),
                });
                entries.insert(owner, NativeSideChatFocus { owner: cx.weak_entity(), key: key.clone(), host, arm, requested, eligible, scheduled: false });
            }
            let entry = entries.get_mut(&owner)?;
            entry.eligible.set(eligible);
            if !window.is_window_active() { entry.arm.on_user_action(&mut entry.host, false); }
            if !eligible || entry.scheduled || entry.arm.acted() { return None; }
            entry.scheduled = true;
            entry.arm.focus_when_ready(&mut entry.host);
            Some((entry.host.clone(), entry.requested.clone(), entry.owner.clone(), key.clone()))
        });
        if let Some((mut host, requested, weak, key)) = scheduled {
            window.on_next_frame(move |window, cx| {
                host.run_next_tick();
                if !requested.replace(false) { return; }
                let _ = weak.update(cx, |this, cx| {
                    if native_key(this) == key && native_eligible(this, window) {
                        this.side_input.update(cx, |input, cx| input.focus(window, cx));
                    }
                });
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options(focused: Rc<Cell<usize>>) -> SideChatFocusOptions {
        SideChatFocusOptions {
            on_user_action: Box::new(|| {}),
            can_focus: Box::new(|| true),
            focus: Box::new(move || focused.set(focused.get() + 1)),
        }
    }

    #[core::prelude::v1::test]
    fn waits_for_tick_and_removes_listeners() {
        let focused = Rc::new(Cell::new(0));
        let mut host = DesktopSideChatFocusHost::default();
        let mut arm = arm_side_chat_focus(&mut host, options(focused.clone()));
        arm.focus_when_ready(&mut host);
        arm.focus_when_ready(&mut host);
        assert_eq!(focused.get(), 0);
        assert!(host.listening());
        host.run_next_tick();
        assert_eq!(focused.get(), 1);
        assert!(!host.listening());
    }

    #[core::prelude::v1::test]
    fn user_action_cancels_pending_focus_and_repeat_does_not() {
        let focused = Rc::new(Cell::new(0));
        let mut host = DesktopSideChatFocusHost::default();
        let mut arm = arm_side_chat_focus(&mut host, options(focused.clone()));
        arm.focus_when_ready(&mut host);
        arm.on_user_action(&mut host, true);
        assert!(!arm.acted());
        arm.on_user_action(&mut host, false);
        host.run_next_tick();
        assert!(arm.acted());
        assert_eq!(focused.get(), 0);
        assert!(!host.listening());
    }

    #[core::prelude::v1::test]
    fn disarm_and_drop_cancel_queued_focus() {
        let focused = Rc::new(Cell::new(0));
        let mut host = DesktopSideChatFocusHost::default();
        let mut arm = arm_side_chat_focus(&mut host, options(focused.clone()));
        arm.focus_when_ready(&mut host);
        arm.disarm(&mut host);
        drop(arm);
        host.run_next_tick();
        assert_eq!(focused.get(), 0);
        assert!(!host.listening());
    }
}
