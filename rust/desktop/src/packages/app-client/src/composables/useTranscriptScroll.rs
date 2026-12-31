//! Port of `packages/app-client/src/composables/useTranscriptScroll.ts` (338 lines).
//!
//! The TS composable is a Vue setup function: it owns the refs published from
//! the scroll controller, wires a DOM `ScrollController`/`ScrollAdapter` to the
//! transcript scroller and list, and provides the `TranscriptScrollHost`.
//! This port keeps the orchestration in [`TranscriptScroll`] - publish
//! coalescing, layout application, connection gating, aux-slot bookkeeping,
//! sync queueing, snapshot memory, the scrolling timer and the navigate/reveal
//! math - and pushes every DOM, scheduler and factory call through
//! [`TranscriptScrollHost`] / [`TranscriptRangeHost`], matching the style of the
//! other mirrors in this crate.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::cell::RefCell;
use std::rc::Rc;

use crate::packages::app_core::src::lib::transcriptScroll::anchor::AnchorPath;
use crate::packages::app_core::src::lib::transcriptScroll::intent::ScrollEventLike;
use crate::packages::app_core::src::lib::transcriptScroll::layout_model::{LayoutModel, LayoutModelOptions};
use crate::packages::app_core::src::lib::transcriptScroll::scrollController::scroll_controller_logic::{
    ScrollAlign, ScrollSnapshot,
};
use crate::packages::app_core::src::lib::transcriptScroll::scrollController::TranscriptLayout;
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useTranscriptScroll.ts";
pub const TS_LINES: usize = 338;

pub const TS_FUNCTIONS: &[&str] = &["useTranscriptScroll"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("TranscriptScrollOptions", "interface"),
    ("TranscriptScroll", "interface"),
    ("AuxEntry", "type"),
    ("TRANSCRIPT_DOCK_FADE_PX", "const"),
    ("TRANSCRIPT_FOLLOW_THRESHOLD_PX", "const"),
    ("useTranscriptScroll", "function"),
];

/// Extra bottom padding under the transcript for the dock fade.
pub const TRANSCRIPT_DOCK_FADE_PX: f64 = 48.0;
/// Distance from the bottom that still counts as following.
pub const TRANSCRIPT_FOLLOW_THRESHOLD_PX: f64 = 80.0;

/// How long the `scrolling` flag stays set after the last scroll.
const SCROLLING_CLASS_MS: u64 = 900;
/// Cap of the per-session snapshot memory.
const SNAPSHOT_LIMIT: usize = 50;

/// Aux kinds the composable registers itself (values of `AuxKind`).
const AUX_DOCK: &str = "dock";
const AUX_CONTENT: &str = "content";

/// Scroller events wired to `onInput` in `bindScroller`.
const SCROLLER_INPUT_EVENTS: &[ScrollerEvent] = &[
    ScrollerEvent::TouchEnd,
    ScrollerEvent::TouchCancel,
    ScrollerEvent::ScrollEnd,
];

/// Document events wired to `onInput` in `onMounted` / `onUnmounted`.
const DOCUMENT_INPUT_EVENTS: &[DocumentEvent] = &[DocumentEvent::PointerUp, DocumentEvent::PointerCancel];

/// An opaque DOM element handle; the host maps it to a real element.
pub type ElementHandle = u64;

/// JS number-to-string for the `${dockHeight + dockFadePx}px` style value.
fn format_js_number(value: f64) -> String {
    if value == 0.0 {
        return "0".to_string();
    }
    if value.fract() == 0.0 && value.abs() < 1e21 {
        format!("{:.0}", value)
    } else {
        format!("{}", value)
    }
}

/// `document.fonts.status`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FontsStatus {
    Loading,
    Loaded,
}

/// Scroller-level input listeners (`bindScroller`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ScrollerEvent {
    TouchEnd,
    TouchCancel,
    ScrollEnd,
}

/// Document-level input listeners (`onMounted` / `onUnmounted`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DocumentEvent {
    PointerUp,
    PointerCancel,
}

/// `TranscriptRefreshSource` from the app-core contracts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TranscriptRefreshSource {
    Scroll,
    Model,
}

/// The `ScrollState` subset the composable publishes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TranscriptControllerState {
    pub following: bool,
    pub show_jump: bool,
    pub active_row_key: Option<String>,
}

/// The values copied to the exposed refs on each publish.
#[derive(Clone, Debug, PartialEq)]
pub struct PublishedState {
    pub following: bool,
    pub show_jump: bool,
    pub active_row_key: Option<String>,
    pub dock_height: f64,
    pub scrollbar_width: f64,
}

impl Default for PublishedState {
    fn default() -> Self {
        Self {
            following: true,
            show_jump: false,
            active_row_key: None,
            dock_height: 0.0,
            scrollbar_width: 0.0,
        }
    }
}

/// `follow(options?: { smooth?: boolean })`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FollowOptions {
    pub smooth: Option<bool>,
}

/// `NavigateOptions` from the controller, typed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TranscriptNavigateOptions {
    pub align: ScrollAlign,
    pub shift: Option<f64>,
    pub smooth: bool,
}

/// `Partial<ScrollOptions>`: the data fields the caller may override. Observer,
/// frame and clock callbacks stay on the host.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TranscriptControllerOverrides {
    pub follow_threshold: Option<f64>,
    pub animation_ms: Option<f64>,
    pub supports_scroll_end: Option<bool>,
    pub reduced_motion: Option<bool>,
    pub font_scale: Option<String>,
}

/// The resolved `ScrollOptions` data handed to `createScrollController`:
/// `{ followThreshold: TRANSCRIPT_FOLLOW_THRESHOLD_PX, ...options.controller }`.
#[derive(Clone, Debug, PartialEq)]
pub struct ScrollControllerConfig {
    pub follow_threshold: f64,
    pub animation_ms: Option<f64>,
    pub supports_scroll_end: Option<bool>,
    pub reduced_motion: Option<bool>,
    pub font_scale: Option<String>,
}

impl ScrollControllerConfig {
    pub fn resolve(overrides: &TranscriptControllerOverrides) -> Self {
        Self {
            follow_threshold: overrides.follow_threshold.unwrap_or(TRANSCRIPT_FOLLOW_THRESHOLD_PX),
            animation_ms: overrides.animation_ms,
            supports_scroll_end: overrides.supports_scroll_end,
            reduced_motion: overrides.reduced_motion,
            font_scale: overrides.font_scale.clone(),
        }
    }
}

/// TS `TranscriptScrollOptions`.
pub struct TranscriptScrollOptions {
    /// `sessionId: () => string | undefined`.
    pub session_id: Rc<dyn Fn() -> Option<String>>,
    /// `touch?: () => boolean`.
    pub touch: Option<Rc<dyn Fn() -> bool>>,
    /// `dockFadePx?: number`.
    pub dock_fade_px: Option<f64>,
    /// `controller?: Partial<ScrollOptions>`.
    pub controller: TranscriptControllerOverrides,
}

impl TranscriptScrollOptions {
    pub fn new(session_id: Rc<dyn Fn() -> Option<String>>) -> Self {
        Self {
            session_id,
            touch: None,
            dock_fade_px: None,
            controller: TranscriptControllerOverrides::default(),
        }
    }
}

/// TS `AuxEntry` (module-private): one observed auxiliary element.
#[derive(Clone, Debug, PartialEq)]
pub struct AuxEntry {
    pub kind: String,
    pub el: ElementHandle,
    pub id: Option<String>,
}

/// The adapter the composable shares with the controller
/// (`createDomScrollAdapter`).
pub type SharedAdapter = Rc<dyn TranscriptScrollAdapter>;

/// Adapter surface `useTranscriptScroll` reads (`resolveAnchor`, `pathOf`).
pub trait TranscriptScrollAdapter {
    fn resolve_anchor(&self, path: &AnchorPath) -> Option<ElementHandle>;
    fn path_of(&self, el: ElementHandle) -> Option<AnchorPath>;
}

/// Controller surface `useTranscriptScroll` drives (the `createScrollController`
/// result). Emitting methods hand every state change to the sink, standing in
/// for the TS `onChange` option.
pub trait TranscriptScrollController {
    fn state(&self) -> TranscriptControllerState;
    fn observe_row(&mut self, key: &str, el: Option<ElementHandle>);
    fn observe_aux(&mut self, kind: &str, el: Option<ElementHandle>, id: Option<&str>);
    fn on_scroll(&mut self, emit: &mut Vec<TranscriptControllerState>);
    fn on_input(&mut self, event: ScrollEventLike, emit: &mut Vec<TranscriptControllerState>);
    fn sync(&mut self, emit: &mut Vec<TranscriptControllerState>);
    fn follow(&mut self, options: Option<FollowOptions>, emit: &mut Vec<TranscriptControllerState>);
    fn navigate(
        &mut self,
        path: &AnchorPath,
        options: TranscriptNavigateOptions,
        emit: &mut Vec<TranscriptControllerState>,
    ) -> bool;
    fn hold(&mut self, el: ElementHandle, ms: Option<f64>, emit: &mut Vec<TranscriptControllerState>);
    fn snapshot(&self) -> ScrollSnapshot;
    fn restore(
        &mut self,
        snapshot: Option<ScrollSnapshot>,
        defer: bool,
        emit: &mut Vec<TranscriptControllerState>,
    );
    fn dispose(&mut self);
}

