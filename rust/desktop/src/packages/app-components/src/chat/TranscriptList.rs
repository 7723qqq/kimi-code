//! Port of `packages/app-components/src/chat/TranscriptList.vue` (407 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::collections::{BTreeMap, BTreeSet, HashMap};

use crate::prelude::*;
use crate::packages::app_core::src::contracts::{
    AuxKind, NavigateOptions, TranscriptRefreshSource,
};
use crate::packages::app_core::src::lib::transcriptScroll::anchor::AnchorPath;
use crate::packages::app_core::src::lib::transcriptScroll::layout_model::{
    LayoutModel, LayoutRow, RenderRangeOptions,
};

pub const TS_SOURCE: &str = "packages/app-components/src/chat/TranscriptList.vue";
pub const TS_LINES: usize = 407;

pub const TS_FUNCTIONS: &[&str] = &[
    "rowState",
    "syncModel",
    "allRows",
    "viewportHeight",
    "domTop",
    "modelViewTop",
    "anchorTop",
    "computeView",
    "sameView",
    "holdHeight",
    "setView",
    "scheduleCascadeReset",
    "refresh",
    "setHeight",
    "spacerHeights",
    "spacersStale",
    "writeSpacers",
    "registerSpacer",
    "registerRow",
    "measureFresh",
    "protectInteraction",
    "refreshInteraction",
    "reveal",
    "release",
    "navigateTo",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("Slot", "type"),
    ("View", "type"),
];

pub const ROW_STATE_SCOPES: usize = 4;
pub const TOUCH_OVERSCAN: f64 = 3.0;
pub const MIN_OVERSCAN_PX: f64 = 400.0;
pub const MAX_CASCADE: u32 = 8;

#[derive(Clone, Debug, PartialEq)]
pub struct NativeTranscriptRow {
    pub key: String,
    pub line: Option<usize>,
    pub margin_top: f32,
    pub fold_label: Option<String>,
    pub folded: bool,
    pub worktree: bool,
    pub revision: u64,
}

pub struct NativeTranscriptState {
    pub list: ListState,
    pub rows: Vec<NativeTranscriptRow>,
    pub scope: String,
    pub search_target: std::rc::Rc<std::cell::RefCell<Option<(String, String)>>>,
    environment: String,
    follow_requested: bool,
}

impl Default for NativeTranscriptState {
    fn default() -> Self {
        let list = ListState::new(0, ListAlignment::Bottom, px(500.));
        list.set_follow_mode(FollowMode::Tail);
        Self { list, rows: Vec::new(), scope: String::new(), search_target: Default::default(), environment: String::new(), follow_requested: true }
    }
}

pub fn transcript_splice(previous: &[NativeTranscriptRow], next: &[NativeTranscriptRow]) -> (std::ops::Range<usize>, usize) {
    let prefix = previous.iter().zip(next).take_while(|(a, b)| a.key == b.key).count();
    let suffix = previous[prefix..].iter().rev().zip(next[prefix..].iter().rev())
        .take_while(|(a, b)| a.key == b.key).count();
    (prefix..previous.len() - suffix, next.len() - prefix - suffix)
}

pub fn transcript_anchor_index(previous: &[NativeTranscriptRow], next: &[NativeTranscriptRow], index: usize) -> Option<(usize, bool)> {
    let positions: HashMap<&str, usize> = next.iter().enumerate().map(|(index, row)| (row.key.as_str(), index)).collect();
    if let Some(row) = previous.get(index) {
        if let Some(index) = positions.get(row.key.as_str()) { return Some((*index, true)); }
    }
    previous.iter().take(index).rev().find_map(|row| positions.get(row.key.as_str()).copied())
        .or_else(|| previous.iter().skip(index).find_map(|row| positions.get(row.key.as_str()).copied()))
        .map(|index| (index, false))
}

impl NativeTranscriptState {
    pub fn sync(&mut self, scope: String, rows: Vec<NativeTranscriptRow>, environment: String, follow: bool) {
        if self.scope != scope {
            self.scope = scope;
            *self.search_target.borrow_mut() = None;
            self.list.reset(rows.len());
            self.list.set_follow_mode(FollowMode::Tail);
        } else {
            let top = self.list.logical_scroll_top();
            let (replace, count) = transcript_splice(&self.rows, &rows);
            if !replace.is_empty() || count != 0 {
                self.list.splice(replace, count);
                if !follow {
                    if let Some((index, same_row)) = transcript_anchor_index(&self.rows, &rows, top.item_ix) {
                        self.list.scroll_to(ListOffset { item_ix: index, offset_in_item: if same_row { top.offset_in_item } else { px(0.) } });
                    }
                }
            }
            let old: HashMap<&str, (usize, &NativeTranscriptRow)> = self.rows.iter().enumerate()
                .map(|(index, row)| (row.key.as_str(), (index, row))).collect();
            for (ix, row) in rows.iter().enumerate() {
                if old.get(row.key.as_str()).is_some_and(|(previous_index, previous)| {
                    row.line.is_none() || (*previous_index == 0) != (ix == 0)
                        || previous.revision != row.revision || previous.margin_top != row.margin_top
                        || previous.fold_label != row.fold_label || previous.folded != row.folded
                        || previous.worktree != row.worktree
                }) {
                    self.list.remeasure_items(ix..ix + 1);
                }
            }
        }
        if self.environment != environment {
            self.list.remeasure_items(0..rows.len());
            self.environment = environment;
        }
        if follow && !self.follow_requested && !self.list.is_following_tail() {
            self.list.set_follow_mode(FollowMode::Tail);
        }
        self.follow_requested = follow;
        self.rows = rows;
    }