/// The list handle attached through `attachList`.
pub trait TranscriptListHandle {
    fn root(&self) -> ElementHandle;
    fn apply_layout(&mut self);
    fn refresh(&mut self, source: TranscriptRefreshSource, defer: bool);
}

/// Host boundary for the browser, scheduler and factory APIs the composable
/// uses. The field/webview layer implements it.
pub trait TranscriptScrollHost {
    /// `document.fonts?.status`; `None` without a document.
    fn fonts_status(&self) -> Option<FontsStatus>;
    /// `document.fonts.ready.then(callback)`.
    fn when_fonts_ready(&mut self, callback: Box<dyn FnOnce()>);
    /// `window.matchMedia('(prefers-reduced-motion: reduce)').matches`
    /// (guarded to `false` without a window).
    fn prefers_reduced_motion(&self) -> bool;
    /// Vue `nextTick`.
    fn next_tick(&mut self, callback: Box<dyn FnOnce()>);
    /// `queueMicrotask`.
    fn queue_microtask(&mut self, callback: Box<dyn FnOnce()>);
    /// `requestAnimationFrame`; `None` when the host has no frame scheduler.
    fn request_frame(&mut self, callback: Box<dyn FnOnce()>) -> Option<u64>;
    fn cancel_frame(&mut self, handle: u64);
    fn set_timeout(&mut self, ms: u64, token: u64);
    fn clear_timeout(&mut self, token: u64);
    fn add_scroller_listener(&mut self, el: ElementHandle, event: ScrollerEvent);
    fn remove_scroller_listener(&mut self, el: ElementHandle, event: ScrollerEvent);
    fn add_document_listener(&mut self, event: DocumentEvent);
    fn remove_document_listener(&mut self, event: DocumentEvent);
    fn first_element_child(&mut self, el: ElementHandle) -> Option<ElementHandle>;
    fn set_padding_bottom(&mut self, el: ElementHandle, value: String);
    fn offset_width(&mut self, el: ElementHandle) -> f64;
    fn client_width(&mut self, el: ElementHandle) -> f64;
    fn create_dom_scroll_adapter(
        &mut self,
        scroller: ElementHandle,
        model: Rc<RefCell<LayoutModel>>,
        list: Box<dyn Fn() -> Option<ElementHandle>>,
        apply_layout: Box<dyn FnMut(TranscriptLayout)>,
    ) -> SharedAdapter;
    fn create_scroll_controller(
        &mut self,
        adapter: SharedAdapter,
        config: ScrollControllerConfig,
    ) -> Box<dyn TranscriptScrollController>;
}

/// `snapshots` map + `remember`: insertion-ordered with a 50-entry cap.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SnapshotMemory {
    entries: Vec<(String, ScrollSnapshot)>,
}

impl SnapshotMemory {
    pub fn new() -> Self {
        Self::default()
    }

    /// Re-inserting refreshes the order; the oldest entry is evicted past the
    /// limit.
    pub fn remember(&mut self, key: &str, snapshot: ScrollSnapshot) {
        self.entries.retain(|(existing, _)| existing != key);
        self.entries.push((key.to_string(), snapshot));
        while self.entries.len() > SNAPSHOT_LIMIT {
            self.entries.remove(0);
        }
    }

    pub fn get(&self, key: &str) -> Option<ScrollSnapshot> {
        self.entries
            .iter()
            .find(|(existing, _)| existing == key)
            .map(|(_, snapshot)| snapshot.clone())
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn keys(&self) -> Vec<String> {
        self.entries.iter().map(|(key, _)| key.clone()).collect()
    }
}

/// Detach handle returned by `attachList`; the token stands in for the TS
/// closure's handle identity check (`list !== handle`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ListAttachment {
    token: u64,
}

struct AttachedList {
    token: u64,
    handle: Box<dyn TranscriptListHandle>,
}

struct Shared {
    inner: RefCell<Inner>,
}

struct HostCell {
    host: RefCell<Box<dyn TranscriptScrollHost>>,
}

struct Inner {
    dock_fade_px: f64,
    touch: Option<Rc<dyn Fn() -> bool>>,
    controller_overrides: TranscriptControllerOverrides,
    model: Rc<RefCell<LayoutModel>>,
    following: bool,
    show_jump: bool,
    active_row_key: Option<String>,
    scrolling: bool,
    dock_height: f64,
    scrollbar_width: f64,
    scroller: Option<ElementHandle>,
    dock: Option<ElementHandle>,
    controller: Option<Box<dyn TranscriptScrollController>>,
    adapter: Option<SharedAdapter>,
    list: Option<AttachedList>,
    next_list_token: u64,
    rows: Vec<(String, ElementHandle)>,
    aux: Vec<(String, AuxEntry)>,
    snapshots: SnapshotMemory,
    in_layout: bool,
    quiet: bool,
    sync_queued: bool,
    scrolling_timer: Option<u64>,
    next_timer_token: u64,
    publish_frame: Option<u64>,
    published: PublishedState,
}

/// TS `TranscriptScroll`: the returned object (host plus exposed refs and
/// handlers). The host object's methods live directly on this struct.
pub struct TranscriptScroll {
    shared: Rc<Shared>,
    host: Rc<HostCell>,
}

impl TranscriptScroll {
    // --- exposed refs -----------------------------------------------------

    pub fn following(&self) -> bool {
        self.shared.inner.borrow().following
    }

    pub fn show_jump(&self) -> bool {
        self.shared.inner.borrow().show_jump
    }

    pub fn active_row_key(&self) -> Option<String> {
        self.shared.inner.borrow().active_row_key.clone()
    }

    pub fn scrolling(&self) -> bool {
        self.shared.inner.borrow().scrolling
    }

    pub fn dock_height(&self) -> f64 {
        self.shared.inner.borrow().dock_height
    }

    pub fn scrollbar_width(&self) -> f64 {
        self.shared.inner.borrow().scrollbar_width
    }

    pub fn scroller(&self) -> Option<ElementHandle> {
        self.shared.inner.borrow().scroller
    }

    pub fn dock(&self) -> Option<ElementHandle> {
        self.shared.inner.borrow().dock
    }

    pub fn model(&self) -> Rc<RefCell<LayoutModel>> {
        self.shared.inner.borrow().model.clone()
    }

    pub fn controller_state(&self) -> Option<TranscriptControllerState> {
        self.shared
            .inner
            .borrow()
            .controller
            .as_ref()
            .map(|controller| controller.state())
    }

    pub fn has_list(&self) -> bool {
        self.shared.inner.borrow().list.is_some()
    }

    // --- host object ------------------------------------------------------

    /// `touch: () => options.touch?.() === true`.
    pub fn touch(&self) -> bool {
        let touch = self.shared.inner.borrow().touch.clone();
        touch.map(|touch| touch.as_ref()()).unwrap_or(false)
    }

    /// `attachList`: returns the detach handle.
    pub fn attach_list(&self, handle: Box<dyn TranscriptListHandle>) -> ListAttachment {
        let mut inner = self.shared.inner.borrow_mut();
        inner.next_list_token += 1;
        let token = inner.next_list_token;
        inner.list = Some(AttachedList { token, handle });
        ListAttachment { token }
    }

    /// The closure `attachList` returns: only the current handle may detach,
    /// and detaching clears the controller's `content` aux slot.
    pub fn detach_list(&self, attachment: &ListAttachment) {
        {
            let mut inner = self.shared.inner.borrow_mut();
            match &inner.list {
                Some(list) if list.token == attachment.token => {}
                _ => return,
            }
            inner.list = None;
        }
        self.observe_aux(AUX_CONTENT, None, None);
    }

    /// TS `host.observeRow`.
    pub fn observe_row(&self, key: &str, el: Option<ElementHandle>) {
        {
            let mut inner = self.shared.inner.borrow_mut();
            match el {
                Some(el) => {
                    inner.rows.retain(|(existing, _)| existing != key);
                    inner.rows.push((key.to_string(), el));
                }
                None => {
                    inner.rows.retain(|(existing, _)| existing != key);
                }
            }
        }
        self.with_controller(|controller| controller.observe_row(key, el));
    }

    /// TS `host.observeAux`: slot bookkeeping, controller relay, and a queued
    /// sync when a non-content slot is removed.
    pub fn observe_aux(&self, kind: &str, el: Option<ElementHandle>, id: Option<&str>) {
        let slot_id = aux_slot(kind, id);
        {
            let mut inner = self.shared.inner.borrow_mut();
            let previous = inner
                .aux
                .iter()
                .find(|(slot, _)| slot == &slot_id)
                .map(|(_, entry)| entry.el);
            let unchanged = match (previous, el) {
                (Some(previous), Some(el)) => previous == el,
                (None, None) => true,
                _ => false,
            };
            if unchanged {
                return;
            }
            match el {
                Some(el) => {
                    inner.aux.retain(|(existing, _)| existing != &slot_id);
                    inner.aux.push((
                        slot_id,
                        AuxEntry {
                            kind: kind.to_string(),
                            el,
                            id: id.map(str::to_string),
                        },
                    ));
                }
                None => {
                    inner.aux.retain(|(existing, _)| existing != &slot_id);
                }
            }
        }
        self.with_controller(|controller| controller.observe_aux(kind, el, id));
        if el.is_none() && kind != AUX_CONTENT {
            self.queue_sync();
        }
    }

    /// TS `host.resolveAnchor`.
    pub fn resolve_anchor(&self, path: &AnchorPath) -> Option<ElementHandle> {
        let adapter = self.shared.inner.borrow().adapter.clone();
        adapter.and_then(|adapter| adapter.resolve_anchor(path))
    }

    /// TS `host.navigate`; returns whether the controller accepted it (the TS
    /// method resolves a promise either way).
    pub fn navigate(&self, path: &AnchorPath, options: TranscriptNavigateOptions) -> bool {
        let mut started = false;
        self.with_controller_emit(|controller, emit| {
            started = controller.navigate(path, options, emit);
        });
        started
    }

    /// TS `host.sync`, which is `queueSync`.
    pub fn queue_sync(&self) {
        if self.shared.inner.borrow().sync_queued {
            return;
        }
        self.shared.inner.borrow_mut().sync_queued = true;
        let shared = Rc::downgrade(&self.shared);
        let host = Rc::downgrade(&self.host);
        self.host.host.borrow_mut().next_tick(Box::new(move || {
            if let (Some(shared), Some(host)) = (shared.upgrade(), host.upgrade()) {
                let scroll = TranscriptScroll { shared, host };
                scroll.shared.inner.borrow_mut().sync_queued = false;
                scroll.sync();
            }
        }));
    }

    // --- lifecycle --------------------------------------------------------

    /// `bindScroller`.
    pub fn bind_scroller(&self, el: Option<ElementHandle>) {
        if el == self.shared.inner.borrow().scroller {
            return;
        }
        let previous = self.shared.inner.borrow().scroller;
        if let Some(previous) = previous {
            let mut host = self.host.host.borrow_mut();
            for event in SCROLLER_INPUT_EVENTS {
                host.remove_scroller_listener(previous, *event);
            }
        }
        self.shared.inner.borrow_mut().scroller = el;
        if let Some(el) = el {
            let mut host = self.host.host.borrow_mut();
            for event in SCROLLER_INPUT_EVENTS {
                host.add_scroller_listener(el, *event);
            }
        }
        self.connect(el);
    }

    /// `bindDock`.
    pub fn bind_dock(&self, el: Option<ElementHandle>) {
        if el == self.shared.inner.borrow().dock {
            return;
        }
        self.shared.inner.borrow_mut().dock = el;
        self.with_controller(|controller| controller.observe_aux(AUX_DOCK, el, None));
    }

    /// `onScroll`: flag the scrolling class for 900ms, run the controller
    /// quietly, then refresh the list.
    pub fn on_scroll(&self) {
        let token = {
            let mut inner = self.shared.inner.borrow_mut();
            inner.scrolling = true;
            let timer = inner.scrolling_timer.take();
            inner.next_timer_token += 1;
            let token = inner.next_timer_token;
            inner.scrolling_timer = Some(token);
            (timer, token)
        };
        let (timer, token) = token;
        if let Some(timer) = timer {
            self.host.host.borrow_mut().clear_timeout(timer);
        }
        self.host.host.borrow_mut().set_timeout(SCROLLING_CLASS_MS, token);
        if self.shared.inner.borrow().controller.is_none() {
            return;
        }
        self.shared.inner.borrow_mut().quiet = true;
        self.with_controller_emit(|controller, emit| controller.on_scroll(emit));
        self.shared.inner.borrow_mut().quiet = false;
        self.with_list(|list| list.refresh(TranscriptRefreshSource::Scroll, false));
    }

    /// The 900ms scrolling timer firing; stale tokens are ignored like a
    /// cleared `setTimeout`.
    pub fn on_scrolling_timer(&self, token: u64) {
        let mut inner = self.shared.inner.borrow_mut();
        if inner.scrolling_timer == Some(token) {
            inner.scrolling = false;
            inner.scrolling_timer = None;
        }
    }

    /// `onInput`.
    pub fn on_input(&self, event: ScrollEventLike) {
        self.with_controller_emit(|controller, emit| controller.on_input(event, emit));
    }

    /// `follow`.
    pub fn follow(&self, options: Option<FollowOptions>) {
        self.with_controller_emit(|controller, emit| controller.follow(options, emit));
    }

    /// `navigateToTurn`: centered navigation, smooth unless the user asked for
    /// reduced motion.
    pub fn navigate_to_turn(&self, id: &str) -> bool {
        let smooth = !self.host.host.borrow().prefers_reduced_motion();
        let path = AnchorPath {
            row: id.to_string(),
            block: None,
            child: None,
        };
        self.navigate(
            &path,
            TranscriptNavigateOptions {
                align: ScrollAlign::Center,
                shift: None,
                smooth,
            },
        )
    }

    /// `PinScrollKey` provider: hold the element in place for `ms`.
    pub fn pin_scroll(&self, el: ElementHandle, ms: Option<f64>) {
        self.with_controller_emit(|controller, emit| controller.hold(el, ms, emit));
    }

    /// `revealRange`: scroll nested containers, map the range owner to an
    /// anchor, and navigate to it with a shift that centers the range.
    pub fn reveal_range(&self, range: &TranscriptRange, range_host: &mut dyn TranscriptRangeHost) {
        let pane = self.shared.inner.borrow().scroller;
        let Some(pane) = pane else { return; };
        if self.shared.inner.borrow().controller.is_none() {
            return;
        }
        let adapter = self.shared.inner.borrow().adapter.clone();
        let Some(adapter) = adapter else { return; };
        scroll_nested_containers_to_range(
            range_host,
            range.start_parent,
            range.rects.first().copied(),
            pane,
        );
        let Some(owner) = range.start_element.or(range.start_parent) else {
            return;
        };
        let path = adapter.path_of(owner);
        let target = path.as_ref().and_then(|path| adapter.resolve_anchor(path));
        let (Some(path), Some(target)) = (path, target) else {
            return;
        };
        let rect = range
            .rects
            .first()
            .copied()
            .unwrap_or_else(|| range_host.bounding_rect(owner));
        let target_rect = range_host.bounding_rect(target);
        let pane_height = range_host.client_height(pane);
        let shift = rect.top + rect.height / 2.0 - target_rect.top - pane_height / 2.0;
        let smooth = !self.host.host.borrow().prefers_reduced_motion();
        self.navigate(
            &path,
            TranscriptNavigateOptions {
                align: ScrollAlign::Start,
                shift: Some(shift),
                smooth,
            },
        );
    }

    /// `onMounted`.
    pub fn on_mounted(&self) {
        let mut host = self.host.host.borrow_mut();
        for event in DOCUMENT_INPUT_EVENTS {
            host.add_document_listener(*event);
        }
    }

    /// `onUnmounted`: drop listeners, timer and frame, then unbind the scroller.
    pub fn on_unmounted(&self) {
        {
            let mut host = self.host.host.borrow_mut();
            for event in DOCUMENT_INPUT_EVENTS {
                host.remove_document_listener(*event);
            }
            let timer = self.shared.inner.borrow_mut().scrolling_timer.take();
            if let Some(timer) = timer {
                host.clear_timeout(timer);
            }
            let frame = self.shared.inner.borrow_mut().publish_frame.take();
            if let Some(frame) = frame {
                host.cancel_frame(frame);
            }
        }
        self.bind_scroller(None);
    }

    /// `watch(options.sessionId, ...)`: remember the previous session's live
    /// snapshot, then restore the next session's stored one (deferred).
    pub fn on_session_change(&self, next: Option<&str>, previous: Option<&str>) {
        if self.shared.inner.borrow().controller.is_none() {
            return;
        }
        if let Some(previous) = previous {
            let snapshot = {
                let inner = self.shared.inner.borrow();
                inner
                    .controller
                    .as_ref()
                    .map(|controller| controller.snapshot())
            };
            if let Some(snapshot) = snapshot {
                self.shared.inner.borrow_mut().snapshots.remember(previous, snapshot);
            }
        }
        let stored = match next {
            Some(next) => self.shared.inner.borrow().snapshots.get(next),
            None => None,
        };
        self.restore(stored, true);
    }

    // --- internals --------------------------------------------------------

    /// `sync`: relay to the controller and deliver its emits.
    fn sync(&self) {
        self.with_controller_emit(|controller, emit| controller.sync(emit));
    }

    /// `restore(snapshot, { defer })`.
    fn restore(&self, snapshot: Option<ScrollSnapshot>, defer: bool) {
        self.with_controller_emit(|controller, emit| controller.restore(snapshot, defer, emit));
    }