    pub fn refresh_follow(&mut self, requested: bool) -> bool {
        if requested && !self.follow_requested { self.follow(); }
        self.follow_requested = requested;
        self.list.is_following_tail()
    }

    pub fn follow(&self) {
        self.list.set_follow_mode(FollowMode::Tail);
        self.list.scroll_to_end();
    }

    pub fn navigate(&self, index: usize) {
        self.list.pause_following_tail();
        self.list.scroll_to(ListOffset { item_ix: index, offset_in_item: px(0.) });
    }

    pub fn near_start(&self) -> bool {
        let top = self.list.logical_scroll_top();
        top.item_ix < 2 && top.offset_in_item < px(320.)
    }
}

pub struct NativeTranscriptSearch {
    pub list: ListState,
    pub selection: crate::packages::app_components::src::chat::SelectionActionBubble::SharedNativeSelection,
    pub requested: std::rc::Rc<std::cell::RefCell<Option<(String, String)>>>,
}

pub fn transcript_list_el(index: usize, count: usize, key: &str, rows: Vec<AnyElement>, th: Theme, search: NativeTranscriptSearch) -> AnyElement {
    let mut item = div().id(SharedString::from(format!("transcript-row-{key}")))
        .relative().w_full().px(px(CHAT_PAD_X)).flex().flex_col().items_center().gap(px(8.))
        .role(Role::ListItem).aria_position_in_set(index + 1).aria_size_of_set(count)
        .when(index == 0, |d| d.pt(px(22.)))
        .when(index > 0, |d| d.pt(px(8.)))
        .when(index + 1 == count, |d| d.pb(px(26.)));
    for row in rows { item = item.child(row); }
    let key = key.to_string();
    item.child(canvas(move |bounds, window, _| {
        let query = search.requested.borrow().as_ref()
            .filter(|(target, _)| target == &key).map(|(_, query)| query.clone());
        let Some(query) = query else { return; };
        let selection = search.selection.borrow();
        let target = selection.segments.iter().filter(|((row, _), _)| row == &key)
            .filter_map(|((_, block), segment)| {
                let byte = segment.text.find(&query)?;
                let layout = segment.layout.as_ref()?;
                Some((*block, layout.position_for_index(byte)?))
            }).min_by_key(|(block, _)| *block);
        *search.requested.borrow_mut() = None;
        if let Some((_, position)) = target {
            let list = search.list.clone();
            let offset = (position.y - bounds.top() - px(24.)).max(px(0.));
            window.on_next_frame(move |window, _| {
                list.scroll_to(ListOffset { item_ix: index, offset_in_item: offset });
                window.refresh();
            });
        }
    }, |_, (), _, _| {}).absolute().inset_0()).into_any_element()
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Slot {
    pub key: String,
    pub index: usize,
    pub gap_before: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct View {
    pub slots: Vec<Slot>,
    pub trailing: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Props {
    pub items: Vec<Value>,
    pub itemKey: Value,
    pub scope: String,
    pub state: Value,
    pub estimate: Value,
    pub kind: Value,
    pub tail: f64,
    pub overscan: f64,
    pub renderAll: bool,
}

impl Default for Props {
    fn default() -> Self {
        Self {
            items: Vec::new(),
            itemKey: Value::Null,
            scope: String::new(),
            state: Value::Null,
            estimate: Value::Null,
            kind: Value::Null,
            tail: 2.0,
            overscan: 1.5,
            renderAll: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum TranscriptScrollMode {
    Follow,
    Anchored { anchor: AnchorPath, offset: f64 },
    Target { target: AnchorPath },
}

impl Default for TranscriptScrollMode {
    fn default() -> Self {
        Self::Follow
    }
}

pub trait TranscriptListHost {
    fn model(&self) -> &LayoutModel;
    fn model_mut(&mut self) -> &mut LayoutModel;
    fn touch(&self) -> bool;
    fn mode(&self) -> TranscriptScrollMode;
    fn observe_row(&mut self, key: &str, present: bool);
    fn observe_aux(&mut self, kind: AuxKind, present: bool, id: Option<&str>);
    fn attach_list(&mut self, handle_id: &str);
    fn detach_list(&mut self, handle_id: &str);
    fn navigate(&mut self, path: &AnchorPath, options: &NavigateOptions) -> Result<(), String>;
    fn sync(&mut self);
}

pub struct DesktopTranscriptListHost {
    pub layout: LayoutModel,
    pub sync_count: u64,
}

impl Default for DesktopTranscriptListHost {
    fn default() -> Self {
        Self {
            layout: LayoutModel::with_default_options("desktop"),
            sync_count: 0,
        }
    }
}

impl TranscriptListHost for DesktopTranscriptListHost {
    fn model(&self) -> &LayoutModel { &self.layout }
    fn model_mut(&mut self) -> &mut LayoutModel { &mut self.layout }
    fn touch(&self) -> bool { true }
    fn mode(&self) -> TranscriptScrollMode { TranscriptScrollMode::Follow }
    fn observe_row(&mut self, _key: &str, _present: bool) {}
    fn observe_aux(&mut self, _kind: AuxKind, _present: bool, _id: Option<&str>) {}
    fn attach_list(&mut self, _handle_id: &str) {}
    fn detach_list(&mut self, _handle_id: &str) {}
    fn navigate(&mut self, _path: &AnchorPath, _options: &NavigateOptions) -> Result<(), String> { Ok(()) }
    fn sync(&mut self) { self.sync_count += 1; }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RowDomBox {
    pub top: f64,
    pub bottom: f64,
    pub height: f64,
    pub connected: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TranscriptDomSnapshot {
    pub viewport_height: Option<f64>,
    pub scroller_top: f64,
    pub list_top: f64,
    pub list_connected: bool,
    pub list_height: f64,
    pub rows: HashMap<String, RowDomBox>,
    pub resolve_anchor_top: Option<f64>,
}

impl TranscriptDomSnapshot {
    pub fn viewport_height(&self) -> f64 {
        self.viewport_height.unwrap_or(800.0)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RowInteractionInfo {
    pub active_inside: bool,
    pub popup_open: bool,
    pub selection_endpoint_inside: bool,
    pub selection_range_intersects: bool,
}

pub type RowStateMap = BTreeMap<String, BTreeMap<String, Value>>;

#[derive(Clone, Debug, PartialEq)]
pub struct TranscriptListState {
    pub scope: String,
    pub keys: Vec<String>,
    pub row_states: RowStateMap,
    pub rows: BTreeSet<String>,
    pub fresh: BTreeSet<String>,
    pub spacers: BTreeSet<String>,
    pub spacer_dom_heights: BTreeMap<String, f64>,
    pub interaction: BTreeSet<String>,
    pub requested: Option<String>,
    pub model_revision: u64,
    pub view: View,
    pub min_height: Option<f64>,
    pub deferred_frame: bool,
    pub cascade: u32,
    pub cascade_reset: bool,
    pub cascade_frame_pending: bool,
    pub disposed: bool,
    pub listeners_attached: bool,
    pub attached_handle: bool,
    pub root_present: bool,
    pub measure_present: bool,
    pub microtask_pending: bool,
    pub last_source: Option<TranscriptRefreshSource>,
}

impl TranscriptListState {
    pub fn new(scope: impl Into<String>) -> Self {
        Self {
            scope: scope.into(),
            keys: Vec::new(),
            row_states: BTreeMap::new(),
            rows: BTreeSet::new(),
            fresh: BTreeSet::new(),
            spacers: BTreeSet::new(),
            spacer_dom_heights: BTreeMap::new(),
            interaction: BTreeSet::new(),
            requested: None,
            model_revision: 0,
            view: View::default(),
            min_height: None,
            deferred_frame: false,
            cascade: 0,
            cascade_reset: false,
            cascade_frame_pending: false,
            disposed: false,
            listeners_attached: false,
            attached_handle: false,
            root_present: false,
            measure_present: false,
            microtask_pending: false,
            last_source: None,
        }
    }

    pub fn row_state(&mut self, key: &str) -> &mut BTreeMap<String, Value> {
        self.row_states.entry(key.to_string()).or_default()
    }

    pub fn keys_for(
        &self,
        key_fn: &dyn Fn(&Value, usize) -> String,
    ) -> Vec<String> {
        let _ = key_fn;
        // The caller provides item keys; this helper exists for tests and
        // host adapters that keep the item-key callback in Rust.
        Vec::new()
    }

    pub fn sync_model(
        &mut self,
        items: &[Value],
        key_fn: &dyn Fn(&Value, usize) -> String,
        estimate: &dyn Fn(&Value, usize) -> f64,
        kind: &dyn Fn(&Value, usize) -> Option<String>,
        host: Option<&mut dyn TranscriptListHost>,
    ) -> bool {
        let next: Vec<String> = items
            .iter()
            .enumerate()
            .map(|(index, item)| key_fn(item, index))
            .collect();
        let unchanged = next.len() == self.keys.len()
            && next.iter().zip(self.keys.iter()).all(|(a, b)| a == b)
            && host.as_ref().is_none_or(|host| host.model().len() == next.len());
        if unchanged {
            return false;
        }
        self.keys = next.clone();
        let present: BTreeSet<&str> = next.iter().map(String::as_str).collect();
        self.row_states.retain(|key, _| present.contains(key.as_str()));
        let rows: Vec<LayoutRow> = items
            .iter()
            .enumerate()
            .map(|(index, item)| LayoutRow {
                key: next[index].clone(),
                estimate: estimate(item, index).max(1.0),
                kind: kind(item, index),
                rev: None,
            })
            .collect();
        if let Some(host) = host {
            host.model_mut().set_scope(&self.scope);
            host.model_mut().set_rows(&rows);
        }
        self.model_revision += 1;
        true
    }

    pub fn all_rows(&self) -> View {
        View {
            slots: self
                .keys
                .iter()
                .enumerate()
                .map(|(index, key)| Slot { key: key.clone(), index, gap_before: false })
                .collect(),
            trailing: false,
        }
    }

    pub fn compute_view(
        &self,
        props: &Props,
        host: Option<&dyn TranscriptListHost>,
        dom: &TranscriptDomSnapshot,
        source: TranscriptRefreshSource,
    ) -> View {
        let Some(host) = host else {
            return self.all_rows();
        };
        if props.renderAll || self.keys.is_empty() {
            return self.all_rows();
        }
        let model = host.model();
        let viewport = dom.viewport_height();
        let overscan_px = MIN_OVERSCAN_PX.max(
            viewport * if host.touch() { TOUCH_OVERSCAN } else { props.overscan },
        );
        let mode = host.mode();
        let mut keep: BTreeSet<String> = self.interaction.clone();
        if let Some(requested) = &self.requested {
            keep.insert(requested.clone());
        }
        let scrolled = if source == TranscriptRefreshSource::Scroll {
            model_view_top(model, &self.view, dom)
        } else {
            None
        };
        let top = match &mode {
            TranscriptScrollMode::Follow => {
                let bottom = 0.0_f64.max(model.total() - viewport);
                let mut top = bottom;
                if let Some(scrolled) = scrolled {
                    if (scrolled - bottom).abs() > viewport {
                        let start = model.index_at(0.0_f64.max(bottom - overscan_px));
                        for index in start..model.len() {
                            if let Some(key) = model.key_at(index) {
                                keep.insert(key.to_string());
                            }
                        }
                        top = scrolled;
                    }
                }
                top
            }
            TranscriptScrollMode::Anchored { anchor, offset } => {
                keep.insert(anchor.row.clone());
                scrolled
                    .or_else(|| anchor_top(model, anchor, *offset, dom))
                    .or_else(|| dom_top(dom))
                    .unwrap_or(0.0)
            }
            TranscriptScrollMode::Target { target } => {
                keep.insert(target.row.clone());
                scrolled.unwrap_or_else(|| {
                    model
                        .index_of(&target.row)
                        .map(|index| model.top(index) - viewport / 2.0)
                        .or_else(|| dom_top(dom))
                        .unwrap_or(0.0)
                })
            }
        };
        let mut options = RenderRangeOptions::default();
        options.overscan_px = Some(overscan_px);
        options.tail = Some(props.tail);
        options.protected = keep;
        let range = model.range(top, top + viewport, &options);
        let mut end = 0usize;
        let slots = range
            .rows
            .iter()
            .map(|row| {
                let slot = Slot {
                    key: row.key.clone(),
                    index: row.index,
                    gap_before: row.index > end,
                };
                end = row.index + 1;
                slot
            })
            .collect();
        View { slots, trailing: end < model.len() }
    }

    pub fn same_view(a: &View, b: &View) -> bool {
        a.trailing == b.trailing
            && a.slots.len() == b.slots.len()
            && a.slots.iter().zip(b.slots.iter()).all(|(left, right)| left == right)
    }

    pub fn hold_height(&mut self, model_total: f64, list_height: f64) -> f64 {
        let height = model_total.max(list_height);
        self.min_height = Some(height);
        height
    }

    pub fn set_view(&mut self, next: View, host: Option<&mut dyn TranscriptListHost>, dom: &TranscriptDomSnapshot) -> bool {
        if Self::same_view(&next, &self.view) {
            return false;
        }
        if let Some(host) = host {
            self.hold_height(host.model().total(), dom.list_height);
            self.view = next;
            self.write_spacers(host);
            true
        } else {
            self.view = next;
            true
        }
    }

    pub fn schedule_cascade_reset(&mut self) {
        if self.cascade_reset {
            return;
        }
        self.cascade_reset = true;
        self.cascade_frame_pending = true;
    }

    pub fn on_cascade_frame(&mut self) {
        self.cascade = 0;
        self.cascade_reset = false;
        self.cascade_frame_pending = false;
    }

    pub fn refresh(
        &mut self,
        source: TranscriptRefreshSource,
        mut defer: bool,
        props: &Props,
        host: Option<&mut (dyn TranscriptListHost + '_)>,
        dom: &TranscriptDomSnapshot,
    ) -> bool {
        if self.disposed {
            return false;
        }
        if !defer {
            self.cascade += 1;
            if self.cascade > MAX_CASCADE {
                defer = true;
            }
        }
        self.schedule_cascade_reset();
        self.last_source = Some(source);
        if defer {
            if !self.deferred_frame {
                self.deferred_frame = true;
            }
            return false;
        }
        if let Some(host) = host {
            let next = self.compute_view(props, Some(&*host), dom, source);
            self.set_view(next, Some(host), dom)
        } else {
            let next = self.compute_view(props, None, dom, source);
            self.set_view(next, None, dom)
        }
    }

    pub fn on_deferred_frame(
        &mut self,
        props: &Props,
        mut host: Option<&mut (dyn TranscriptListHost + '_)>,
        dom: &TranscriptDomSnapshot,
    ) {
        self.deferred_frame = false;
        let changed = self.refresh(
            TranscriptRefreshSource::Scroll,
            false,
            props,
            match host.as_mut() {
                Some(h) => Some(&mut **h),
                None => None,
            },
            dom,
        );
        let _ = changed;
        if let Some(host) = host {
            self.write_spacers(host);
        }
    }

    pub fn set_height(&mut self, key: &str, height: f64) -> bool {
        let value = height.max(0.0);
        if self.spacer_dom_heights.get(key).copied() == Some(value) {
            return false;
        }
        self.spacer_dom_heights.insert(key.to_string(), value);
        true
    }

    pub fn spacer_heights(&self, host: &dyn TranscriptListHost) -> BTreeMap<String, f64> {
        let model = host.model();
        let mut heights = BTreeMap::new();
        let mut end = 0usize;
        for slot in &self.view.slots {
            if slot.gap_before {
                heights.insert(
                    slot.key.clone(),
                    model.top(slot.index) - model.top(end),
                );
            }
            end = slot.index + 1;
        }
        if self.view.trailing {
            heights.insert(String::new(), model.total() - model.top(end));
        }
        heights
    }

    pub fn spacers_stale(&self, host: &dyn TranscriptListHost) -> bool {
        for (key, height) in self.spacer_heights(host) {
            if !self.spacers.contains(&key) {
                continue;
            }
            let expected = height.max(0.0);
            if self.spacer_dom_heights.get(&key).copied() != Some(expected) {
                return true;
            }
        }
        false
    }

    pub fn write_spacers(&mut self, host: &dyn TranscriptListHost) {
        let heights = self.spacer_heights(host);
        for (key, height) in heights {
            if self.spacers.contains(&key) {
                self.set_height(&key, height);
            }
        }
    }

    pub fn register_spacer(&mut self, key: &str, present: bool, host: &dyn TranscriptListHost) -> bool {
        if !present {
            self.spacers.remove(key);
            return false;
        }
        self.spacers.insert(key.to_string());
        if let Some(height) = self.spacer_heights(host).get(key).copied() {
            self.set_height(key, height)
        } else {
            false
        }
    }

    pub fn register_row(&mut self, key: &str, present: bool, host: &mut dyn TranscriptListHost) -> bool {
        let previous = self.rows.contains(key);
        if present {
            if previous {
                return false;
            }
            self.rows.insert(key.to_string());
            self.fresh.insert(key.to_string());
            host.observe_row(key, true);
            true
        } else if previous {
            self.rows.remove(key);
            self.fresh.remove(key);
            host.observe_row(key, false);
            true
        } else {
            false
        }
    }

    pub fn measure_fresh(&mut self, host: &mut dyn TranscriptListHost, dom: &TranscriptDomSnapshot) -> bool {
        if self.fresh.is_empty() {
            return false;
        }
        let fresh: Vec<String> = self.fresh.iter().cloned().collect();
        for key in fresh {
            if !self.rows.contains(&key) {
                continue;
            }
            let Some(row) = dom.rows.get(&key) else {
                continue;
            };
            if !row.connected {
                continue;
            }
            if row.height > 0.0 {
                host.model_mut().measure(&key, row.height);
            }
        }
        self.fresh.clear();
        host.model_mut().refresh_estimates()
    }

    pub fn post_view_update(
        &mut self,
        props: &Props,
        host: &mut dyn TranscriptListHost,
        dom: &TranscriptDomSnapshot,
    ) {
        self.measure_fresh(host, dom);
        self.write_spacers(host);
        self.min_height = None;
        let next = self.compute_view(props, Some(&*host), dom, TranscriptRefreshSource::Model);
        if !Self::same_view(&next, &self.view) {
            self.cascade += 1;
            if self.cascade <= MAX_CASCADE {
                self.schedule_cascade_reset();
                self.set_view(next, Some(host), dom);
                return;
            }
        }
        host.sync();
    }

    pub fn protect_interaction(&mut self, sections: &[(String, RowInteractionInfo)]) -> bool {
        let mut next: BTreeSet<String> = BTreeSet::new();
        for (key, info) in sections {
            if info.active_inside
                || info.popup_open
                || info.selection_endpoint_inside
                || info.selection_range_intersects
            {
                next.insert(key.clone());
            }
        }
        if next == self.interaction {
            return false;
        }
        self.interaction = next;
        true
    }

    pub fn refresh_interaction(&mut self) {
        self.microtask_pending = true;
    }

    pub fn reveal(
        &mut self,
        key: &str,
        props: &Props,
        host: &mut dyn TranscriptListHost,
        dom: &TranscriptDomSnapshot,
    ) -> bool {
        if host.model().index_of(key).is_none() {
            return false;
        }
        self.requested = Some(key.to_string());
        self.refresh(TranscriptRefreshSource::Scroll, false, props, Some(host), dom);
        let anchor = AnchorPath { row: key.to_string(), block: None, child: None };
        let options = NavigateOptions { align: Some("start".to_string()), ..NavigateOptions::default() };
        let _ = host.navigate(&anchor, &options);
        self.rows.contains(key)
    }

    pub fn release(&mut self) {
        self.requested = None;
    }

    pub fn navigate_to(
        &mut self,
        index: usize,
        props: &Props,
        host: &mut dyn TranscriptListHost,
        dom: &TranscriptDomSnapshot,
    ) -> Option<String> {
        let key = self.keys.get(index)?.clone();
        let row = self.reveal(&key, props, host, dom);
        if self.disposed || self.requested.as_deref() != Some(key.as_str()) || !row {
            return None;
        }
        self.microtask_pending = true;
        self.protect_interaction(&[(key.clone(), RowInteractionInfo { active_inside: true, ..Default::default() })]);
        self.release();
        Some(key)
    }

    pub fn apply_layout(
        &mut self,
        props: &Props,
        host: &mut dyn TranscriptListHost,
        dom: &TranscriptDomSnapshot,
    ) {
        let next = self.compute_view(props, Some(&*host), dom, TranscriptRefreshSource::Model);
        if !Self::same_view(&next, &self.view) || self.spacers_stale(host) {
            self.refresh(TranscriptRefreshSource::Scroll, true, props, Some(host), dom);
        }
    }

    pub fn on_mounted(&mut self, host: &mut dyn TranscriptListHost, root_present: bool, measure_present: bool) {
        self.root_present = root_present;
        self.measure_present = measure_present;
        self.write_spacers(host);
        host.observe_aux(AuxKind::Custom, measure_present, Some("content"));
        host.observe_aux(AuxKind::Footer, root_present, Some("list"));
        host.attach_list(&self.scope);
        self.attached_handle = true;
        self.listeners_attached = true;
    }

    pub fn on_before_unmount(&mut self, host: &mut dyn TranscriptListHost) {
        self.disposed = true;
        self.deferred_frame = false;
        if self.attached_handle {
            host.detach_list(&self.scope);
            self.attached_handle = false;
        }
        host.observe_aux(AuxKind::Footer, false, Some("list"));
        self.listeners_attached = false;
    }
}

pub fn dom_top(dom: &TranscriptDomSnapshot) -> Option<f64> {
    dom.list_connected.then(|| dom.scroller_top - dom.list_top)
}

pub fn model_view_top(
    model: &LayoutModel,
    view: &View,
    dom: &TranscriptDomSnapshot,
) -> Option<f64> {
    let top = dom.scroller_top;
    let mut last: Option<(usize, f64)> = None;
    for slot in &view.slots {
        let Some(row) = dom.rows.get(&slot.key) else {
            continue;
        };
        if !row.connected {
            continue;
        }
        if row.bottom > top {
            return Some(model.top(slot.index) + top - row.top);
        }
        last = Some((slot.index, row.bottom));
    }
    match last {
        None => dom_top(dom),
        Some((index, bottom)) => Some(model.top(index + 1) + top - bottom),
    }
}

pub fn anchor_top(
    model: &LayoutModel,
    anchor: &AnchorPath,
    offset: f64,
    dom: &TranscriptDomSnapshot,
) -> Option<f64> {
    let index = model.index_of(&anchor.row)?;
    let mut within = 0.0;
    if let (Some(row), Some(anchor_top)) = (dom.rows.get(&anchor.row), dom.resolve_anchor_top) {
        if row.connected {
            within = anchor_top - row.top;
        }
    }
    Some(model.top(index) + within - offset)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::app_core::src::lib::transcriptScroll::layout_model::LayoutModelOptions;

    fn native_rows(keys: &[&str]) -> Vec<NativeTranscriptRow> {
        keys.iter().enumerate().map(|(index, key)| NativeTranscriptRow {
            key: key.to_string(), line: Some(index), margin_top: 0., fold_label: None,
            folded: false, worktree: false, revision: 0,
        }).collect()
    }

    #[core::prelude::v1::test]
    fn native_list_preserves_pixel_anchor_across_prepend_append_and_remeasure() {
        let mut state = NativeTranscriptState::default();
        state.sync("session:main".into(), native_rows(&["a", "b", "c"]), "width:500".into(), true);
        state.list.scroll_to(ListOffset { item_ix: 1, offset_in_item: px(137.) });
        state.sync("session:main".into(), native_rows(&["older", "a", "b", "c"]), "width:500".into(), false);
        assert_eq!(state.list.logical_scroll_top().item_ix, 2);
        assert_eq!(state.list.logical_scroll_top().offset_in_item, px(137.));
        let mut next = native_rows(&["older", "a", "b", "c", "d"]);
        next[2].revision = 4;
        state.sync("session:main".into(), next, "width:500".into(), false);
        assert_eq!(state.list.item_count(), 5);
        assert_eq!(state.list.logical_scroll_top().item_ix, 2);
        assert_eq!(state.list.logical_scroll_top().offset_in_item, px(137.));
        assert!(!state.list.is_following_tail());
    }

    #[core::prelude::v1::test]
    fn native_list_fold_anchor_falls_back_to_surviving_header() {
        let previous = native_rows(&["user", "fold", "tool", "reasoning", "final", "tail"]);
        let next = native_rows(&["user", "fold", "final", "tail"]);
        assert_eq!(transcript_splice(&previous, &next), (2..4, 0));
        assert_eq!(transcript_anchor_index(&previous, &next, 3), Some((1, false)));
        assert_eq!(transcript_anchor_index(&previous, &next, 4), Some((2, true)));
        let mut state = NativeTranscriptState::default();
        state.sync("main".into(), previous, "500".into(), true);
        state.list.scroll_to(ListOffset { item_ix: 3, offset_in_item: px(42.) });
        state.sync("main".into(), next, "500".into(), false);
        assert_eq!(state.list.logical_scroll_top().item_ix, 1);
        assert_eq!(state.list.logical_scroll_top().offset_in_item, px(0.));
    }

    #[core::prelude::v1::test]
    fn native_follow_does_not_resume_on_history_repaint_or_scrollbar_pause() {
        let mut state = NativeTranscriptState::default();
        state.sync("one".into(), native_rows(&["a", "tail"]), "500".into(), true);
        state.list.pause_following_tail();
        assert!(!state.refresh_follow(true));
        state.sync("one".into(), native_rows(&["a", "tail"]), "500".into(), true);
        assert!(!state.list.is_following_tail());
        state.sync("one".into(), native_rows(&["a", "tail"]), "500".into(), false);
        state.sync("one".into(), native_rows(&["a", "b", "tail"]), "500".into(), true);
        assert!(state.list.is_following_tail());
        state.navigate(0);
        assert!(!state.list.is_following_tail());
        state.follow();
        assert!(state.list.is_following_tail());
        assert_eq!(state.list.logical_scroll_top().item_ix, 3);
        state.sync("two".into(), native_rows(&["new"]), "500".into(), false);
        assert!(state.list.is_following_tail());
    }

    struct Host {
        model: LayoutModel,
        touching: bool,
        mode: TranscriptScrollMode,
        observed_rows: Vec<(String, bool)>,
        observed_aux: Vec<(AuxKind, bool, Option<String>)>,
        attached: Vec<String>,
        detached: Vec<String>,
        navigations: Vec<(AnchorPath, NavigateOptions)>,
        syncs: usize,
    }

    impl Host {
        fn new() -> Self {
            Self {
                model: LayoutModel::new(LayoutModelOptions::new("test")),
                touching: false,
                mode: TranscriptScrollMode::Follow,
                observed_rows: Vec::new(),
                observed_aux: Vec::new(),
                attached: Vec::new(),
                detached: Vec::new(),
                navigations: Vec::new(),
                syncs: 0,
            }
        }
    }

    impl TranscriptListHost for Host {
        fn model(&self) -> &LayoutModel {
            &self.model
        }
        fn model_mut(&mut self) -> &mut LayoutModel {
            &mut self.model
        }
        fn touch(&self) -> bool {
            self.touching
        }
        fn mode(&self) -> TranscriptScrollMode {
            self.mode.clone()
        }
        fn observe_row(&mut self, key: &str, present: bool) {
            self.observed_rows.push((key.to_string(), present));
        }
        fn observe_aux(&mut self, kind: AuxKind, present: bool, id: Option<&str>) {
            self.observed_aux.push((kind, present, id.map(str::to_string)));
        }
        fn attach_list(&mut self, handle_id: &str) {
            self.attached.push(handle_id.to_string());
        }
        fn detach_list(&mut self, handle_id: &str) {
            self.detached.push(handle_id.to_string());
        }
        fn navigate(&mut self, path: &AnchorPath, options: &NavigateOptions) -> Result<(), String> {
            self.navigations.push((path.clone(), options.clone()));
            Ok(())
        }
        fn sync(&mut self) {
            self.syncs += 1;
        }
    }

    fn make_props(n: usize) -> Props {
        Props {
            items: (0..n).map(|i| json!({ "id": format!("item-{i}"), "h": 50.0 })).collect(),
            scope: "scope".into(),
            tail: 2.0,
            overscan: 1.5,
            ..Props::default()
        }
    }

    fn key_fn(item: &Value, index: usize) -> String {
        item.get("id")
            .and_then(Value::as_str)
            .map(str::to_string)
            .unwrap_or_else(|| format!("row-{index}"))
    }

    fn estimate(item: &Value, _: usize) -> f64 {
        item.get("h").and_then(Value::as_f64).unwrap_or(100.0)
    }

    fn kind(_: &Value, _: usize) -> Option<String> {
        Some("turn".into())
    }

    fn dom_ready(state: &TranscriptListState, host: &Host, height: f64) -> TranscriptDomSnapshot {
        let mut rows = HashMap::new();
        for (index, key) in state.keys.iter().enumerate() {
            let top = index as f64 * height;
            rows.insert(
                key.clone(),
                RowDomBox { top, bottom: top + height, height, connected: true },
            );
        }
        TranscriptDomSnapshot {
            viewport_height: Some(200.0),
            scroller_top: 0.0,
            list_top: 0.0,
            list_connected: true,
            list_height: rows.len() as f64 * height,
            rows,
            resolve_anchor_top: None,
        }
    }

    #[core::prelude::v1::test]
    fn sync_model_replaces_keys_and_clears_stale_row_state() {
        let props = make_props(3);
        let mut state = TranscriptListState::new("scope");
        let mut host = Host::new();
        state.row_state("item-0").insert("open".into(), Value::Bool(true));
        assert!(state.sync_model(&props.items, &key_fn, &estimate, &kind, Some(&mut host)));
        assert_eq!(state.keys, vec!["item-0", "item-1", "item-2"]);
        assert_eq!(host.model.len(), 3);
        assert_eq!(host.model.top(1), 50.0);
        assert_eq!(state.model_revision, 1);
        assert!(!state.sync_model(&props.items, &key_fn, &estimate, &kind, Some(&mut host)));
        state.row_state("item-1").insert("open".into(), Value::Bool(true));
        let props2 = make_props(2);
        assert!(state.sync_model(&props2.items, &key_fn, &estimate, &kind, Some(&mut host)));
        assert!(!state.row_states.contains_key("item-2"));
        assert_eq!(state.all_rows().slots.len(), 2);
        assert!(!state.all_rows().trailing);
    }

    #[core::prelude::v1::test]
    fn computes_follow_anchored_and_target_views_with_overscan() {
        let props = make_props(10);
        let mut state = TranscriptListState::new("scope");
        let mut host = Host::new();
        state.sync_model(&props.items, &key_fn, &estimate, &kind, Some(&mut host));
        let dom = dom_ready(&state, &host, 50.0);
        assert_eq!(dom_top(&dom), Some(0.0));
        let all = state.compute_view(&props, Some(&host), &dom, TranscriptRefreshSource::Model);
        assert_eq!(all.slots.len(), 10);
        assert!(!all.trailing);
        // viewport 200, total 500 -> follow starts at 300 (item 6); overscan 400 -> covers everything
        let follow = state.compute_view(&props, Some(&host), &dom, TranscriptRefreshSource::Model);
        assert_eq!(follow.slots.first().unwrap().index, 0);
        host.touching = true;
        let mut small_props = props.clone();
        small_props.overscan = 0.0;
        let mut dom_small = dom.clone();
        dom_small.viewport_height = Some(100.0);
        let follow = state.compute_view(&small_props, Some(&host), &dom_small, TranscriptRefreshSource::Model);
        assert!(follow.slots.iter().any(|slot| slot.index == 9));
        assert_eq!(model_view_top(host.model(), &all, &dom), Some(0.0));
        host.mode = TranscriptScrollMode::Anchored {
            anchor: AnchorPath { row: "item-6".into(), block: None, child: None },
            offset: 0.0,
        };
        let anchored = state.compute_view(&props, Some(&host), &dom, TranscriptRefreshSource::Model);
        assert!(anchored.slots.iter().any(|slot| slot.key == "item-6"));
        host.mode = TranscriptScrollMode::Target {
            target: AnchorPath { row: "item-5".into(), block: None, child: None },
        };
        let targeted = state.compute_view(&props, Some(&host), &dom, TranscriptRefreshSource::Model);
        assert!(targeted.slots.iter().any(|slot| slot.key == "item-5"));
        assert_eq!(anchor_top(host.model(), &AnchorPath { row: "item-6".into(), block: None, child: None }, 0.0, &dom), Some(300.0));
    }

    #[core::prelude::v1::test]
    fn refresh_coalesces_cascade_and_writes_spacers() {
        let props = make_props(10);
        let mut state = TranscriptListState::new("scope");
        let mut host = Host::new();
        state.sync_model(&props.items, &key_fn, &estimate, &kind, Some(&mut host));
        let dom = dom_ready(&state, &host, 50.0);
        let changed = state.refresh(TranscriptRefreshSource::Model, false, &props, Some(&mut host), &dom);
        assert!(changed);
        assert_eq!(state.last_source, Some(TranscriptRefreshSource::Model));
        assert!(state.cascade_frame_pending);
        assert_eq!(state.set_view(View::default(), Some(&mut host), &dom), true);
        assert_eq!(state.set_view(View::default(), Some(&mut host), &dom), false);
        state.on_cascade_frame();
        assert_eq!(state.cascade, 0);
        state.cascade = MAX_CASCADE;
        state.refresh(TranscriptRefreshSource::Model, false, &props, Some(&mut host), &dom);
        assert!(state.deferred_frame);
        state.on_cascade_frame();
        state.on_deferred_frame(&props, Some(&mut host), &dom);
        assert!(!state.deferred_frame);
        assert_eq!(state.spacer_heights(&host).len(), 0);
        let mut view = state.view.clone();
        view.slots = vec![Slot { key: "item-8".into(), index: 8, gap_before: true }];
        view.trailing = true;
        let heights = {
            state.view = view;
            state.hold_height(host.model.total(), 1000.0);
            state.write_spacers(&host);
            state.spacer_heights(&host)
        };
        assert_eq!(heights.get("item-8"), Some(&400.0));
        assert_eq!(heights.get(""), Some(&50.0));
        assert_eq!(state.min_height, Some(1000.0));
        assert!(state.register_spacer("item-8", true, &host));
        assert_eq!(state.set_height("item-8", 400.0), false);
        assert!(!state.spacers_stale(&host));
        assert!(state.set_height("item-8", 10.0));
        assert!(state.spacers_stale(&host));
    }

    #[core::prelude::v1::test]
    fn rows_fresh_measurement_and_interaction_protection() {
        let props = make_props(3);
        let mut state = TranscriptListState::new("scope");
        let mut host = Host::new();
        state.sync_model(&props.items, &key_fn, &estimate, &kind, Some(&mut host));
        assert!(state.register_row("item-0", true, &mut host));
        assert!(!state.register_row("item-0", true, &mut host));
        assert!(state.fresh.contains("item-0"));
        let mut dom = dom_ready(&state, &host, 50.0);
        dom.rows.get_mut("item-0").unwrap().height = 80.0;
        assert!(state.measure_fresh(&mut host, &dom));
        assert!(state.fresh.is_empty());
        assert_eq!(host.model.height(0), 80.0);
        assert!(state.register_row("item-0", false, &mut host));
        assert_eq!(host.observed_rows, vec![("item-0".to_string(), true), ("item-0".to_string(), false)]);
        let sections = vec![
            ("item-0".to_string(), RowInteractionInfo { active_inside: true, ..Default::default() }),
            ("item-1".to_string(), RowInteractionInfo { popup_open: true, ..Default::default() }),
        ];
        assert!(state.protect_interaction(&sections));
        assert!(state.interaction.contains("item-0"));
        assert!(state.interaction.contains("item-1"));
        assert!(!state.protect_interaction(&sections));
        state.refresh_interaction();
        assert!(state.microtask_pending);
        state.post_view_update(&props, &mut host, &dom);
        assert!(host.syncs > 0 || state.cascade > 0);
    }

    #[core::prelude::v1::test]
    fn mounted_reveal_navigate_and_unmount_lifecycle() {
        let props = make_props(3);
        let mut state = TranscriptListState::new("scope");
        let mut host = Host::new();
        state.sync_model(&props.items, &key_fn, &estimate, &kind, Some(&mut host));
        state.register_row("item-1", true, &mut host);
        let dom = dom_ready(&state, &host, 50.0);
        state.on_mounted(&mut host, true, true);
        assert!(state.listeners_attached && state.attached_handle);
        assert_eq!(host.attached, vec!["scope".to_string()]);
        assert_eq!(host.observed_aux.len(), 2);
        assert!(state.reveal("item-1", &props, &mut host, &dom));
        assert_eq!(host.navigations.len(), 1);
        assert_eq!(host.navigations[0].0.row, "item-1");
        state.release();
        assert_eq!(state.requested, None);
        let navigated = state.navigate_to(1, &props, &mut host, &dom);
        assert_eq!(navigated.as_deref(), Some("item-1"));
        assert!(state.navigate_to(9, &props, &mut host, &dom).is_none());
        assert!(!state.reveal("missing", &props, &mut host, &dom));
        state.apply_layout(&props, &mut host, &dom);
        state.on_before_unmount(&mut host);
        assert!(state.disposed);
        assert!(!state.listeners_attached && !state.attached_handle);
        assert_eq!(host.detached, vec!["scope".to_string()]);
    }
}