    /// `connect`: dispose the old controller, then (re)build the adapter and
    /// controller for the scroller, deferring while fonts load.
    fn connect(&self, el: Option<ElementHandle>) {
        {
            let mut controller = self.shared.inner.borrow_mut().controller.take();
            if let Some(controller) = &mut controller {
                controller.dispose();
            }
        }
        self.shared.inner.borrow_mut().adapter = None;
        let Some(el) = el else { return; };
        let fonts_status = self.host.host.borrow().fonts_status();
        if fonts_status == Some(FontsStatus::Loading) {
            let shared = Rc::downgrade(&self.shared);
            let host = Rc::downgrade(&self.host);
            self.host.host.borrow_mut().when_fonts_ready(Box::new(move || {
                if let (Some(shared), Some(host)) = (shared.upgrade(), host.upgrade()) {
                    let scroll = TranscriptScroll { shared, host };
                    let reconnect = {
                        let inner = scroll.shared.inner.borrow();
                        inner.scroller == Some(el) && inner.controller.is_none()
                    };
                    if reconnect {
                        scroll.connect(Some(el));
                    }
                }
            }));
            return;
        }
        let model = self.shared.inner.borrow().model.clone();
        let shared = Rc::downgrade(&self.shared);
        let list = Box::new(move || {
            shared.upgrade().and_then(|shared| {
                shared
                    .inner
                    .borrow()
                    .list
                    .as_ref()
                    .map(|list| list.handle.root())
            })
        });
        let shared = Rc::downgrade(&self.shared);
        let host = Rc::downgrade(&self.host);
        let apply_layout = Box::new(move |layout: TranscriptLayout| {
            if let (Some(shared), Some(host)) = (shared.upgrade(), host.upgrade()) {
                TranscriptScroll { shared, host }.apply_layout(layout);
            }
        });
        let adapter = self
            .host
            .host
            .borrow_mut()
            .create_dom_scroll_adapter(el, model, list, apply_layout);
        let config = ScrollControllerConfig::resolve(&self.shared.inner.borrow().controller_overrides);
        let controller = self
            .host
            .host
            .borrow_mut()
            .create_scroll_controller(adapter.clone(), config);
        {
            let mut inner = self.shared.inner.borrow_mut();
            inner.adapter = Some(adapter);
            inner.controller = Some(controller);
        }
        let rows: Vec<(String, ElementHandle)> = self.shared.inner.borrow().rows.clone();
        let aux: Vec<AuxEntry> = self
            .shared
            .inner
            .borrow()
            .aux
            .iter()
            .map(|(_, entry)| entry.clone())
            .collect();
        let dock = self.shared.inner.borrow().dock;
        self.with_controller(|controller| {
            for (key, row) in &rows {
                controller.observe_row(key, Some(*row));
            }
            for entry in &aux {
                controller.observe_aux(&entry.kind, Some(entry.el), entry.id.as_deref());
            }
            if let Some(dock) = dock {
                controller.observe_aux(AUX_DOCK, Some(dock), None);
            }
        });
        let state = self
            .shared
            .inner
            .borrow()
            .controller
            .as_ref()
            .map(|controller| controller.state());
        if let Some(state) = state {
            self.on_change(&state);
        }
    }

    /// `onChange`: copy the controller state into the published values, then
    /// schedule a publish and refresh the list unless quiet.
    fn on_change(&self, state: &TranscriptControllerState) {
        let (quiet, in_layout) = {
            let mut inner = self.shared.inner.borrow_mut();
            inner.published.following = state.following;
            inner.published.show_jump = state.show_jump;
            inner.published.active_row_key = state.active_row_key.clone();
            (inner.quiet, inner.in_layout)
        };
        self.schedule_publish();
        if quiet {
            return;
        }
        self.with_list(|list| list.refresh(TranscriptRefreshSource::Scroll, in_layout));
    }

    /// `applyLayout`: publish dock height and scrollbar width, then relay the
    /// layout to the list.
    fn apply_layout(&self, layout: TranscriptLayout) {
        self.shared.inner.borrow_mut().in_layout = true;
        let shared = Rc::downgrade(&self.shared);
        self.host.host.borrow_mut().queue_microtask(Box::new(move || {
            if let Some(shared) = shared.upgrade() {
                shared.inner.borrow_mut().in_layout = false;
            }
        }));
        let dock_height_changed = {
            let mut inner = self.shared.inner.borrow_mut();
            if layout.dockHeight != inner.published.dock_height {
                inner.published.dock_height = layout.dockHeight;
                true
            } else {
                false
            }
        };
        if dock_height_changed {
            let scroller = self.shared.inner.borrow().scroller;
            let wrap = scroller.and_then(|el| self.host.host.borrow_mut().first_element_child(el));
            if let Some(wrap) = wrap {
                let fade = self.shared.inner.borrow().dock_fade_px;
                self.host
                    .host
                    .borrow_mut()
                    .set_padding_bottom(wrap, format!("{}px", format_js_number(layout.dockHeight + fade)));
            }
            self.schedule_publish();
        }
        let scroller = self.shared.inner.borrow().scroller;
        if let Some(el) = scroller {
            let (offset, client) = {
                let mut host = self.host.host.borrow_mut();
                (host.offset_width(el), host.client_width(el))
            };
            let width = (offset - client).max(0.0);
            let width_changed = {
                let mut inner = self.shared.inner.borrow_mut();
                if width != inner.published.scrollbar_width {
                    inner.published.scrollbar_width = width;
                    true
                } else {
                    false
                }
            };
            if width_changed {
                self.schedule_publish();
            }
        }
        self.with_list(|list| list.apply_layout());
    }

    /// `publish`: cancel a pending frame and copy the published values out.
    fn publish(&self) {
        let frame = self.shared.inner.borrow_mut().publish_frame.take();
        if let Some(frame) = frame {
            self.host.host.borrow_mut().cancel_frame(frame);
        }
        let published = self.shared.inner.borrow().published.clone();
        let mut inner = self.shared.inner.borrow_mut();
        inner.following = published.following;
        inner.show_jump = published.show_jump;
        inner.active_row_key = published.active_row_key;
        inner.dock_height = published.dock_height;
        inner.scrollbar_width = published.scrollbar_width;
    }

    /// `schedulePublish`: publish now outside a layout, otherwise coalesce
    /// into one animation frame.
    fn schedule_publish(&self) {
        let in_layout = self.shared.inner.borrow().in_layout;
        if !in_layout {
            self.publish();
            return;
        }
        let has_frame = self.shared.inner.borrow().publish_frame.is_some();
        if has_frame {
            return;
        }
        let shared = Rc::downgrade(&self.shared);
        let host = Rc::downgrade(&self.host);
        let callback = Box::new(move || {
            if let (Some(shared), Some(host)) = (shared.upgrade(), host.upgrade()) {
                TranscriptScroll { shared, host }.on_publish_frame();
            }
        });
        let handle = self.host.host.borrow_mut().request_frame(callback);
        match handle {
            Some(handle) => self.shared.inner.borrow_mut().publish_frame = Some(handle),
            None => self.publish(),
        }
    }

    fn on_publish_frame(&self) {
        self.shared.inner.borrow_mut().publish_frame = None;
        self.publish();
    }

    /// Run an action on the controller without holding the state borrow, so
    /// the action may reenter the composable.
    fn with_controller(&self, action: impl FnOnce(&mut dyn TranscriptScrollController)) {
        let mut controller = self.shared.inner.borrow_mut().controller.take();
        if let Some(controller) = &mut controller {
            action(controller.as_mut());
        }
        self.shared.inner.borrow_mut().controller = controller;
    }

    /// Like [`Self::with_controller`], but delivers the controller's emits to
    /// `onChange` after the action returns.
    fn with_controller_emit(
        &self,
        action: impl FnOnce(&mut dyn TranscriptScrollController, &mut Vec<TranscriptControllerState>),
    ) {
        let mut controller = self.shared.inner.borrow_mut().controller.take();
        let mut emitted: Vec<TranscriptControllerState> = Vec::new();
        if let Some(controller) = &mut controller {
            action(controller.as_mut(), &mut emitted);
        }
        self.shared.inner.borrow_mut().controller = controller;
        for state in &emitted {
            self.on_change(state);
        }
    }

    /// Run an action on the attached list without holding the state borrow.
    fn with_list(&self, action: impl FnOnce(&mut dyn TranscriptListHandle)) {
        let mut list = self.shared.inner.borrow_mut().list.take();
        if let Some(list) = &mut list {
            action(list.handle.as_mut());
        }
        self.shared.inner.borrow_mut().list = list;
    }
}

fn aux_slot(kind: &str, id: Option<&str>) -> String {
    match id {
        Some(id) => format!("{kind}:{id}"),
        None => kind.to_string(),
    }
}

/// One client rect (`DOMRect`-like, only the fields the math uses).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TranscriptRect {
    pub top: f64,
    pub left: f64,
    pub width: f64,
    pub height: f64,
}

/// The `Range` facts `revealRange` reads.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TranscriptRange {
    /// `range.startContainer.parentElement`.
    pub start_parent: Option<ElementHandle>,
    /// `range.startContainer` when it is an `Element`.
    pub start_element: Option<ElementHandle>,
    /// `range.getClientRects()`.
    pub rects: Vec<TranscriptRect>,
}

/// The `getComputedStyle` values the nested-container fixup tests.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TranscriptComputedStyle {
    pub overflow_x: String,
    pub overflow_y: String,
}

/// DOM reads/writes for `scrollNestedContainersToRange` and `revealRange`.
pub trait TranscriptRangeHost {
    fn parent_element(&self, el: ElementHandle) -> Option<ElementHandle>;
    fn computed_style(&self, el: ElementHandle) -> TranscriptComputedStyle;
    fn scroll_height(&self, el: ElementHandle) -> f64;
    fn client_height(&self, el: ElementHandle) -> f64;
    fn scroll_width(&self, el: ElementHandle) -> f64;
    fn client_width(&self, el: ElementHandle) -> f64;
    fn bounding_rect(&self, el: ElementHandle) -> TranscriptRect;
    fn scroll_top(&self, el: ElementHandle) -> f64;
    fn set_scroll_top(&mut self, el: ElementHandle, value: f64);
    fn scroll_left(&self, el: ElementHandle) -> f64;
    fn set_scroll_left(&mut self, el: ElementHandle, value: f64);
}

#[derive(Clone, Debug, Default)]
pub struct DesktopTranscriptRangeHost {
    pub scroll_top_val: f64,
    pub scroll_left_val: f64,
}

impl TranscriptRangeHost for DesktopTranscriptRangeHost {
    fn parent_element(&self, _el: ElementHandle) -> Option<ElementHandle> { None }
    fn computed_style(&self, _el: ElementHandle) -> TranscriptComputedStyle { TranscriptComputedStyle::default() }
    fn scroll_height(&self, _el: ElementHandle) -> f64 { 0.0 }
    fn client_height(&self, _el: ElementHandle) -> f64 { 0.0 }
    fn scroll_width(&self, _el: ElementHandle) -> f64 { 0.0 }
    fn client_width(&self, _el: ElementHandle) -> f64 { 0.0 }
    fn bounding_rect(&self, _el: ElementHandle) -> TranscriptRect { TranscriptRect::default() }
    fn scroll_top(&self, _el: ElementHandle) -> f64 { self.scroll_top_val }
    fn set_scroll_top(&mut self, _el: ElementHandle, value: f64) { self.scroll_top_val = value; }
    fn scroll_left(&self, _el: ElementHandle) -> f64 { self.scroll_left_val }
    fn set_scroll_left(&mut self, _el: ElementHandle, value: f64) { self.scroll_left_val = value; }
}

/// `/(auto|scroll)/.test(overflow)`.
fn overflow_allows_scroll(overflow: &str) -> bool {
    overflow.contains("auto") || overflow.contains("scroll")
}

/// `scrollNestedContainersToRange`: walk from the range's parent up to the
/// pane, centering the range rect inside every scrollable container.
fn scroll_nested_containers_to_range(
    host: &mut dyn TranscriptRangeHost,
    start_parent: Option<ElementHandle>,
    rect: Option<TranscriptRect>,
    pane: ElementHandle,
) {
    let Some(parent) = start_parent else { return; };
    let mut node = Some(parent);
    while let Some(current) = node {
        if current == pane {
            break;
        }
        let style = host.computed_style(current);
        let can_scroll_y = overflow_allows_scroll(&style.overflow_y) && host.scroll_height(current) > host.client_height(current);
        let can_scroll_x = overflow_allows_scroll(&style.overflow_x) && host.scroll_width(current) > host.client_width(current);
        if can_scroll_y || can_scroll_x {
            let Some(rect) = rect else { return; };
            let node_rect = host.bounding_rect(current);
            if can_scroll_y {
                let top = host.scroll_top(current) + (rect.top + rect.height / 2.0) - (node_rect.top + host.client_height(current) / 2.0);
                host.set_scroll_top(current, top);
            }
            if can_scroll_x {
                let left = host.scroll_left(current) + (rect.left + rect.width / 2.0) - (node_rect.left + host.client_width(current) / 2.0);
                host.set_scroll_left(current, left);
            }
        }
        node = host.parent_element(current);
    }
}

/// `useTranscriptScroll(options)`.
pub fn use_transcript_scroll(options: TranscriptScrollOptions, host: Box<dyn TranscriptScrollHost>) -> TranscriptScroll {
    let scope = (options.session_id.as_ref())().unwrap_or_default();
    let inner = Inner {
        dock_fade_px: options.dock_fade_px.unwrap_or(TRANSCRIPT_DOCK_FADE_PX),
        touch: options.touch,
        controller_overrides: options.controller,
        model: Rc::new(RefCell::new(LayoutModel::new(LayoutModelOptions::new(scope)))),
        following: true,
        show_jump: false,
        active_row_key: None,
        scrolling: false,
        dock_height: 0.0,
        scrollbar_width: 0.0,
        scroller: None,
        dock: None,
        controller: None,
        adapter: None,
        list: None,
        next_list_token: 0,
        rows: Vec::new(),
        aux: Vec::new(),
        snapshots: SnapshotMemory::new(),
        in_layout: false,
        quiet: false,
        sync_queued: false,
        scrolling_timer: None,
        next_timer_token: 0,
        publish_frame: None,
        published: PublishedState::default(),
    };
    TranscriptScroll {
        shared: Rc::new(Shared {
            inner: RefCell::new(inner),
        }),
        host: Rc::new(HostCell {
            host: RefCell::new(host),
        }),
    }
}

pub fn useTranscriptScroll(options: TranscriptScrollOptions, host: Box<dyn TranscriptScrollHost>) -> TranscriptScroll {
    use_transcript_scroll(options, host)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::collections::{BTreeMap, HashMap};
    use std::rc::Rc;

    use crate::packages::app_core::src::lib::transcriptScroll::anchor::AnchorPath;
    use crate::packages::app_core::src::lib::transcriptScroll::intent::ScrollEventLike;
    use crate::packages::app_core::src::lib::transcriptScroll::layout_model::LayoutModel;
    use crate::packages::app_core::src::lib::transcriptScroll::scrollController::scroll_controller_logic::{
        ScrollAlign, ScrollSnapshot,
    };
    use crate::packages::app_core::src::lib::transcriptScroll::scrollController::TranscriptLayout;

    #[derive(Default)]
    struct AdapterData {
        anchors: BTreeMap<String, ElementHandle>,
        paths: BTreeMap<ElementHandle, AnchorPath>,
        apply_layout: Option<Box<dyn FnMut(TranscriptLayout)>>,
    }

    struct FakeAdapter(Rc<RefCell<AdapterData>>);

    impl TranscriptScrollAdapter for FakeAdapter {
        fn resolve_anchor(&self, path: &AnchorPath) -> Option<ElementHandle> {
            self.0.borrow().anchors.get(&path.row).copied()
        }

        fn path_of(&self, el: ElementHandle) -> Option<AnchorPath> {
            self.0.borrow().paths.get(&el).cloned()
        }
    }

    struct ControllerLog {
        disposed: usize,
        rows: Vec<(String, Option<ElementHandle>)>,
        aux: Vec<(String, Option<ElementHandle>, Option<String>)>,
        on_input: usize,
        sync: usize,
        follow: Vec<Option<FollowOptions>>,
        navigate: Vec<(AnchorPath, TranscriptNavigateOptions)>,
        holds: Vec<(ElementHandle, Option<f64>)>,
        restores: Vec<(Option<ScrollSnapshot>, bool)>,
        snapshot: ScrollSnapshot,
    }

    impl Default for ControllerLog {
        fn default() -> Self {
            Self {
                disposed: 0,
                rows: Vec::new(),
                aux: Vec::new(),
                on_input: 0,
                sync: 0,
                follow: Vec::new(),
                navigate: Vec::new(),
                holds: Vec::new(),
                restores: Vec::new(),
                snapshot: ScrollSnapshot::Follow,
            }
        }
    }

    struct FakeController {
        log: Rc<RefCell<ControllerLog>>,
        state: TranscriptControllerState,
    }

    impl TranscriptScrollController for FakeController {
        fn state(&self) -> TranscriptControllerState {
            self.state.clone()
        }

        fn observe_row(&mut self, key: &str, el: Option<ElementHandle>) {
            self.log.borrow_mut().rows.push((key.to_string(), el));
        }

        fn observe_aux(&mut self, kind: &str, el: Option<ElementHandle>, id: Option<&str>) {
            self.log
                .borrow_mut()
                .aux
                .push((kind.to_string(), el, id.map(str::to_string)));
        }

        fn on_scroll(&mut self, emit: &mut Vec<TranscriptControllerState>) {
            self.state.following = false;
            let state = self.state.clone();
            emit.push(state);
        }

        fn on_input(&mut self, _event: ScrollEventLike, emit: &mut Vec<TranscriptControllerState>) {
            self.log.borrow_mut().on_input += 1;
            let state = self.state.clone();
            emit.push(state);
        }

        fn sync(&mut self, emit: &mut Vec<TranscriptControllerState>) {
            self.log.borrow_mut().sync += 1;
            let state = self.state.clone();
            emit.push(state);
        }

        fn follow(&mut self, options: Option<FollowOptions>, emit: &mut Vec<TranscriptControllerState>) {
            self.log.borrow_mut().follow.push(options);
            let state = self.state.clone();
            emit.push(state);
        }

        fn navigate(
            &mut self,
            path: &AnchorPath,
            options: TranscriptNavigateOptions,
            emit: &mut Vec<TranscriptControllerState>,
        ) -> bool {
            self.log.borrow_mut().navigate.push((path.clone(), options));
            let state = self.state.clone();
            emit.push(state);
            true
        }

        fn hold(&mut self, el: ElementHandle, ms: Option<f64>, emit: &mut Vec<TranscriptControllerState>) {
            self.log.borrow_mut().holds.push((el, ms));
            let state = self.state.clone();
            emit.push(state);
        }

        fn snapshot(&self) -> ScrollSnapshot {
            self.log.borrow().snapshot.clone()
        }

        fn restore(
            &mut self,
            snapshot: Option<ScrollSnapshot>,
            defer: bool,
            emit: &mut Vec<TranscriptControllerState>,
        ) {
            self.log.borrow_mut().restores.push((snapshot, defer));
            if defer {
                let state = self.state.clone();
                emit.push(state);
            }
        }

        fn dispose(&mut self) {
            self.log.borrow_mut().disposed += 1;
        }
    }

    #[derive(Default)]
    struct ListLog {
        apply_layout: usize,
        refresh: Vec<(TranscriptRefreshSource, bool)>,
        root: ElementHandle,
    }

    struct FakeList {
        log: Rc<RefCell<ListLog>>,
    }

    impl TranscriptListHandle for FakeList {
        fn root(&self) -> ElementHandle {
            self.log.borrow().root
        }

        fn apply_layout(&mut self) {
            self.log.borrow_mut().apply_layout += 1;
        }

        fn refresh(&mut self, source: TranscriptRefreshSource, defer: bool) {
            self.log.borrow_mut().refresh.push((source, defer));
        }
    }

    #[derive(Default)]
    struct FakeHostShared {
        frames: Vec<(u64, Box<dyn FnOnce()>)>,
        next_frame: u64,
        cancelled_frames: Vec<u64>,
        microtasks: Vec<Box<dyn FnOnce()>>,
        ticks: Vec<Box<dyn FnOnce()>>,
        timers: Vec<(u64, u64, bool)>,
        fonts_status: Option<FontsStatus>,
        fonts_ready: Vec<Box<dyn FnOnce()>>,
        reduced_motion: bool,
        scroller_listeners: Vec<(ElementHandle, ScrollerEvent, bool)>,
        document_listeners: Vec<(DocumentEvent, bool)>,
        padding: Vec<(ElementHandle, String)>,
        first_child: Option<ElementHandle>,
        offset_width: f64,
        client_width: f64,
        adapters_created: usize,
        controllers_created: usize,
        adapter_data: Rc<RefCell<AdapterData>>,
        controller_log: Rc<RefCell<ControllerLog>>,
    }

    struct FakeHost(Rc<RefCell<FakeHostShared>>);

    impl TranscriptScrollHost for FakeHost {
        fn fonts_status(&self) -> Option<FontsStatus> {
            self.0.borrow().fonts_status
        }

        fn when_fonts_ready(&mut self, callback: Box<dyn FnOnce()>) {
            self.0.borrow_mut().fonts_ready.push(callback);
        }

        fn prefers_reduced_motion(&self) -> bool {
            self.0.borrow().reduced_motion
        }

        fn next_tick(&mut self, callback: Box<dyn FnOnce()>) {
            self.0.borrow_mut().ticks.push(callback);
        }

        fn queue_microtask(&mut self, callback: Box<dyn FnOnce()>) {
            self.0.borrow_mut().microtasks.push(callback);
        }

        fn request_frame(&mut self, callback: Box<dyn FnOnce()>) -> Option<u64> {
            let mut data = self.0.borrow_mut();
            data.next_frame += 1;
            let handle = data.next_frame;
            data.frames.push((handle, callback));
            Some(handle)
        }

        fn cancel_frame(&mut self, handle: u64) {
            let mut data = self.0.borrow_mut();
            data.cancelled_frames.push(handle);
            data.frames.retain(|(candidate, _)| *candidate != handle);
        }

        fn set_timeout(&mut self, ms: u64, token: u64) {
            self.0.borrow_mut().timers.push((ms, token, true));
        }

        fn clear_timeout(&mut self, token: u64) {
            self.0.borrow_mut().timers.push((0, token, false));
        }

        fn add_scroller_listener(&mut self, el: ElementHandle, event: ScrollerEvent) {
            self.0.borrow_mut().scroller_listeners.push((el, event, true));
        }

        fn remove_scroller_listener(&mut self, el: ElementHandle, event: ScrollerEvent) {
            self.0.borrow_mut().scroller_listeners.push((el, event, false));
        }

        fn add_document_listener(&mut self, event: DocumentEvent) {
            self.0.borrow_mut().document_listeners.push((event, true));
        }

        fn remove_document_listener(&mut self, event: DocumentEvent) {
            self.0.borrow_mut().document_listeners.push((event, false));
        }

        fn first_element_child(&mut self, _el: ElementHandle) -> Option<ElementHandle> {
            self.0.borrow().first_child
        }

        fn set_padding_bottom(&mut self, el: ElementHandle, value: String) {
            self.0.borrow_mut().padding.push((el, value));
        }

        fn offset_width(&mut self, _el: ElementHandle) -> f64 {
            self.0.borrow().offset_width
        }

        fn client_width(&mut self, _el: ElementHandle) -> f64 {
            self.0.borrow().client_width
        }

        fn create_dom_scroll_adapter(
            &mut self,
            _scroller: ElementHandle,
            _model: Rc<RefCell<LayoutModel>>,
            _list: Box<dyn Fn() -> Option<ElementHandle>>,
            apply_layout: Box<dyn FnMut(TranscriptLayout)>,
        ) -> SharedAdapter {
            let adapter_data = {
                let mut data = self.0.borrow_mut();
                data.adapters_created += 1;
                data.adapter_data.clone()
            };
            adapter_data.borrow_mut().apply_layout = Some(apply_layout);
            Rc::new(FakeAdapter(adapter_data))
        }

        fn create_scroll_controller(
            &mut self,
            _adapter: SharedAdapter,
            _config: ScrollControllerConfig,
        ) -> Box<dyn TranscriptScrollController> {
            let log = {
                let mut data = self.0.borrow_mut();
                data.controllers_created += 1;
                data.controller_log.clone()
            };
            Box::new(FakeController {
                log,
                state: TranscriptControllerState {
                    following: true,
                    show_jump: false,
                    active_row_key: None,
                },
            })
        }
    }

    fn default_options() -> TranscriptScrollOptions {
        TranscriptScrollOptions::new(Rc::new(|| Some("s1".to_string())))
    }

    fn new_scroll(options: TranscriptScrollOptions) -> (TranscriptScroll, Rc<RefCell<FakeHostShared>>) {
        let shared = Rc::new(RefCell::new(FakeHostShared::default()));
        let host = FakeHost(shared.clone());
        let scroll = use_transcript_scroll(options, Box::new(host));
        (scroll, shared)
    }

    fn controller_log(shared: &Rc<RefCell<FakeHostShared>>) -> Rc<RefCell<ControllerLog>> {
        shared.borrow().controller_log.clone()
    }

    fn adapter_data(shared: &Rc<RefCell<FakeHostShared>>) -> Rc<RefCell<AdapterData>> {
        shared.borrow().adapter_data.clone()
    }

    fn run_next_frame(shared: &Rc<RefCell<FakeHostShared>>) {
        let next = {
            let mut data = shared.borrow_mut();
            if data.frames.is_empty() {
                None
            } else {
                Some(data.frames.remove(0).1)
            }
        };
        if let Some(callback) = next {
            callback();
        }
    }

    fn run_microtasks(shared: &Rc<RefCell<FakeHostShared>>) {
        loop {
            let next = {
                let mut data = shared.borrow_mut();
                if data.microtasks.is_empty() {
                    None
                } else {
                    Some(data.microtasks.remove(0))
                }
            };
            match next {
                Some(callback) => callback(),
                None => break,
            }
        }
    }

    fn run_ticks(shared: &Rc<RefCell<FakeHostShared>>) {
        loop {
            let next = {
                let mut data = shared.borrow_mut();
                if data.ticks.is_empty() {
                    None
                } else {
                    Some(data.ticks.remove(0))
                }
            };
            match next {
                Some(callback) => callback(),
                None => break,
            }
        }
    }

    fn apply_layout(shared: &Rc<RefCell<FakeHostShared>>, layout: TranscriptLayout) {
        let adapter_data = shared.borrow().adapter_data.clone();
        let mut callback = {
            let mut adapter = adapter_data.borrow_mut();
            adapter.apply_layout.take().unwrap()
        };
        callback(layout);
        {
            let mut adapter = adapter_data.borrow_mut();
            adapter.apply_layout = Some(callback);
        }
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum RangeAxis {
        Top,
        Left,
    }

    #[derive(Default)]
    struct FakeRangeHost {
        parents: HashMap<ElementHandle, ElementHandle>,
        styles: HashMap<ElementHandle, TranscriptComputedStyle>,
        /// (scroll height, client height, scroll width, client width)
        dimensions: HashMap<ElementHandle, (f64, f64, f64, f64)>,
        rects: HashMap<ElementHandle, TranscriptRect>,
        positions: HashMap<ElementHandle, (f64, f64)>,
        writes: Vec<(ElementHandle, RangeAxis, f64)>,
    }

    impl TranscriptRangeHost for FakeRangeHost {
        fn parent_element(&self, el: ElementHandle) -> Option<ElementHandle> {
            self.parents.get(&el).copied()
        }

        fn computed_style(&self, el: ElementHandle) -> TranscriptComputedStyle {
            self.styles.get(&el).cloned().unwrap_or_default()
        }

        fn scroll_height(&self, el: ElementHandle) -> f64 {
            self.dimensions.get(&el).map(|dim| dim.0).unwrap_or(0.0)
        }

        fn client_height(&self, el: ElementHandle) -> f64 {
            self.dimensions.get(&el).map(|dim| dim.1).unwrap_or(0.0)
        }

        fn scroll_width(&self, el: ElementHandle) -> f64 {
            self.dimensions.get(&el).map(|dim| dim.2).unwrap_or(0.0)
        }

        fn client_width(&self, el: ElementHandle) -> f64 {
            self.dimensions.get(&el).map(|dim| dim.3).unwrap_or(0.0)
        }

        fn bounding_rect(&self, el: ElementHandle) -> TranscriptRect {
            self.rects.get(&el).copied().unwrap_or_default()
        }

        fn scroll_top(&self, el: ElementHandle) -> f64 {
            self.positions.get(&el).map(|position| position.0).unwrap_or(0.0)
        }

        fn set_scroll_top(&mut self, el: ElementHandle, value: f64) {
            self.positions.entry(el).or_insert((0.0, 0.0)).0 = value;
            self.writes.push((el, RangeAxis::Top, value));
        }

        fn scroll_left(&self, el: ElementHandle) -> f64 {
            self.positions.get(&el).map(|position| position.1).unwrap_or(0.0)
        }

        fn set_scroll_left(&mut self, el: ElementHandle, value: f64) {
            self.positions.entry(el).or_insert((0.0, 0.0)).1 = value;
            self.writes.push((el, RangeAxis::Left, value));
        }
    }

    #[core::prelude::v1::test]
    fn model_scope_comes_from_session_id() {
        let (scroll, _shared) = new_scroll(default_options());
        assert_eq!(scroll.model().borrow().scope(), "s1");
        let (empty, _shared) = new_scroll(TranscriptScrollOptions::new(Rc::new(|| None)));
        assert_eq!(empty.model().borrow().scope(), "");
    }

    #[core::prelude::v1::test]
    fn coalesces_publishes_during_layout() {
        let (scroll, shared) = new_scroll(default_options());
        shared.borrow_mut().first_child = Some(2);
        shared.borrow_mut().offset_width = 120.0;
        shared.borrow_mut().client_width = 100.0;
        let list_log = Rc::new(RefCell::new(ListLog::default()));
        scroll.attach_list(Box::new(FakeList { log: list_log.clone() }));
        scroll.bind_scroller(Some(1));
        // Inside a layout the dock height and scrollbar width publish through
        // one coalesced frame.
        apply_layout(&shared, TranscriptLayout { dockHeight: 30.0 });
        assert_eq!(scroll.dock_height(), 0.0);
        assert_eq!(scroll.scrollbar_width(), 0.0);
        assert_eq!(shared.borrow().frames.len(), 1);
        apply_layout(&shared, TranscriptLayout { dockHeight: 40.0 });
        assert_eq!(shared.borrow().frames.len(), 1);
        assert_eq!(
            shared.borrow().padding,
            vec![(2, "78px".to_string()), (2, "88px".to_string())]
        );
        assert_eq!(list_log.borrow().apply_layout, 2);

        run_microtasks(&shared);
        run_next_frame(&shared);
        assert_eq!(scroll.dock_height(), 40.0);
        assert_eq!(scroll.scrollbar_width(), 20.0);

        apply_layout(&shared, TranscriptLayout { dockHeight: 50.0 });
        assert_eq!(shared.borrow().frames.len(), 1);
        run_microtasks(&shared);
        run_next_frame(&shared);
        assert_eq!(scroll.dock_height(), 50.0);

        // Only a changed gutter width republishes.
        shared.borrow_mut().client_width = 110.0;
        apply_layout(&shared, TranscriptLayout { dockHeight: 50.0 });
        run_microtasks(&shared);
        run_next_frame(&shared);
        assert_eq!(scroll.scrollbar_width(), 10.0);
        let frame_count = shared.borrow().frames.len();
        apply_layout(&shared, TranscriptLayout { dockHeight: 50.0 });
        run_microtasks(&shared);
        run_next_frame(&shared);
        assert_eq!(shared.borrow().frames.len(), frame_count);
        assert_eq!(list_log.borrow().apply_layout, 5);
    }

    #[core::prelude::v1::test]
    fn aux_slots_noop_and_queue_sync_on_removal() {
        let (scroll, shared) = new_scroll(default_options());
        scroll.bind_scroller(Some(1));
        let log = controller_log(&shared);

        scroll.observe_aux("dock", Some(5), None);
        assert_eq!(log.borrow().aux.len(), 1);
        assert_eq!(log.borrow().aux[0], ("dock".to_string(), Some(5), None));
        // Same element in the same slot is a no-op.
        scroll.observe_aux("dock", Some(5), None);
        assert_eq!(log.borrow().aux.len(), 1);

        // Removing a non-content slot queues one sync.
        scroll.observe_aux("dock", None, None);
        assert_eq!(log.borrow().aux.len(), 2);
        assert_eq!(log.borrow().aux[1], ("dock".to_string(), None, None));
        assert_eq!(shared.borrow().ticks.len(), 1);
        // Already absent: no relay, no second sync.
        scroll.observe_aux("dock", None, None);
        assert_eq!(log.borrow().aux.len(), 2);
        assert_eq!(shared.borrow().ticks.len(), 1);

        // Removing content never syncs.
        scroll.observe_aux("content", Some(7), None);
        scroll.observe_aux("content", None, None);
        assert_eq!(shared.borrow().ticks.len(), 1);

        // Slots are keyed by kind:id.
        scroll.observe_aux("tail", Some(8), Some("a"));
        scroll.observe_aux("tail", Some(9), Some("b"));
        assert_eq!(log.borrow().aux.len(), 6);
        assert_eq!(
            log.borrow().aux[5],
            ("tail".to_string(), Some(9), Some("b".to_string()))
        );

        run_ticks(&shared);
        assert_eq!(log.borrow().sync, 1);
    }

    #[core::prelude::v1::test]
    fn attach_list_detach_guards_identity() {
        let (scroll, shared) = new_scroll(default_options());
        scroll.bind_scroller(Some(1));
        let log = controller_log(&shared);
        let list_log = Rc::new(RefCell::new(ListLog::default()));
        let attachment = scroll.attach_list(Box::new(FakeList { log: list_log.clone() }));
        assert!(scroll.has_list());

        // A stale attachment cannot detach the current list.
        let stale = ListAttachment {
            token: attachment.token + 1,
        };
        scroll.detach_list(&stale);
        assert!(scroll.has_list());

        scroll.detach_list(&attachment);
        assert!(!scroll.has_list());
        // Detaching relays `observeAux('content', null)`, which is a no-op when
        // no content slot was registered, and never queues a sync.
        assert!(log.borrow().aux.is_empty());
        assert!(shared.borrow().ticks.is_empty());
    }

    #[core::prelude::v1::test]
    fn bind_scroller_rebinds_listeners_and_reconnects() {
        let (scroll, shared) = new_scroll(default_options());
        let log = controller_log(&shared);

        scroll.bind_scroller(Some(1));
        assert_eq!(
            shared.borrow().scroller_listeners,
            vec![
                (1, ScrollerEvent::TouchEnd, true),
                (1, ScrollerEvent::TouchCancel, true),
                (1, ScrollerEvent::ScrollEnd, true),
            ]
        );
        assert_eq!(shared.borrow().adapters_created, 1);
        assert_eq!(shared.borrow().controllers_created, 1);

        // Same element: no listener churn, no reconnect.
        scroll.bind_scroller(Some(1));
        assert_eq!(shared.borrow().scroller_listeners.len(), 3);
        assert_eq!(shared.borrow().adapters_created, 1);

        scroll.bind_scroller(Some(2));
        let listeners = shared.borrow().scroller_listeners.clone();
        assert_eq!(listeners.len(), 9);
        assert_eq!(
            listeners[3..6].to_vec(),
            vec![
                (1, ScrollerEvent::TouchEnd, false),
                (1, ScrollerEvent::TouchCancel, false),
                (1, ScrollerEvent::ScrollEnd, false),
            ]
        );
        assert_eq!(
            listeners[6..9].to_vec(),
            vec![
                (2, ScrollerEvent::TouchEnd, true),
                (2, ScrollerEvent::TouchCancel, true),
                (2, ScrollerEvent::ScrollEnd, true),
            ]
        );
        assert_eq!(log.borrow().disposed, 1);
        assert_eq!(shared.borrow().adapters_created, 2);

        scroll.bind_scroller(None);
        assert_eq!(shared.borrow().scroller_listeners.len(), 12);
        assert_eq!(log.borrow().disposed, 2);
        assert_eq!(scroll.scroller(), None);
    }

    #[core::prelude::v1::test]
    fn defers_connection_until_fonts_ready() {
        let (scroll, shared) = new_scroll(default_options());
        shared.borrow_mut().fonts_status = Some(FontsStatus::Loading);

        scroll.bind_scroller(Some(1));
        assert_eq!(shared.borrow().adapters_created, 0);
        assert_eq!(shared.borrow().fonts_ready.len(), 1);

        // Rebinding while fonts still load registers another continuation.
        scroll.bind_scroller(Some(2));
        assert_eq!(shared.borrow().fonts_ready.len(), 2);
        shared.borrow_mut().fonts_status = Some(FontsStatus::Loaded);

        // The first continuation belongs to the stale scroller.
        let first = {
            let mut data = shared.borrow_mut();
            data.fonts_ready.remove(0)
        };
        first();
        assert_eq!(shared.borrow().adapters_created, 0);

        let second = {
            let mut data = shared.borrow_mut();
            data.fonts_ready.remove(0)
        };
        second();
        assert_eq!(shared.borrow().adapters_created, 1);
    }

    #[core::prelude::v1::test]
    fn on_scroll_wraps_controller_in_quiet_and_refreshes_list() {
        let (scroll, shared) = new_scroll(default_options());
        scroll.bind_scroller(Some(1));
        let list_log = Rc::new(RefCell::new(ListLog::default()));
        scroll.attach_list(Box::new(FakeList { log: list_log.clone() }));

        scroll.on_scroll();
        assert!(scroll.scrolling());
        // The controller emitted while quiet: state publishes immediately
        // (outside a layout), the list refresh waits for the explicit tail.
        assert!(!scroll.following());
        assert_eq!(
            list_log.borrow().refresh,
            vec![(TranscriptRefreshSource::Scroll, false)]
        );
        assert_eq!(shared.borrow().timers, vec![(SCROLLING_CLASS_MS, 1, true)]);

        scroll.on_scroll();
        assert!(shared.borrow().timers.contains(&(0, 1, false)));
        assert!(shared.borrow().timers.contains(&(SCROLLING_CLASS_MS, 2, true)));
        assert_eq!(list_log.borrow().refresh.len(), 2);

        // Stale timer tokens are ignored.
        scroll.on_scrolling_timer(1);
        assert!(scroll.scrolling());
        scroll.on_scrolling_timer(2);
        assert!(!scroll.scrolling());
    }

    #[core::prelude::v1::test]
    fn navigates_to_turns_centered_and_reveals_ranges() {
        let (scroll, shared) = new_scroll(default_options());
        let log = controller_log(&shared);

        // Without a controller nothing navigates.
        assert!(!scroll.navigate_to_turn("u1"));
        assert!(log.borrow().navigate.is_empty());

        scroll.bind_scroller(Some(1));
        assert!(scroll.navigate_to_turn("u1"));
        {
            let log = log.borrow();
            let (path, options) = log.navigate.last().unwrap();
            assert_eq!(path.row, "u1");
            assert_eq!(options.align, ScrollAlign::Center);
            assert_eq!(options.shift, None);
            assert!(options.smooth);
        }
        shared.borrow_mut().reduced_motion = true;
        scroll.navigate_to_turn("u2");
        assert!(!log.borrow().navigate.last().unwrap().1.smooth);

        // The adapter maps element 30 to row r1 and resolves r1 to element 40.
        {
            let data = adapter_data(&shared);
            let mut data = data.borrow_mut();
            data.paths.insert(
                30,
                AnchorPath {
                    row: "r1".to_string(),
                    block: None,
                    child: None,
                },
            );
            data.anchors.insert("r1".to_string(), 40);
        }
        let mut range_host = FakeRangeHost::default();
        // pane viewport
        range_host.dimensions.insert(1, (0.0, 200.0, 0.0, 0.0));
        range_host
            .rects
            .insert(40, TranscriptRect { top: 40.0, left: 5.0, width: 0.0, height: 10.0 });
        // A scrollable nested container between the range and the pane.
        range_host.parents.insert(20, 1);
        range_host.styles.insert(
            20,
            TranscriptComputedStyle {
                overflow_x: "auto".to_string(),
                overflow_y: "scroll".to_string(),
            },
        );
        range_host.dimensions.insert(20, (500.0, 100.0, 300.0, 80.0));
        range_host
            .rects
            .insert(20, TranscriptRect { top: 10.0, left: 0.0, width: 0.0, height: 100.0 });
        let range = TranscriptRange {
            start_parent: Some(20),
            start_element: Some(30),
            rects: vec![TranscriptRect { top: 100.0, left: 50.0, width: 20.0, height: 20.0 }],
        };
        shared.borrow_mut().reduced_motion = false;
        scroll.reveal_range(&range, &mut range_host);
        {
            let log = log.borrow();
            let (path, options) = log.navigate.last().unwrap();
            assert_eq!(path.row, "r1");
            assert_eq!(options.align, ScrollAlign::Start);
            // 110 (range center) - 40 (target top) - 100 (half viewport).
            assert_eq!(options.shift, Some(-30.0));
            assert!(options.smooth);
        }
        assert_eq!(
            range_host.writes,
            vec![(20, RangeAxis::Top, 50.0), (20, RangeAxis::Left, 20.0)]
        );
        assert_eq!(range_host.positions.get(&20), Some(&(50.0, 20.0)));
    }

    #[core::prelude::v1::test]
    fn snapshot_memory_evicts_oldest_past_limit() {
        let mut memory = SnapshotMemory::new();
        let snap = |row: &str| ScrollSnapshot::Anchored {
            anchor: AnchorPath {
                row: row.to_string(),
                block: None,
                child: None,
            },
            offset: 1.0,
            row_offset: None,
        };
        memory.remember("a", snap("a"));
        memory.remember("b", snap("b"));
        memory.remember("a", snap("a2"));
        for index in 0..(SNAPSHOT_LIMIT - 1) {
            memory.remember(&format!("k{index}"), snap("x"));
        }
        assert_eq!(memory.len(), SNAPSHOT_LIMIT);
        assert_eq!(memory.get("b"), None);
        assert_eq!(memory.get("a"), Some(snap("a2")));

        memory.remember("last", snap("last"));
        assert_eq!(memory.len(), SNAPSHOT_LIMIT);
        assert_eq!(memory.get("a"), None);
        assert_eq!(memory.keys()[0], "k0");
        assert_eq!(memory.keys()[SNAPSHOT_LIMIT - 1], "last");
        assert_eq!(memory.get("missing"), None);
    }

    #[core::prelude::v1::test]
    fn session_change_remembers_and_restores_deferred() {
        let (scroll, shared) = new_scroll(default_options());
        let log = controller_log(&shared);

        // No controller: the watcher is a no-op.
        scroll.on_session_change(Some("s2"), Some("s1"));
        assert!(log.borrow().restores.is_empty());

        scroll.bind_scroller(Some(1));
        let snapshot = ScrollSnapshot::Anchored {
            anchor: AnchorPath {
                row: "r1".to_string(),
                block: None,
                child: None,
            },
            offset: 12.0,
            row_offset: Some(3.0),
        };
        log.borrow_mut().snapshot = snapshot.clone();

        scroll.on_session_change(Some("s2"), Some("s1"));
        assert_eq!(log.borrow().restores, vec![(None, true)]);

        // Returning to s1 restores the snapshot remembered above.
        scroll.on_session_change(Some("s1"), Some("s2"));
        assert_eq!(
            log.borrow().restores.last().unwrap(),
            &(Some(snapshot.clone()), true)
        );

        // Leaving the transcript restores null (follow mode).
        scroll.on_session_change(None, Some("s1"));
        assert_eq!(log.borrow().restores.last().unwrap(), &(None, true));
    }

    #[core::prelude::v1::test]
    fn mounted_and_unmounted_toggle_listeners_and_cleanup() {
        let (scroll, shared) = new_scroll(default_options());
        let log = controller_log(&shared);
        scroll.bind_scroller(Some(1));
        scroll.on_mounted();
        assert_eq!(
            shared.borrow().document_listeners,
            vec![
                (DocumentEvent::PointerUp, true),
                (DocumentEvent::PointerCancel, true),
            ]
        );

        // A layout change queues a publish frame, and a scroll starts a timer.
        apply_layout(&shared, TranscriptLayout { dockHeight: 10.0 });
        assert_eq!(shared.borrow().frames.len(), 1);
        scroll.on_scroll();
        assert_eq!(shared.borrow().timers, vec![(SCROLLING_CLASS_MS, 1, true)]);

        scroll.on_unmounted();
        let data = shared.borrow();
        assert_eq!(
            data.document_listeners[2..].to_vec(),
            vec![
                (DocumentEvent::PointerUp, false),
                (DocumentEvent::PointerCancel, false),
            ]
        );
        assert!(data.timers.contains(&(0, 1, false)));
        assert_eq!(data.cancelled_frames, vec![1]);
        assert_eq!(data.scroller_listeners.iter().filter(|entry| !entry.2).count(), 3);
        drop(data);
        assert_eq!(log.borrow().disposed, 1);
        assert_eq!(scroll.scroller(), None);
    }

    #[core::prelude::v1::test]
    fn sync_requests_coalesce_into_one_tick() {
        let (scroll, shared) = new_scroll(default_options());
        let log = controller_log(&shared);
        scroll.bind_scroller(Some(1));

        scroll.queue_sync();
        scroll.queue_sync();
        assert_eq!(shared.borrow().ticks.len(), 1);
        run_ticks(&shared);
        assert_eq!(log.borrow().sync, 1);

        // The flag resets before the next request.
        scroll.queue_sync();
        assert_eq!(shared.borrow().ticks.len(), 1);
    }

    #[core::prelude::v1::test]
    fn forwards_input_follow_and_pin() {
        let mut options = default_options();
        options.touch = Some(Rc::new(|| true));
        let (scroll, shared) = new_scroll(options);
        assert!(scroll.touch());
        let (plain, _shared) = new_scroll(default_options());
        assert!(!plain.touch());

        let log = controller_log(&shared);
        scroll.bind_scroller(Some(1));
        scroll.on_input(ScrollEventLike::ScrollEnd);
        assert_eq!(log.borrow().on_input, 1);

        scroll.follow(Some(FollowOptions { smooth: Some(true) }));
        assert_eq!(
            log.borrow().follow,
            vec![Some(FollowOptions { smooth: Some(true) })]
        );

        scroll.pin_scroll(9, Some(200.0));
        assert_eq!(log.borrow().holds, vec![(9, Some(200.0))]);

        assert!(scroll.controller_state().is_some());
        assert_eq!(scroll.dock(), None);
        scroll.bind_dock(Some(4));
        assert_eq!(scroll.dock(), Some(4));
        assert_eq!(
            log.borrow().aux.last().unwrap(),
            &("dock".to_string(), Some(4), None)
        );
    }
}
