//! Port of `apps/desktop/src/renderer/composables/useNativeTerminal.ts` (690 lines).
//!
//! The TS store is a Vue-reactive map of per-session terminal buckets. Rust keeps
//! the whole state machine (the bucket map, the draft bucket, LRU eviction,
//! draft migration with merge tombstones, output/exit routing with a bounded
//! replay buffer, panel/dock tab moves and pending creates) and injects the
//! Electron bridge through [`NativeTerminalHost`].
//!
//! Promise choreography maps to tokens, like `sessionInfo.rs`: a create is
//! `begin_*` (records the in-flight token and runs the spawn) plus
//! `settle_create` (the continuation and `.finally` cleanup). `newTab` and
//! `restartTab` run both halves at once, exactly like awaiting the TS promise;
//! `ensureTab`, `toggle`, `openPanel`, `beginPanelTab` and `beginRestartTab`
//! return the token so a caller can settle it later, like the promise they hold.
//!
//! Bridge members are optional in TS (`typeof bridge.x === 'function'`): every
//! [`NativeTerminalHost`] member defaults to absent, and
//! [`NativeTerminalBridgeMembers`] restricts a complete host to the members a
//! partial bridge provides. `onNativeTerminalOutput` / `onNativeTerminalExit`
//! take the store's callbacks and return their unsubscribe functions.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;

use crate::apps::desktop::src::main::ipc::bridge::systemBridge::NativeTerminalCreateOptions;
use crate::apps::desktop::src::renderer::composables::terminalInstances::mark_terminal_instance_moving;
use crate::apps::desktop::src::shared::terminal_activity::{
    normalize_terminal_ssh_target, NativeTerminalSshTarget, TerminalActivity,
};

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/composables/useNativeTerminal.ts";
pub const TS_LINES: usize = 690;

pub const TS_FUNCTIONS: &[&str] = &["canUseNativeTerminal", "nativeTerminalDraftKey", "createNativeTerminalStore", "useNativeTerminal"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("NativeTerminalTab", "interface"),
    ("NativeTerminalStore", "interface"),
    ("MAX_TERMINAL_SESSIONS", "const"),
    ("canUseNativeTerminal", "function"),
    ("nativeTerminalDraftKey", "function"),
    ("createNativeTerminalStore", "function"),
    ("useNativeTerminal", "function"),
];

pub const MAX_TERMINAL_SESSIONS: i64 = 10;

const DRAFT_KEY: &str = "__draft__";

pub const MAX_PENDING_SIZE: usize = 256 * 1024;
pub const MAX_PENDING_CHUNKS: usize = 1000;

/// `nativeTerminalDraftKey(workspaceId)`.
pub fn native_terminal_draft_key(workspace_id: Option<&str>) -> String {
    format!("{}:{}", DRAFT_KEY, workspace_id.unwrap_or("none"))
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NativeTerminalTabStatus {
    #[default]
    Running,
    Exited,
}

impl NativeTerminalTabStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Exited => "exited",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "running" => Some(Self::Running),
            "exited" => Some(Self::Exited),
            _ => None,
        }
    }
}

/// `NativeTerminalTab`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NativeTerminalTab {
    pub id: String,
    pub shell: String,
    pub binary: Option<String>,
    pub cwd: String,
    pub ssh: Option<NativeTerminalSshTarget>,
    pub status: NativeTerminalTabStatus,
    pub exitCode: Option<i64>,
}

impl NativeTerminalTab {
    /// `toRunningTab(info, ssh)`:
    /// `{ id, shell, cwd, ...(ssh !== undefined ? { ssh } : {}), status: 'running', exitCode: null }`.
    pub fn running(info: &NativeTerminalInfo, ssh: Option<NativeTerminalSshTarget>) -> Self {
        Self {
            id: info.id.clone(),
            shell: info.shell.clone(),
            binary: None,
            cwd: info.cwd.clone(),
            ssh,
            status: NativeTerminalTabStatus::Running,
            exitCode: None,
        }
    }
}

impl crate::packages::app_client::src::lib::panel_tab_drag::ReorderableTab for NativeTerminalTab {
    fn id(&self) -> &str {
        &self.id
    }
}

/// `{ id, shell, cwd }` returned by `createNativeTerminal`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NativeTerminalInfo {
    pub id: String,
    pub shell: String,
    pub cwd: String,
}

/// The `{ cols?: number; rows?: number }` size argument.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TerminalSize {
    pub cols: Option<f64>,
    pub rows: Option<f64>,
}

impl TerminalSize {
    pub fn new(cols: Option<f64>, rows: Option<f64>) -> Self {
        Self { cols, rows }
    }
}

/// Which tab list of a bucket a spawn appends to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TabList {
    Tabs,
    PanelTabs,
}

/// The inflight slots `adoptInflightInto` can fill.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InflightSlot {
    Inflight,
    PanelInflight,
}

/// `SessionBucket`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SessionBucket {
    pub key: String,
    pub tabs: Vec<NativeTerminalTab>,
    pub panelTabs: Vec<NativeTerminalTab>,
    pub activeTabId: Option<String>,
    pub open: bool,
    pub inflight: Option<u64>,
    pub panelInflight: Option<u64>,
    pub pending: i64,
    pub lastUsed: i64,
    pub mergedInto: Option<u64>,
    /// Object identity of this bucket instance (`buckets.get(key) === bucket`).
    pub instance: u64,
}

impl SessionBucket {
    fn empty(key: &str, instance: u64) -> Self {
        Self {
            key: key.to_string(),
            instance,
            ..Default::default()
        }
    }

    /// `isEmptyBucket`: no tabs, no in-flight creates and nothing pending.
    fn is_empty(&self) -> bool {
        self.tabs.is_empty()
            && self.panelTabs.is_empty()
            && self.inflight.is_none()
            && self.panelInflight.is_none()
            && self.pending == 0
    }

    fn list(&self, list: TabList) -> &Vec<NativeTerminalTab> {
        match list {
            TabList::Tabs => &self.tabs,
            TabList::PanelTabs => &self.panelTabs,
        }
    }

    fn list_mut(&mut self, list: TabList) -> &mut Vec<NativeTerminalTab> {
        match list {
            TabList::Tabs => &mut self.tabs,
            TabList::PanelTabs => &mut self.panelTabs,
        }
    }

    fn slot(&self, slot: InflightSlot) -> Option<u64> {
        match slot {
            InflightSlot::Inflight => self.inflight,
            InflightSlot::PanelInflight => self.panelInflight,
        }
    }

    fn set_slot(&mut self, slot: InflightSlot, value: Option<u64>) {
        match slot {
            InflightSlot::Inflight => self.inflight = value,
            InflightSlot::PanelInflight => self.panelInflight = value,
        }
    }

    fn find(&self, id: &str) -> Option<&NativeTerminalTab> {
        self.tabs.iter().chain(self.panelTabs.iter()).find(|item| item.id == id)
    }

    fn find_mut(&mut self, id: &str) -> Option<&mut NativeTerminalTab> {
        if let Some(index) = self.tabs.iter().position(|item| item.id == id) {
            return self.tabs.get_mut(index);
        }
        self.panelTabs.iter_mut().find(|item| item.id == id)
    }
}

/// A `Map<string, SessionBucket>` with JS insertion order.
#[derive(Clone, Debug, Default)]
struct OrderedBuckets {
    entries: Vec<SessionBucket>,
}

impl OrderedBuckets {
    fn get(&self, key: &str) -> Option<&SessionBucket> {
        self.entries.iter().find(|bucket| bucket.key == key)
    }

    fn get_mut(&mut self, key: &str) -> Option<&mut SessionBucket> {
        self.entries.iter_mut().find(|bucket| bucket.key == key)
    }

    fn contains_key(&self, key: &str) -> bool {
        self.entries.iter().any(|bucket| bucket.key == key)
    }

    /// `Map.set`: replaces in place when the key exists, appends otherwise.
    fn insert(&mut self, bucket: SessionBucket) {
        match self.entries.iter_mut().find(|entry| entry.key == bucket.key) {
            Some(entry) => *entry = bucket,
            None => self.entries.push(bucket),
        }
    }

    fn remove(&mut self, key: &str) -> Option<SessionBucket> {
        let index = self.entries.iter().position(|bucket| bucket.key == key)?;
        Some(self.entries.remove(index))
    }

    fn keys(&self) -> Vec<String> {
        self.entries.iter().map(|bucket| bucket.key.clone()).collect()
    }

    fn values(&self) -> impl Iterator<Item = &SessionBucket> {
        self.entries.iter()
    }

    fn values_mut(&mut self) -> impl Iterator<Item = &mut SessionBucket> {
        self.entries.iter_mut()
    }

    fn len(&self) -> usize {
        self.entries.len()
    }
}

fn reborrow<'a>(host: &'a mut Option<&mut dyn NativeTerminalHost>) -> Option<&'a mut dyn NativeTerminalHost> {
    match host {
        Some(host) => Some(*host),
        None => None,
    }
}

/// The `window.kimiDesktop` terminal surface (see `terminal-activity.ts`).
/// Optional members default to absent, matching the TS `typeof` checks.
pub trait NativeTerminalHost {
    /// Member presence behind `typeof bridge.x === 'function'`.
    fn has_member(&self, member: &str) -> bool {
        let _ = member;
        true
    }

    /// `inspectNativeTerminals`; `None` means the member is missing.
    fn inspect_native_terminals(&mut self, ids: &[String]) -> Option<Vec<TerminalActivity>> {
        let _ = ids;
        None
    }

    /// `createNativeTerminal(opts)`.
    fn create_native_terminal(&mut self, options: &NativeTerminalCreateOptions) -> Result<NativeTerminalInfo, String>;

    fn native_terminal_input(&mut self, id: &str, data: &str) {
        let _ = (id, data);
    }

    fn native_terminal_resize(&mut self, id: &str, cols: f64, rows: f64) {
        let _ = (id, cols, rows);
    }

    fn close_native_terminal(&mut self, id: &str) {
        let _ = id;
    }

    /// `onNativeTerminalOutput`; `None` means the member is missing.
    fn on_native_terminal_output(&mut self, callback: Box<dyn FnMut(&str, &str)>) -> Option<Box<dyn FnOnce()>> {
        let _ = callback;
        None
    }

    /// `onNativeTerminalExit`; `None` means the member is missing.
    fn on_native_terminal_exit(&mut self, callback: Box<dyn FnMut(&str, Option<i64>)>) -> Option<Box<dyn FnOnce()>> {
        let _ = callback;
        None
    }
}

/// A host that provides only the listed bridge members.
pub struct NativeTerminalBridgeMembers<'a> {
    inner: &'a mut dyn NativeTerminalHost,
    members: HashSet<&'static str>,
}

impl<'a> NativeTerminalBridgeMembers<'a> {
    pub fn new(inner: &'a mut dyn NativeTerminalHost, members: &[&'static str]) -> Self {
        Self { inner, members: members.iter().copied().collect() }
    }

    pub fn has(&self, member: &str) -> bool {
        self.members.contains(member)
    }
}

impl NativeTerminalHost for NativeTerminalBridgeMembers<'_> {
    fn has_member(&self, member: &str) -> bool {
        self.has(member)
    }

    fn inspect_native_terminals(&mut self, ids: &[String]) -> Option<Vec<TerminalActivity>> {
        if !self.has("inspectNativeTerminals") {
            return None;
        }
        self.inner.inspect_native_terminals(ids)
    }

    fn create_native_terminal(&mut self, options: &NativeTerminalCreateOptions) -> Result<NativeTerminalInfo, String> {
        self.inner.create_native_terminal(options)
    }

    fn native_terminal_input(&mut self, id: &str, data: &str) {
        if self.has("nativeTerminalInput") {
            self.inner.native_terminal_input(id, data);
        }
    }

    fn native_terminal_resize(&mut self, id: &str, cols: f64, rows: f64) {
        if self.has("nativeTerminalResize") {
            self.inner.native_terminal_resize(id, cols, rows);
        }
    }

    fn close_native_terminal(&mut self, id: &str) {
        if self.has("closeNativeTerminal") {
            self.inner.close_native_terminal(id);
        }
    }

    fn on_native_terminal_output(&mut self, callback: Box<dyn FnMut(&str, &str)>) -> Option<Box<dyn FnOnce()>> {
        if !self.has("onNativeTerminalOutput") {
            return None;
        }
        self.inner.on_native_terminal_output(callback)
    }

    fn on_native_terminal_exit(&mut self, callback: Box<dyn FnMut(&str, Option<i64>)>) -> Option<Box<dyn FnOnce()>> {
        if !self.has("onNativeTerminalExit") {
            return None;
        }
        self.inner.on_native_terminal_exit(callback)
    }
}

/// `canUseNativeTerminal(bridge)`: the bridge exists and provides `create`,
/// `onNativeTerminalOutput` and `onNativeTerminalExit`.
pub fn can_use_native_terminal(bridge: Option<&dyn NativeTerminalHost>) -> bool {
    bridge.is_some_and(|bridge| {
        bridge.has_member("createNativeTerminal")
            && bridge.has_member("onNativeTerminalOutput")
            && bridge.has_member("onNativeTerminalExit")
    })
}

/// `toSshTarget(hostId, host)`: normalize the host record or throw.
pub fn to_ssh_target(host_id: &str, host: Option<&Value>) -> Result<NativeTerminalSshTarget, String> {
    normalize_terminal_ssh_target(host).ok_or_else(|| format!("SSH host \"{}\" is not configured", host_id))
}

/// The `hostsStore()` / `workspacesStore()` reads `activeWorkspaceSshTarget`
/// performs.
pub trait NativeTerminalHosts {
    fn visible_workspace_host_id(&self) -> Option<String>;
    fn host_for(&self, host_id: &str) -> Option<Value>;
    fn loaded(&self) -> bool;
    fn load(&mut self) -> Result<Vec<Value>, String>;
}

/// `activeWorkspaceSshTarget()`: the visible workspace's host id, its host
/// record (loading the hosts when it is not loaded yet) and the normalized ssh
/// target. The TS `Promise` branch (`store.load().then(...)`) maps to the
/// synchronous `load` followed by the same lookup; a rejection is the `Err`.
pub fn active_workspace_ssh_target(
    hosts: &mut dyn NativeTerminalHosts,
) -> Result<Option<NativeTerminalSshTarget>, String> {
    let Some(host_id) = hosts.visible_workspace_host_id() else {
        return Ok(None);
    };
    let host = hosts.host_for(&host_id);
    if host.is_some() || hosts.loaded() {
        return to_ssh_target(&host_id, host.as_ref()).map(Some);
    }
    hosts.load()?;
    to_ssh_target(&host_id, hosts.host_for(&host_id).as_ref()).map(Some)
}

type OutputHandler = Rc<dyn Fn(&str, bool)>;
type ExitHandler = Rc<dyn Fn(Option<i64>)>;

#[derive(Clone, Debug, Default, PartialEq)]
struct PendingOutput {
    chunks: Vec<String>,
    size: usize,
    truncated: bool,
}

#[derive(Clone, Debug, PartialEq)]
enum CreateContinuation {
    /// `newTabInto`: append the tab to a bucket list.
    Append { list: TabList },
    /// `restartTab`: replace an existing dock tab.
    Restart { target_id: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ErrorTarget {
    /// `error.value` (dock tabs, restarts).
    Global,
    /// The `spawnError` local captured by `newPanelTab`'s `reportError`.
    Capture,
}

/// One pending create, i.e. the unresolved promise of `newTabInto` /
/// `restartTab`.
#[derive(Clone)]
struct PendingCreate {
    bucket_instance: u64,
    continuation: CreateContinuation,
    info: Option<NativeTerminalInfo>,
    error: Option<String>,
    ssh: Option<NativeTerminalSshTarget>,
    error_target: ErrorTarget,
    still_valid: Option<Rc<dyn Fn() -> bool>>,
}

/// The settled value of one create.
#[derive(Clone, Debug, Default, PartialEq)]
struct CreateSettled {
    tab: Option<NativeTerminalTab>,
    error: Option<String>,
}

/// `newPanelTab`'s `{ tab, error }`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PanelTabSpawn {
    pub tab: Option<NativeTerminalTab>,
    pub error: Option<String>,
}

/// The state behind [`NativeTerminalStore`].
pub struct NativeTerminalState {
    available: bool,
    buckets: OrderedBuckets,
    tombstones: BTreeMap<u64, SessionBucket>,
    current_key: String,
    error: Option<String>,
    lru_clock: i64,
    output_handlers: BTreeMap<String, Vec<(u64, OutputHandler)>>,
    exit_handlers: BTreeMap<String, Vec<(u64, ExitHandler)>>,
    pending_output: BTreeMap<String, PendingOutput>,
    pending_exits: BTreeMap<String, Option<i64>>,
    creates: BTreeMap<u64, PendingCreate>,
    guards: BTreeMap<u64, HashSet<u64>>,
    next_task: u64,
    next_handler: u64,
    next_instance: u64,
    resolve_ssh: Box<dyn FnMut() -> Result<Option<NativeTerminalSshTarget>, String>>,
    off_output: Option<Box<dyn FnOnce()>>,
    off_exit: Option<Box<dyn FnOnce()>>,
}

impl NativeTerminalState {
    pub fn new(
        available: bool,
        resolve_ssh: impl FnMut() -> Result<Option<NativeTerminalSshTarget>, String> + 'static,
    ) -> Self {
        let mut buckets = OrderedBuckets::default();
        buckets.insert(SessionBucket::empty(DRAFT_KEY, 1));
        Self {
            available,
            buckets,
            tombstones: BTreeMap::new(),
            current_key: DRAFT_KEY.to_string(),
            error: None,
            lru_clock: 0,
            output_handlers: BTreeMap::new(),
            exit_handlers: BTreeMap::new(),
            pending_output: BTreeMap::new(),
            pending_exits: BTreeMap::new(),
            creates: BTreeMap::new(),
            guards: BTreeMap::new(),
            next_task: 1,
            next_handler: 0,
            next_instance: 1,
            resolve_ssh: Box::new(resolve_ssh),
            off_output: None,
            off_exit: None,
        }
    }

    // ----- instance helpers ----------------------------------------------

    fn new_instance(&mut self) -> u64 {
        self.next_instance += 1;
        self.next_instance
    }

    fn bucket_by_instance(&self, instance: u64) -> Option<SessionBucket> {
        if let Some(bucket) = self.buckets.values().find(|bucket| bucket.instance == instance) {
            return Some(bucket.clone());
        }
        self.tombstones.get(&instance).cloned()
    }

    fn bucket_instance_mut(&mut self, instance: u64) -> Option<&mut SessionBucket> {
        self.buckets.values_mut().find(|bucket| bucket.instance == instance)
    }

    fn adjust_pending(&mut self, instance: u64, delta: i64) {
        if let Some(bucket) = self.buckets.values_mut().find(|bucket| bucket.instance == instance) {
            bucket.pending += delta;
            return;
        }
        if let Some(bucket) = self.tombstones.get_mut(&instance) {
            bucket.pending += delta;
            if bucket.pending == 0 {
                self.prune_tombstone(instance);
            }
        }
    }

    /// A tombstone is only kept while something still points at it: a pending
    /// create's bucket, a live bucket's `mergedInto`, or a non-zero count.
    fn prune_tombstone(&mut self, instance: u64) {
        let referenced_by_create = self.creates.values().any(|create| create.bucket_instance == instance);
        let merged_from_live = self.buckets.values().any(|bucket| bucket.mergedInto == Some(instance));
        let pending_nonzero = self.tombstones.get(&instance).map(|bucket| bucket.pending != 0).unwrap_or(false);
        if !referenced_by_create && !merged_from_live && !pending_nonzero {
            self.tombstones.remove(&instance);
        }
    }

    // ----- bucket lifecycle ----------------------------------------------

    fn current_bucket(&mut self, mut host: Option<&mut dyn NativeTerminalHost>) -> u64 {
        if !self.buckets.contains_key(&self.current_key) {
            let instance = self.new_instance();
            let mut bucket = SessionBucket::empty(&self.current_key, instance);
            self.lru_clock += 1;
            bucket.lastUsed = self.lru_clock;
            self.buckets.insert(bucket);
            self.evict_if_needed(reborrow(&mut host));
        }
        self.buckets.get(&self.current_key).map(|bucket| bucket.instance).unwrap_or(0)
    }

    fn evict_if_needed(&mut self, mut host: Option<&mut dyn NativeTerminalHost>) {
        let current = self.current_key.clone();
        let empties: Vec<String> = self
            .buckets
            .values()
            .filter(|bucket| bucket.key != current && bucket.is_empty())
            .map(|bucket| bucket.key.clone())
            .collect();
        for key in empties {
            self.destroy_bucket(&key, reborrow(&mut host));
        }
        let live: Vec<(String, i64)> = self
            .buckets
            .values()
            .filter(|bucket| !bucket.is_empty())
            .map(|bucket| (bucket.key.clone(), bucket.lastUsed))
            .collect();
        if live.len() as i64 <= MAX_TERMINAL_SESSIONS {
            return;
        }
        let mut oldest: Option<(String, i64)> = None;
        for (key, last_used) in live {
            if key == current {
                continue;
            }
            if oldest.as_ref().map_or(true, |(_, used)| last_used < *used) {
                oldest = Some((key, last_used));
            }
        }
        if let Some((key, _)) = oldest {
            self.destroy_bucket(&key, reborrow(&mut host));
        }
    }

    fn destroy_bucket(&mut self, key: &str, mut host: Option<&mut dyn NativeTerminalHost>) {
        let Some(mut bucket) = self.buckets.remove(key) else {
            return;
        };
        let ids: Vec<String> = bucket.tabs.iter().chain(bucket.panelTabs.iter()).map(|tab| tab.id.clone()).collect();
        for id in ids {
            if let Some(host) = reborrow(&mut host) {
                host.close_native_terminal(&id);
            }
            self.drop_tab_routing(&id);
        }
        bucket.tabs.clear();
        bucket.panelTabs.clear();
        bucket.activeTabId = None;
        self.tombstones.insert(bucket.instance, bucket);
    }

    /// `resolveHome`: follow `mergedInto` while the bucket is not the map entry
    /// at its own key (`buckets.get(home.key) !== home`).
    fn resolve_home_instance(&self, instance: u64) -> Option<SessionBucket> {
        let mut home = self.bucket_by_instance(instance)?;
        for _ in 0..=self.buckets.len() + self.tombstones.len() + 1 {
            if self.buckets.get(&home.key).map(|bucket| bucket.instance) == Some(home.instance) {
                return Some(home);
            }
            match home.mergedInto {
                Some(next) => home = self.bucket_by_instance(next)?,
                None => return None,
            }
        }
        None
    }

    // ----- routing --------------------------------------------------------

    fn drop_tab_routing(&mut self, id: &str) {
        self.output_handlers.remove(id);
        self.exit_handlers.remove(id);
        self.pending_output.remove(id);
        self.pending_exits.remove(id);
    }

    fn mark_exited(&mut self, id: &str, exit_code: Option<i64>) {
        for bucket in self.buckets.values_mut() {
            if let Some(tab) = bucket.find_mut(id) {
                tab.status = NativeTerminalTabStatus::Exited;
                tab.exitCode = exit_code;
                return;
            }
        }
        self.pending_exits.insert(id.to_string(), exit_code);
    }

    /// `bridge.onNativeTerminalOutput((id, data) => ...)`: route to the
    /// subscribers, or buffer a bounded tail for the next subscriber.
    pub fn handle_output(&mut self, id: &str, data: &str) {
        let callbacks: Vec<OutputHandler> = self
            .output_handlers
            .get(id)
            .filter(|handlers| !handlers.is_empty())
            .map(|handlers| handlers.iter().map(|(_, handler)| handler.clone()).collect())
            .unwrap_or_default();
        if !callbacks.is_empty() {
            for handler in callbacks {
                handler(data, false);
            }
            return;
        }
        let pending = self.pending_output.entry(id.to_string()).or_default();
        pending.chunks.push(data.to_string());
        pending.size += js_string_length(data);
        while pending.chunks.len() > MAX_PENDING_CHUNKS || pending.size > MAX_PENDING_SIZE {
            let first = pending.chunks.first().cloned().unwrap_or_default();
            let first_len = js_string_length(&first);
            let excess = pending.size as isize - MAX_PENDING_SIZE as isize;
            if pending.chunks.len() <= MAX_PENDING_CHUNKS && first_len as isize > excess {
                pending.chunks[0] = js_slice_from_signed(&first, excess);
                pending.size = (pending.size as isize - excess) as usize;
            } else {
                pending.chunks.remove(0);
                pending.size = pending.size.saturating_sub(first_len);
            }
            pending.truncated = true;
        }
    }

    /// `bridge.onNativeTerminalExit((id, exitCode) => ...)`.
    pub fn handle_exit(&mut self, id: &str, exit_code: Option<i64>) {
        self.mark_exited(id, exit_code);
        let callbacks: Vec<ExitHandler> = self
            .exit_handlers
            .get(id)
            .map(|handlers| handlers.iter().map(|(_, handler)| handler.clone()).collect())
            .unwrap_or_default();
        for handler in callbacks {
            handler(exit_code);
        }
    }

    // ----- session switching and migration --------------------------------

    fn switch_session(&mut self, key: Option<&str>, mut host: Option<&mut dyn NativeTerminalHost>) {
        let previous_key = self.current_key.clone();
        self.current_key = key.map(str::to_string).unwrap_or_else(|| DRAFT_KEY.to_string());
        let previous_empty = self.buckets.get(&previous_key).map(|bucket| bucket.is_empty()).unwrap_or(false);
        if previous_empty && previous_key != self.current_key {
            self.destroy_bucket(&previous_key, reborrow(&mut host));
        }
        if self.buckets.contains_key(&self.current_key) {
            self.lru_clock += 1;
            let clock = self.lru_clock;
            if let Some(bucket) = self.buckets.get_mut(&self.current_key) {
                bucket.lastUsed = clock;
            }
        }
    }

    fn migrate_draft_to(&mut self, from_key: &str, to_key: &str, host: Option<&mut dyn NativeTerminalHost>) {
        if from_key == to_key {
            return;
        }
        let Some(draft) = self.buckets.get(from_key).cloned() else {
            return;
        };
        if draft.tabs.is_empty()
            && draft.panelTabs.is_empty()
            && !draft.open
            && draft.inflight.is_none()
            && draft.panelInflight.is_none()
        {
            return;
        }
        if let Some(target) = self.buckets.get(to_key).cloned() {
            let mut tabs = target.tabs.clone();
            tabs.extend(draft.tabs.iter().cloned());
            let mut panel_tabs = target.panelTabs.clone();
            panel_tabs.extend(draft.panelTabs.iter().cloned());
            let active = target.activeTabId.clone().or(draft.activeTabId.clone());
            let open = target.open || draft.open;
            if let Some(bucket) = self.buckets.get_mut(from_key) {
                bucket.tabs = tabs;
                bucket.panelTabs = panel_tabs;
                bucket.activeTabId = active;
                bucket.open = open;
            }
            self.adopt_inflight_into(draft.instance, InflightSlot::Inflight, &[draft.inflight, target.inflight]);
            self.adopt_inflight_into(draft.instance, InflightSlot::PanelInflight, &[draft.panelInflight, target.panelInflight]);
            if let Some(mut tombstone) = self.buckets.remove(to_key) {
                tombstone.mergedInto = Some(draft.instance);
                self.tombstones.insert(tombstone.instance, tombstone);
            }
        }
        // `buckets.delete(fromKey); draft.key = toKey; buckets.set(toKey, draft)`:
        // when the target slot still exists, `set` keeps its position.
        if let Some(mut bucket) = self.buckets.remove(from_key) {
            bucket.key = to_key.to_string();
            if let Some(existing) = self.buckets.get_mut(to_key) {
                *existing = bucket;
            } else {
                self.buckets.insert(bucket);
            }
        }
    }

    /// `adoptInflightInto`: guard every live promise until all of them settle.
    fn adopt_inflight_into(&mut self, bucket_instance: u64, slot: InflightSlot, promises: &[Option<u64>]) {
        let mut members: HashSet<u64> = HashSet::new();
        for promise in promises.iter().flatten() {
            if let Some(guard_members) = self.guards.get(promise) {
                members.extend(guard_members.iter().copied());
            } else if self.creates.contains_key(promise) {
                members.insert(*promise);
            }
        }
        if members.is_empty() {
            return;
        }
        self.next_task += 1;
        let guard = self.next_task;
        self.guards.insert(guard, members);
        if let Some(bucket) = self.bucket_instance_mut(bucket_instance) {
            bucket.set_slot(slot, Some(guard));
        }
    }

    /// The `.finally` of a settled promise: clear raw slots and empty guards.
    fn settle_token(&mut self, id: u64) {
        for bucket in self.buckets.values_mut() {
            if bucket.inflight == Some(id) {
                bucket.inflight = None;
            }
            if bucket.panelInflight == Some(id) {
                bucket.panelInflight = None;
            }
        }
        let mut emptied = Vec::new();
        for (guard, members) in self.guards.iter_mut() {
            members.remove(&id);
            if members.is_empty() {
                emptied.push(*guard);
            }
        }
        for guard in emptied {
            self.guards.remove(&guard);
            for bucket in self.buckets.values_mut() {
                if bucket.inflight == Some(guard) {
                    bucket.inflight = None;
                }
                if bucket.panelInflight == Some(guard) {
                    bucket.panelInflight = None;
                }
            }
        }
    }

    fn destroy_session(&mut self, key: &str, mut host: Option<&mut dyn NativeTerminalHost>) {
        if self.buckets.contains_key(key) {
            self.destroy_bucket(key, reborrow(&mut host));
        }
    }

    // ----- spawning -------------------------------------------------------

    fn begin_append(
        &mut self,
        bucket_instance: u64,
        list: TabList,
        cwd: Option<&str>,
        size: Option<TerminalSize>,
        error_target: ErrorTarget,
        still_valid: Option<Rc<dyn Fn() -> bool>>,
        host: &mut dyn NativeTerminalHost,
    ) -> Option<u64> {
        if !self.available {
            return None;
        }
        if error_target == ErrorTarget::Global {
            self.error = None;
        }
        self.adjust_pending(bucket_instance, 1);
        let ssh = match (self.resolve_ssh)() {
            Ok(ssh) => ssh,
            Err(message) => {
                let token = self.next_task;
                self.next_task += 1;
                self.creates.insert(
                    token,
                    PendingCreate {
                        bucket_instance,
                        continuation: CreateContinuation::Append { list },
                        info: None,
                        error: Some(message),
                        ssh: None,
                        error_target,
                        still_valid,
                    },
                );
                return Some(token);
            }
        };
        let options = NativeTerminalCreateOptions {
            cwd: cwd.map(str::to_string),
            cols: size.and_then(|size| size.cols),
            rows: size.and_then(|size| size.rows),
            ssh: ssh.clone(),
        };
        let result = host.create_native_terminal(&options);
        let token = self.next_task;
        self.next_task += 1;
        let (info, error) = match result {
            Ok(info) => (Some(info), None),
            Err(message) => (None, Some(message)),
        };
        self.creates.insert(
            token,
            PendingCreate { bucket_instance, continuation: CreateContinuation::Append { list }, info, error, ssh, error_target, still_valid },
        );
        Some(token)
    }

    fn begin_restart(
        &mut self,
        id: &str,
        size: Option<TerminalSize>,
        mut host: Option<&mut dyn NativeTerminalHost>,
    ) -> Option<u64> {
        let instance = self.current_bucket(reborrow(&mut host));
        let existing = self
            .bucket_instance_mut(instance)
            .and_then(|bucket| bucket.tabs.iter().find(|tab| tab.id == id))
            .cloned();
        let existing = existing?;
        if !self.available {
            return None;
        }
        let host = reborrow(&mut host)?;
        let cwd = existing.cwd.clone();
        self.error = None;
        let ssh = match existing.ssh.clone() {
            Some(ssh) => Ok(Some(ssh)),
            None => (self.resolve_ssh)(),
        };
        let token = self.next_task;
        self.next_task += 1;
        let (info, error, ssh) = match ssh {
            Ok(ssh) => {
                let options = NativeTerminalCreateOptions {
                    cwd: Some(cwd),
                    cols: size.and_then(|size| size.cols),
                    rows: size.and_then(|size| size.rows),
                    ssh: ssh.clone(),
                };
                match host.create_native_terminal(&options) {
                    Ok(info) => (Some(info), None, ssh),
                    Err(message) => (None, Some(message), ssh),
                }
            }
            Err(message) => (None, Some(message), None),
        };
        self.creates.insert(
            token,
            PendingCreate {
                bucket_instance: instance,
                continuation: CreateContinuation::Restart { target_id: id.to_string() },
                info,
                error,
                ssh,
                error_target: ErrorTarget::Global,
                still_valid: None,
            },
        );
        Some(token)
    }

    fn settle_create_detailed(&mut self, token: u64, host: Option<&mut dyn NativeTerminalHost>) -> CreateSettled {
        let Some(mut pending) = self.creates.remove(&token) else {
            return CreateSettled::default();
        };
        if let Some(info) = pending.info.as_ref() {
            let ssh = self
                .bucket_by_instance(pending.bucket_instance)
                .and_then(|bucket| bucket.find(&info.id).and_then(|tab| tab.ssh.clone()));
            if ssh.is_some() {
                pending.ssh = ssh;
            }
        }
        let settled = self.settle_continuation(pending, host);
        self.settle_token(token);
        settled
    }

    fn settle_create(&mut self, token: u64, host: Option<&mut dyn NativeTerminalHost>) -> Option<NativeTerminalTab> {
        self.settle_create_detailed(token, host).tab
    }

    fn settle_continuation(&mut self, pending: PendingCreate, mut host: Option<&mut dyn NativeTerminalHost>) -> CreateSettled {
        let PendingCreate { bucket_instance, continuation, info, error, ssh, error_target, still_valid } = pending;
        let settled_error = error.clone();
        match continuation {
            CreateContinuation::Append { list } => {
                let Some(info) = info else {
                    if error_target == ErrorTarget::Global {
                        self.error = error.clone();
                    }
                    self.adjust_pending(bucket_instance, -1);
                    return CreateSettled { tab: None, error: settled_error };
                };
                let still_valid_now = still_valid.as_ref().map(|check| check()).unwrap_or(true);
                let home = if still_valid_now { self.resolve_home_instance(bucket_instance) } else { None };
                let Some(home) = home else {
                    if let Some(host) = reborrow(&mut host) {
                        host.close_native_terminal(&info.id);
                    }
                    self.drop_tab_routing(&info.id);
                    self.adjust_pending(bucket_instance, -1);
                    return CreateSettled { tab: None, error: settled_error };
                };
                let home_instance = home.instance;
                let mut tab = NativeTerminalTab::running(&info, ssh);
                if let Some(bucket) = self.bucket_instance_mut(home_instance) {
                    bucket.list_mut(list).push(tab.clone());
                    if list == TabList::Tabs {
                        bucket.activeTabId = Some(tab.id.clone());
                    }
                }
                self.lru_clock += 1;
                let clock = self.lru_clock;
                if let Some(bucket) = self.bucket_instance_mut(home_instance) {
                    bucket.lastUsed = clock;
                }
                self.evict_if_needed(reborrow(&mut host));
                if let Some(code) = self.pending_exits.remove(&tab.id) {
                    tab.status = NativeTerminalTabStatus::Exited;
                    tab.exitCode = code;
                    if let Some(stored) = self.bucket_instance_mut(home_instance).and_then(|bucket| bucket.find_mut(&tab.id)) {
                        stored.status = tab.status;
                        stored.exitCode = tab.exitCode;
                    }
                }
                self.adjust_pending(bucket_instance, -1);
                CreateSettled { tab: Some(tab), error: settled_error }
            }
            CreateContinuation::Restart { target_id } => {
                let Some(info) = info else {
                    self.error = error.clone();
                    return CreateSettled { tab: None, error: settled_error };
                };
                let Some(home) = self.resolve_home_instance(bucket_instance) else {
                    if let Some(host) = reborrow(&mut host) {
                        host.close_native_terminal(&info.id);
                    }
                    self.drop_tab_routing(&info.id);
                    return CreateSettled { tab: None, error: settled_error };
                };
                let home_instance = home.instance;
                let current_index = self
                    .bucket_instance_mut(home_instance)
                    .and_then(|bucket| bucket.tabs.iter().position(|tab| tab.id == target_id));
                let Some(current_index) = current_index else {
                    if let Some(host) = reborrow(&mut host) {
                        host.close_native_terminal(&info.id);
                    }
                    self.drop_tab_routing(&info.id);
                    return CreateSettled { tab: None, error: settled_error };
                };
                if let Some(host) = reborrow(&mut host) {
                    host.close_native_terminal(&target_id);
                }
                if let Some(bucket) = self.bucket_instance_mut(home_instance) {
                    bucket.tabs.remove(current_index);
                }
                self.drop_tab_routing(&target_id);
                let mut tab = NativeTerminalTab::running(&info, ssh);
                let bucket = self.bucket_instance_mut(home_instance).expect("home bucket stays in the map");
                let at = current_index.min(bucket.tabs.len());
                bucket.tabs.insert(at, tab.clone());
                bucket.activeTabId = Some(tab.id.clone());
                let code = self.pending_exits.remove(&tab.id);
                if let Some(code) = code {
                    tab.status = NativeTerminalTabStatus::Exited;
                    tab.exitCode = code;
                    let bucket = self.bucket_instance_mut(home_instance).expect("home bucket stays in the map");
                    if let Some(stored) = bucket.find_mut(&tab.id) {
                        stored.status = tab.status;
                        stored.exitCode = tab.exitCode;
                    }
                }
                CreateSettled { tab: Some(tab), error: settled_error }
            }
        }
    }

    fn new_tab(
        &mut self,
        cwd: Option<&str>,
        size: Option<TerminalSize>,
        mut host: Option<&mut dyn NativeTerminalHost>,
    ) -> Option<NativeTerminalTab> {
        let instance = self.current_bucket(reborrow(&mut host));
        let token = {
            let host = reborrow(&mut host)?;
            self.begin_append(instance, TabList::Tabs, cwd, size, ErrorTarget::Global, None, host)
        }?;
        self.settle_create(token, None)
    }

    fn ensure_tab(&mut self, cwd: Option<&str>, mut host: Option<&mut dyn NativeTerminalHost>) -> Option<u64> {
        let instance = self.current_bucket(reborrow(&mut host));
        let spawn = self
            .bucket_by_instance(instance)
            .map(|bucket| bucket.tabs.is_empty() && bucket.inflight.is_none())
            .unwrap_or(false);
        if !spawn {
            return None;
        }
        let host = reborrow(&mut host)?;
        let token = self.begin_append(instance, TabList::Tabs, cwd, None, ErrorTarget::Global, None, host)?;
        if let Some(bucket) = self.bucket_instance_mut(instance) {
            bucket.inflight = Some(token);
        }
        Some(token)
    }

    fn begin_panel_tab(
        &mut self,
        cwd: Option<&str>,
        size: Option<TerminalSize>,
        still_valid: Option<Rc<dyn Fn() -> bool>>,
        mut host: Option<&mut dyn NativeTerminalHost>,
    ) -> u64 {
        let instance = self.current_bucket(reborrow(&mut host));
        let inherited = self.bucket_by_instance(instance).and_then(|bucket| bucket.panelInflight);
        let Some(host) = reborrow(&mut host) else {
            return 0;
        };
        let Some(token) = self.begin_append(instance, TabList::PanelTabs, cwd, size, ErrorTarget::Capture, still_valid, host) else {
            return 0;
        };
        self.adopt_inflight_into(instance, InflightSlot::PanelInflight, &[inherited, Some(token)]);
        token
    }

    fn settle_panel_tab(&mut self, token: u64, host: Option<&mut dyn NativeTerminalHost>) -> PanelTabSpawn {
        if token == 0 {
            return PanelTabSpawn::default();
        }
        let settled = self.settle_create_detailed(token, host);
        PanelTabSpawn { tab: settled.tab, error: settled.error }
    }

    fn toggle(&mut self, cwd: Option<&str>, mut host: Option<&mut dyn NativeTerminalHost>) -> Option<u64> {
        let next = !self.open();
        self.set_open(next, reborrow(&mut host));
        if next {
            self.ensure_tab(cwd, host)
        } else {
            None
        }
    }

    fn open_panel(&mut self, cwd: Option<&str>, mut host: Option<&mut dyn NativeTerminalHost>) -> Option<u64> {
        if self.open() {
            return None;
        }
        self.toggle(cwd, reborrow(&mut host))
    }

    fn close_panel(&mut self, mut host: Option<&mut dyn NativeTerminalHost>) {
        if self.open() {
            self.set_open(false, reborrow(&mut host));
        }
    }

    fn set_open(&mut self, value: bool, mut host: Option<&mut dyn NativeTerminalHost>) {
        let instance = self.current_bucket(reborrow(&mut host));
        if let Some(bucket) = self.bucket_instance_mut(instance) {
            bucket.open = value;
        }
    }

    fn set_active_tab_id(&mut self, value: Option<String>, mut host: Option<&mut dyn NativeTerminalHost>) {
        let instance = self.current_bucket(reborrow(&mut host));
        if let Some(bucket) = self.bucket_instance_mut(instance) {
            bucket.activeTabId = value;
        }
    }

    // ----- tab lists ------------------------------------------------------

    fn close_tab(&mut self, id: &str, mut host: Option<&mut dyn NativeTerminalHost>) {
        let instance = self.current_bucket(reborrow(&mut host));
        let removed = {
            let Some(bucket) = self.bucket_instance_mut(instance) else {
                return;
            };
            let Some(index) = bucket.tabs.iter().position(|tab| tab.id == id) else {
                return;
            };
            let removed = bucket.tabs.remove(index);
            let next = bucket
                .tabs
                .get(index.min(bucket.tabs.len().saturating_sub(1)))
                .map(|tab| tab.id.clone());
            if bucket.activeTabId.as_deref() == Some(id) {
                bucket.activeTabId = next;
            }
            removed
        };
        if let Some(host) = reborrow(&mut host) {
            host.close_native_terminal(&removed.id);
        }
        self.drop_tab_routing(&removed.id);
    }

    fn activate_tab(&mut self, id: &str, mut host: Option<&mut dyn NativeTerminalHost>) {
        let instance = self.current_bucket(reborrow(&mut host));
        let present = self
            .bucket_by_instance(instance)
            .map(|bucket| bucket.tabs.iter().any(|tab| tab.id == id))
            .unwrap_or(false);
        if present {
            self.set_active_tab_id(Some(id.to_string()), host);
        }
    }

    fn move_tab(&mut self, id: &str, index: f64, mut host: Option<&mut dyn NativeTerminalHost>) {
        let instance = self.current_bucket(reborrow(&mut host));
        let next = self
            .bucket_by_instance(instance)
            .and_then(|bucket| reordered_panel_tabs(&bucket.tabs, id, index));
        if let (Some(next), Some(bucket)) = (next, self.bucket_instance_mut(instance)) {
            bucket.tabs = next;
        }
    }

    fn move_tab_to_panel(&mut self, id: &str) -> Option<NativeTerminalTab> {
        let instance = {
            let mut none: Option<&mut dyn NativeTerminalHost> = None;
            self.current_bucket(none.as_deref_mut())
        };
        let bucket = self.bucket_instance_mut(instance)?;
        let index = bucket.tabs.iter().position(|tab| tab.id == id)?;
        let tab = bucket.tabs.remove(index);
        mark_terminal_instance_moving(id);
        bucket.panelTabs.push(tab.clone());
        if bucket.activeTabId.as_deref() == Some(id) {
            bucket.activeTabId = bucket
                .tabs
                .get(index.min(bucket.tabs.len().saturating_sub(1)))
                .map(|tab| tab.id.clone());
        }
        if bucket.tabs.is_empty() {
            bucket.open = false;
        }
        Some(tab)
    }

    fn move_tab_to_bottom(&mut self, id: &str, index: f64, mut host: Option<&mut dyn NativeTerminalHost>) -> Option<NativeTerminalTab> {
        let keys: Vec<String> = self.buckets.keys();
        for key in keys {
            let from = self
                .buckets
                .get(&key)
                .and_then(|bucket| bucket.panelTabs.iter().position(|tab| tab.id == id));
            let Some(from) = from else {
                continue;
            };
            let tab = self.buckets.get_mut(&key).map(|bucket| bucket.panelTabs.remove(from));
            let Some(tab) = tab else {
                return None;
            };
            mark_terminal_instance_moving(id);
            let instance = self.current_bucket(reborrow(&mut host));
            let bucket = self.bucket_instance_mut(instance)?;
            let at = (index.trunc().max(0.0).min(bucket.tabs.len() as f64)) as usize;
            bucket.tabs.insert(at, tab.clone());
            bucket.activeTabId = Some(id.to_string());
            bucket.open = true;
            return Some(tab);
        }
        None
    }

    fn close_panel_tab(&mut self, id: &str, mut host: Option<&mut dyn NativeTerminalHost>) {
        let keys: Vec<String> = self.buckets.keys();
        for key in keys {
            let index = self
                .buckets
                .get(&key)
                .and_then(|bucket| bucket.panelTabs.iter().position(|tab| tab.id == id));
            let Some(index) = index else {
                continue;
            };
            if let Some(bucket) = self.buckets.get_mut(&key) {
                bucket.panelTabs.remove(index);
            }
            if let Some(host) = reborrow(&mut host) {
                host.close_native_terminal(id);
            }
            self.drop_tab_routing(id);
            return;
        }
    }

    fn panel_tab_of(&self, id: &str) -> Option<NativeTerminalTab> {
        self.buckets
            .values()
            .find_map(|bucket| bucket.panelTabs.iter().find(|tab| tab.id == id).cloned())
    }

    fn find_tab(&self, id: &str) -> Option<NativeTerminalTab> {
        self.buckets.values().find_map(|bucket| bucket.find(id).cloned())
    }

    fn set_tab_binary(&mut self, id: &str, binary: String) {
        for bucket in self.buckets.values_mut() {
            if let Some(tab) = bucket.find_mut(id) {
                tab.binary = Some(binary);
                return;
            }
        }
    }

    // ----- io -------------------------------------------------------------

    fn write(&mut self, id: &str, data: &str, mut host: Option<&mut dyn NativeTerminalHost>) {
        let Some(tab) = self.find_tab(id) else {
            return;
        };
        if tab.status != NativeTerminalTabStatus::Running {
            return;
        }
        if let Some(host) = reborrow(&mut host) {
            host.native_terminal_input(id, data);
        }
    }

    fn resize(&mut self, id: &str, cols: f64, rows: f64, mut host: Option<&mut dyn NativeTerminalHost>) {
        let Some(tab) = self.find_tab(id) else {
            return;
        };
        if tab.status != NativeTerminalTabStatus::Running {
            return;
        }
        if let Some(host) = reborrow(&mut host) {
            host.native_terminal_resize(id, cols, rows);
        }
    }

    fn on_output(&mut self, id: &str, callback: impl Fn(&str, bool) + 'static) -> u64 {
        self.next_handler += 1;
        let handle = self.next_handler;
        let handler: OutputHandler = Rc::new(callback);
        self.output_handlers.entry(id.to_string()).or_default().push((handle, handler.clone()));
        let pending = self.pending_output.remove(id);
        if let Some(pending) = pending {
            if pending.truncated {
                handler("", true);
            }
            for chunk in pending.chunks {
                handler(&chunk, false);
            }
        }
        handle
    }

    fn on_exit(&mut self, id: &str, callback: impl Fn(Option<i64>) + 'static) -> u64 {
        self.next_handler += 1;
        let handle = self.next_handler;
        self.exit_handlers.entry(id.to_string()).or_default().push((handle, Rc::new(callback)));
        handle
    }

    fn unsubscribe_output(&mut self, id: &str, handle: u64) {
        if let Some(handlers) = self.output_handlers.get_mut(id) {
            handlers.retain(|(item, _)| *item != handle);
        }
    }

    fn unsubscribe_exit(&mut self, id: &str, handle: u64) {
        if let Some(handlers) = self.exit_handlers.get_mut(id) {
            handlers.retain(|(item, _)| *item != handle);
        }
    }

    // ----- inspection -----------------------------------------------------

    fn inspect(&mut self, ids: &[String], mut host: Option<&mut dyn NativeTerminalHost>) -> Vec<TerminalActivity> {
        let activities = match reborrow(&mut host) {
            Some(host) => host.inspect_native_terminals(ids),
            None => None,
        };
        let Some(activities) = activities else {
            return ids
                .iter()
                .map(|id| {
                    let tab = self.find_tab(id);
                    TerminalActivity {
                        id: id.clone(),
                        state: "unknown".to_string(),
                        binary: tab.as_ref().map(|tab| tab.shell.clone()).unwrap_or_default(),
                        cwd: tab.as_ref().map(|tab| tab.cwd.clone()).unwrap_or_default(),
                        processes: Vec::new(),
                    }
                })
                .collect();
        };
        for activity in &activities {
            let Some(tab) = self.find_tab(&activity.id) else {
                continue;
            };
            if activity.state == "unknown" {
                continue;
            }
            let binary = if activity.binary.is_empty() { tab.shell.clone() } else { activity.binary.clone() };
            self.set_tab_binary(&activity.id, binary);
        }
        activities
    }

    // ----- views ----------------------------------------------------------

    fn tabs(&self) -> Vec<NativeTerminalTab> {
        self.buckets.get(&self.current_key).map(|bucket| bucket.tabs.clone()).unwrap_or_default()
    }

    fn all_tabs(&self) -> Vec<NativeTerminalTab> {
        self.buckets
            .values()
            .flat_map(|bucket| bucket.tabs.iter().chain(bucket.panelTabs.iter()).cloned())
            .collect()
    }

    fn buckets_with_tabs(&self) -> Vec<SessionBucket> {
        self.buckets.values().filter(|bucket| !bucket.tabs.is_empty()).cloned().collect()
    }

    fn active_tab_id(&self) -> Option<String> {
        self.buckets.get(&self.current_key).and_then(|bucket| bucket.activeTabId.clone())
    }

    fn open(&self) -> bool {
        self.buckets.get(&self.current_key).map(|bucket| bucket.open).unwrap_or(false)
    }
}

/// JS `string.length`: UTF-16 code units.
pub fn js_string_length(text: &str) -> usize {
    text.encode_utf16().count()
}

/// JS `string.slice(start)` for a non-negative start.
pub fn js_slice_from(text: &str, start: usize) -> String {
    js_slice_from_signed(text, start as isize)
}

/// JS `string.slice(start)`: a negative start counts from the end.
pub fn js_slice_from_signed(text: &str, start: isize) -> String {
    let units: Vec<u16> = text.encode_utf16().collect();
    let len = units.len() as isize;
    let begin = if start < 0 { (len + start).max(0) } else { start.min(len) };
    String::from_utf16_lossy(&units[begin as usize..])
}

/// The `NativeTerminalStore` interface: a cloneable handle over
/// [`NativeTerminalState`]. The TS writable computeds are getter/setter pairs
/// (`open`/`set_open`, `activeTabId`/`set_active_tab_id`).
#[derive(Clone)]
pub struct NativeTerminalStore {
    state: Rc<RefCell<NativeTerminalState>>,
}

impl NativeTerminalStore {
    /// `createNativeTerminalStore(bridge, resolveSsh)`; `bridge` is
    /// `window.kimiDesktop` (or `None` when `window` is undefined).
    pub fn create(
        bridge: Option<&mut dyn NativeTerminalHost>,
        resolve_ssh: impl FnMut() -> Result<Option<NativeTerminalSshTarget>, String> + 'static,
    ) -> Self {
        let mut bridge = bridge;
        let available = match bridge.as_deref() {
            Some(bridge) => can_use_native_terminal(Some(bridge)),
            None => false,
        };
        let state = Rc::new(RefCell::new(NativeTerminalState::new(available, resolve_ssh)));
        if available {
            if let Some(bridge) = bridge.as_mut() {
                let bridge: &mut dyn NativeTerminalHost = &mut **bridge;
                let weak = Rc::downgrade(&state);
                let off = bridge.on_native_terminal_output(Box::new(move |id, data| {
                    if let Some(state) = weak.upgrade() {
                        state.borrow_mut().handle_output(id, data);
                    }
                }));
                state.borrow_mut().off_output = off;
                let weak = Rc::downgrade(&state);
                let off = bridge.on_native_terminal_exit(Box::new(move |id, exit_code| {
                    if let Some(state) = weak.upgrade() {
                        state.borrow_mut().handle_exit(id, exit_code);
                    }
                }));
                state.borrow_mut().off_exit = off;
            }
        }
        Self { state }
    }

    pub fn available(&self) -> bool {
        self.state.borrow().available
    }

    pub fn current_key(&self) -> String {
        self.state.borrow().current_key.clone()
    }

    pub fn bucket_keys(&self) -> Vec<String> {
        self.state.borrow().buckets.keys()
    }

    pub fn buckets_with_tabs(&self) -> Vec<SessionBucket> {
        self.state.borrow().buckets_with_tabs()
    }

    pub fn tabs(&self) -> Vec<NativeTerminalTab> {
        self.state.borrow().tabs()
    }

    pub fn all_tabs(&self) -> Vec<NativeTerminalTab> {
        self.state.borrow().all_tabs()
    }

    pub fn active_tab_id(&self) -> Option<String> {
        self.state.borrow().active_tab_id()
    }

    pub fn set_active_tab_id(&self, value: Option<String>, host: Option<&mut dyn NativeTerminalHost>) {
        self.state.borrow_mut().set_active_tab_id(value, host);
    }

    pub fn open(&self) -> bool {
        self.state.borrow().open()
    }

    pub fn set_open(&self, value: bool, host: Option<&mut dyn NativeTerminalHost>) {
        self.state.borrow_mut().set_open(value, host);
    }

    pub fn error(&self) -> Option<String> {
        self.state.borrow().error.clone()
    }

    pub fn bucket(&self, key: &str) -> Option<SessionBucket> {
        self.state.borrow().buckets.get(key).cloned()
    }

    pub fn find_tab(&self, id: &str) -> Option<NativeTerminalTab> {
        self.state.borrow().find_tab(id)
    }

    pub fn switch_session(&self, key: Option<&str>, host: Option<&mut dyn NativeTerminalHost>) {
        self.state.borrow_mut().switch_session(key, host);
    }

    pub fn migrate_draft_to(&self, from_key: &str, to_key: &str, host: Option<&mut dyn NativeTerminalHost>) {
        self.state.borrow_mut().migrate_draft_to(from_key, to_key, host);
    }

    pub fn destroy_session(&self, key: &str, host: Option<&mut dyn NativeTerminalHost>) {
        self.state.borrow_mut().destroy_session(key, host);
    }

    pub fn toggle(&self, cwd: Option<&str>, host: Option<&mut dyn NativeTerminalHost>) -> Option<u64> {
        self.state.borrow_mut().toggle(cwd, host)
    }

    pub fn open_panel(&self, cwd: Option<&str>, host: Option<&mut dyn NativeTerminalHost>) -> Option<u64> {
        self.state.borrow_mut().open_panel(cwd, host)
    }

    pub fn close_panel(&self, host: Option<&mut dyn NativeTerminalHost>) {
        self.state.borrow_mut().close_panel(host);
    }

    pub fn ensure_tab(&self, cwd: Option<&str>, host: Option<&mut dyn NativeTerminalHost>) -> Option<u64> {
        self.state.borrow_mut().ensure_tab(cwd, host)
    }

    pub fn new_tab(
        &self,
        cwd: Option<&str>,
        size: Option<TerminalSize>,
        host: Option<&mut dyn NativeTerminalHost>,
    ) -> Option<NativeTerminalTab> {
        self.state.borrow_mut().new_tab(cwd, size, host)
    }

    /// Settles a token returned by [`Self::ensure_tab`], [`Self::toggle`],
    /// [`Self::open_panel`], [`Self::begin_panel_tab`] or
    /// [`Self::begin_restart_tab`].
    pub fn settle_create(&self, token: u64, host: Option<&mut dyn NativeTerminalHost>) -> Option<NativeTerminalTab> {
        self.state.borrow_mut().settle_create(token, host)
    }

    pub fn close_tab(&self, id: &str, host: Option<&mut dyn NativeTerminalHost>) {
        self.state.borrow_mut().close_tab(id, host);
    }

    pub fn activate_tab(&self, id: &str, host: Option<&mut dyn NativeTerminalHost>) {
        self.state.borrow_mut().activate_tab(id, host);
    }

    pub fn move_tab(&self, id: &str, index: f64, host: Option<&mut dyn NativeTerminalHost>) {
        self.state.borrow_mut().move_tab(id, index, host);
    }

    pub fn move_tab_to_panel(&self, id: &str) -> Option<NativeTerminalTab> {
        self.state.borrow_mut().move_tab_to_panel(id)
    }

    pub fn move_tab_to_bottom(&self, id: &str, index: f64, host: Option<&mut dyn NativeTerminalHost>) -> Option<NativeTerminalTab> {
        self.state.borrow_mut().move_tab_to_bottom(id, index, host)
    }

    pub fn begin_restart_tab(
        &self,
        id: &str,
        size: Option<TerminalSize>,
        host: Option<&mut dyn NativeTerminalHost>,
    ) -> Option<u64> {
        self.state.borrow_mut().begin_restart(id, size, host)
    }

    pub fn restart_tab(
        &self,
        id: &str,
        size: Option<TerminalSize>,
        mut host: Option<&mut dyn NativeTerminalHost>,
    ) -> Option<NativeTerminalTab> {
        let token = self.begin_restart_tab(id, size, reborrow(&mut host))?;
        self.settle_create(token, host)
    }

    pub fn begin_panel_tab(
        &self,
        cwd: Option<&str>,
        size: Option<TerminalSize>,
        still_valid: Option<Rc<dyn Fn() -> bool>>,
        host: Option<&mut dyn NativeTerminalHost>,
    ) -> u64 {
        self.state.borrow_mut().begin_panel_tab(cwd, size, still_valid, host)
    }

    pub fn settle_panel_tab(&self, token: u64, host: Option<&mut dyn NativeTerminalHost>) -> PanelTabSpawn {
        self.state.borrow_mut().settle_panel_tab(token, host)
    }

    pub fn close_panel_tab(&self, id: &str, host: Option<&mut dyn NativeTerminalHost>) {
        self.state.borrow_mut().close_panel_tab(id, host);
    }

    pub fn panel_tab_of(&self, id: &str) -> Option<NativeTerminalTab> {
        self.state.borrow().panel_tab_of(id)
    }

    pub fn write(&self, id: &str, data: &str, host: Option<&mut dyn NativeTerminalHost>) {
        self.state.borrow_mut().write(id, data, host);
    }

    pub fn resize(&self, id: &str, cols: f64, rows: f64, host: Option<&mut dyn NativeTerminalHost>) {
        self.state.borrow_mut().resize(id, cols, rows, host);
    }

    /// `onOutput(id, cb)`: the returned closure removes the handler again.
    pub fn on_output(&self, id: &str, callback: impl Fn(&str, bool) + 'static) -> Box<dyn Fn()> {
        let handle = self.state.borrow_mut().on_output(id, callback);
        let weak = Rc::downgrade(&self.state);
        let id = id.to_string();
        Box::new(move || {
            if let Some(state) = weak.upgrade() {
                state.borrow_mut().unsubscribe_output(&id, handle);
            }
        })
    }

    /// `onExit(id, cb)`: the returned closure removes the handler again.
    pub fn on_exit(&self, id: &str, callback: impl Fn(Option<i64>) + 'static) -> Box<dyn Fn()> {
        let handle = self.state.borrow_mut().on_exit(id, callback);
        let weak = Rc::downgrade(&self.state);
        let id = id.to_string();
        Box::new(move || {
            if let Some(state) = weak.upgrade() {
                state.borrow_mut().unsubscribe_exit(&id, handle);
            }
        })
    }

    pub fn inspect(&self, ids: &[String], host: Option<&mut dyn NativeTerminalHost>) -> Vec<TerminalActivity> {
        self.state.borrow_mut().inspect(ids, host)
    }
}

/// `createNativeTerminalStore`.
pub fn create_native_terminal_store(
    bridge: Option<&mut dyn NativeTerminalHost>,
    resolve_ssh: impl FnMut() -> Result<Option<NativeTerminalSshTarget>, String> + 'static,
) -> NativeTerminalStore {
    NativeTerminalStore::create(bridge, resolve_ssh)
}

thread_local! {
    static GLOBAL_NATIVE_TERMINAL: RefCell<Option<NativeTerminalStore>> = const { RefCell::new(None) };
}

/// `useNativeTerminal()`: the first call creates the singleton from
/// `window.kimiDesktop` (or `None` when `window` is undefined) and
/// `activeWorkspaceSshTarget`; later calls return it and ignore their
/// arguments, like the module-level `store` variable.
pub fn use_native_terminal(
    window: Option<&mut dyn NativeTerminalHost>,
    resolve_ssh: impl FnMut() -> Result<Option<NativeTerminalSshTarget>, String> + 'static,
) -> NativeTerminalStore {
    GLOBAL_NATIVE_TERMINAL.with(|cell| {
        let mut slot = cell.borrow_mut();
        if slot.is_none() {
            *slot = Some(NativeTerminalStore::create(window, resolve_ssh));
        }
        slot.clone().expect("the store was just initialized")
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[derive(Default)]
    struct Bridge {
        seq: u64,
        created: Vec<NativeTerminalCreateOptions>,
        closed: Vec<String>,
        inputs: Vec<(String, String)>,
        resizes: Vec<(String, f64, f64)>,
        fail_create: bool,
        output: Option<Box<dyn FnMut(&str, &str)>>,
        exit: Option<Box<dyn FnMut(&str, Option<i64>)>>,
        activities: Option<Vec<TerminalActivity>>,
        inspected: Vec<Vec<String>>,
    }

    impl NativeTerminalHost for Bridge {
        fn inspect_native_terminals(&mut self, ids: &[String]) -> Option<Vec<TerminalActivity>> {
            self.inspected.push(ids.to_vec());
            self.activities.clone()
        }

        fn create_native_terminal(&mut self, options: &NativeTerminalCreateOptions) -> Result<NativeTerminalInfo, String> {
            self.created.push(options.clone());
            if self.fail_create {
                return Err("spawn failed".to_string());
            }
            self.seq += 1;
            Ok(NativeTerminalInfo {
                id: format!("t{}", self.seq),
                shell: "zsh".to_string(),
                cwd: options.cwd.clone().unwrap_or_else(|| "/home/u".to_string()),
            })
        }

        fn native_terminal_input(&mut self, id: &str, data: &str) {
            self.inputs.push((id.to_string(), data.to_string()));
        }

        fn native_terminal_resize(&mut self, id: &str, cols: f64, rows: f64) {
            self.resizes.push((id.to_string(), cols, rows));
        }

        fn close_native_terminal(&mut self, id: &str) {
            self.closed.push(id.to_string());
        }

        fn on_native_terminal_output(&mut self, callback: Box<dyn FnMut(&str, &str)>) -> Option<Box<dyn FnOnce()>> {
            self.output = Some(callback);
            Some(Box::new(|| {}))
        }

        fn on_native_terminal_exit(&mut self, callback: Box<dyn FnMut(&str, Option<i64>)>) -> Option<Box<dyn FnOnce()>> {
            self.exit = Some(callback);
            Some(Box::new(|| {}))
        }
    }

    impl Bridge {
        fn emit_output(&mut self, id: &str, data: &str) {
            if let Some(callback) = self.output.as_mut() {
                callback(id, data);
            }
        }

        fn emit_exit(&mut self, id: &str, exit_code: Option<i64>) {
            if let Some(callback) = self.exit.as_mut() {
                callback(id, exit_code);
            }
        }
    }

    fn store_with(bridge: &mut Bridge) -> NativeTerminalStore {
        NativeTerminalStore::create(Some(bridge), || Ok(None))
    }

    fn ids(tabs: &[NativeTerminalTab]) -> Vec<String> {
        tabs.iter().map(|tab| tab.id.clone()).collect()
    }

    fn cwds(tabs: &[NativeTerminalTab]) -> Vec<String> {
        tabs.iter().map(|tab| tab.cwd.clone()).collect()
    }

    #[core::prelude::v1::test]
    fn checks_bridge_capability_and_draft_keys() {
        assert!(!can_use_native_terminal(None::<&dyn NativeTerminalHost>));
        let bridge = Bridge::default();
        assert!(can_use_native_terminal(Some(&bridge as &dyn NativeTerminalHost)));
        assert_eq!(native_terminal_draft_key(None), "__draft__:none");
        assert_eq!(native_terminal_draft_key(Some("w1")), "__draft__:w1");
    }

    #[core::prelude::v1::test]
    fn counts_and_slices_js_strings_by_utf16_units() {
        assert_eq!(js_string_length("abc"), 3);
        assert_eq!(js_string_length("💥"), 2);
        assert_eq!(js_slice_from("💥x", 2), "x");
        assert_eq!(js_slice_from("abcdef", 10), "");
        assert_eq!(js_slice_from("abcdef", 0), "abcdef");
        assert_eq!(js_slice_from_signed("abcdef", -2), "ef");
        assert_eq!(js_slice_from_signed("abc", -10), "abc");
    }

    #[core::prelude::v1::test]
    fn toggles_open_and_spawns_the_first_tab() {
        let mut bridge = Bridge::default();
        let store = store_with(&mut bridge);
        let token = store.toggle(Some("/work/app"), Some(&mut bridge)).unwrap();
        let tab = store.settle_create(token, Some(&mut bridge)).unwrap();
        assert!(store.open());
        assert_eq!(store.tabs().len(), 1);
        assert_eq!(tab.cwd, "/work/app");
        assert_eq!(tab.shell, "zsh");
        assert_eq!(tab.status, NativeTerminalTabStatus::Running);
        assert_eq!(store.active_tab_id().as_deref(), Some("t1"));
        assert_eq!(bridge.created[0].cwd.as_deref(), Some("/work/app"));
        assert_eq!(bridge.created[0].cols, None);
        assert_eq!(bridge.created[0].rows, None);
        store.close_panel(Some(&mut bridge));
        assert!(!store.open());
    }

    #[core::prelude::v1::test]
    fn is_inert_without_a_bridge() {
        let store = NativeTerminalStore::create(None, || Ok(None));
        assert!(!store.available());
        assert!(store.toggle(Some("/work"), None).is_none());
        assert!(store.open());
        assert!(store.tabs().is_empty());
        assert_eq!(store.new_tab(Some("/work"), None, None), None);
        store.close_panel(None);
        assert!(!store.open());
    }

    #[core::prelude::v1::test]
    fn surfaces_create_failures_and_keeps_the_list_empty() {
        let mut bridge = Bridge { fail_create: true, ..Default::default() };
        let store = store_with(&mut bridge);
        assert_eq!(store.new_tab(Some("/work"), None, Some(&mut bridge)), None);
        assert_eq!(store.error().as_deref(), Some("spawn failed"));
        assert!(store.tabs().is_empty());
    }

    #[core::prelude::v1::test]
    fn routes_output_and_exit_to_the_right_tab() {
        let mut bridge = Bridge::default();
        let store = store_with(&mut bridge);
        let first = store.new_tab(Some("/a"), None, Some(&mut bridge)).unwrap();
        let second = store.new_tab(Some("/b"), None, Some(&mut bridge)).unwrap();
        let seen_a = Rc::new(RefCell::new(Vec::new()));
        let seen_b = Rc::new(RefCell::new(Vec::new()));
        let a = seen_a.clone();
        let b = seen_b.clone();
        let _ = store.on_output(&first.id, move |data, _| a.borrow_mut().push(data.to_string()));
        let _ = store.on_output(&second.id, move |data, _| b.borrow_mut().push(data.to_string()));
        bridge.emit_output(&first.id, "one");
        bridge.emit_output(&second.id, "two");
        assert_eq!(*seen_a.borrow(), vec!["one"]);
        assert_eq!(*seen_b.borrow(), vec!["two"]);

        let exits = Rc::new(RefCell::new(Vec::new()));
        let e = exits.clone();
        let _ = store.on_exit(&first.id, move |code| e.borrow_mut().push(code));
        bridge.emit_exit(&first.id, Some(1));
        assert_eq!(*exits.borrow(), vec![Some(1)]);
        assert_eq!(store.find_tab(&first.id).unwrap().status, NativeTerminalTabStatus::Exited);
        assert_eq!(store.find_tab(&first.id).unwrap().exitCode, Some(1));
        assert_eq!(store.find_tab(&second.id).unwrap().status, NativeTerminalTabStatus::Running);
    }

    #[core::prelude::v1::test]
    fn buffers_output_until_the_view_subscribes_and_replays_it() {
        let mut bridge = Bridge::default();
        let store = store_with(&mut bridge);
        let tab = store.new_tab(Some("/a"), None, Some(&mut bridge)).unwrap();
        bridge.emit_output(&tab.id, "prompt$ ");
        bridge.emit_output(&tab.id, "more");
        let seen = Rc::new(RefCell::new(Vec::new()));
        let s = seen.clone();
        let _ = store.on_output(&tab.id, move |data, _| s.borrow_mut().push(data.to_string()));
        assert_eq!(*seen.borrow(), vec!["prompt$ ", "more"]);
        bridge.emit_output(&tab.id, "next");
        assert_eq!(*seen.borrow(), vec!["prompt$ ", "more", "next"]);
    }

    #[core::prelude::v1::test]
    fn keeps_the_tail_of_background_output_and_reports_truncation() {
        let mut bridge = Bridge::default();
        let store = store_with(&mut bridge);
        let tab = store.new_tab(Some("/a"), None, Some(&mut bridge)).unwrap();
        let unsubscribe = store.on_output(&tab.id, |_, _| {});
        unsubscribe();
        for index in 0..1100 {
            bridge.emit_output(&tab.id, &format!("line-{}\r\n", index));
        }
        bridge.emit_output(&tab.id, "final error");
        let seen = Rc::new(RefCell::new(Vec::new()));
        let truncated = Rc::new(RefCell::new(Vec::new()));
        let s = seen.clone();
        let t = truncated.clone();
        let _ = store.on_output(&tab.id, move |data, cut| {
            s.borrow_mut().push(data.to_string());
            if cut {
                t.borrow_mut().push(cut);
            }
        });
        assert_eq!(*truncated.borrow(), vec![true]);
        let joined = seen.borrow().join("");
        assert!(!joined.contains("line-0\r\n"));
        assert!(joined.contains("line-1099\r\n"));
        assert_eq!(seen.borrow().last().map(String::as_str), Some("final error"));
    }

    #[core::prelude::v1::test]
    fn bounds_one_oversized_background_chunk() {
        let mut bridge = Bridge::default();
        let store = store_with(&mut bridge);
        let tab = store.new_tab(Some("/a"), None, Some(&mut bridge)).unwrap();
        bridge.emit_output(&tab.id, &format!("{}last", "x".repeat(1024 * 1024)));
        let seen = Rc::new(RefCell::new(Vec::new()));
        let s = seen.clone();
        let _ = store.on_output(&tab.id, move |data, _| s.borrow_mut().push(data.to_string()));
        let joined = seen.borrow().join("");
        assert!(js_string_length(&joined) <= MAX_PENDING_SIZE);
        assert!(joined.ends_with("last"));
    }

    #[core::prelude::v1::test]
    fn applies_an_exit_that_arrives_before_the_tab_was_pushed() {
        let mut bridge = Bridge::default();
        let store = store_with(&mut bridge);
        let token = store.ensure_tab(Some("/work"), Some(&mut bridge)).unwrap();
        bridge.emit_exit("t1", Some(137));
        let tab = store.settle_create(token, Some(&mut bridge)).unwrap();
        assert_eq!(tab.id, "t1");
        assert_eq!(tab.status, NativeTerminalTabStatus::Exited);
        assert_eq!(tab.exitCode, Some(137));
        assert_eq!(store.tabs()[0].status, NativeTerminalTabStatus::Exited);
        assert_eq!(store.tabs()[0].exitCode, Some(137));
    }

    #[core::prelude::v1::test]
    fn closes_tabs_and_fixes_the_active_selection() {
        let mut bridge = Bridge::default();
        let store = store_with(&mut bridge);
        let first = store.new_tab(Some("/a"), None, Some(&mut bridge)).unwrap();
        let second = store.new_tab(Some("/b"), None, Some(&mut bridge)).unwrap();
        assert_eq!(store.active_tab_id().as_deref(), Some(second.id.as_str()));
        store.close_tab(&second.id, Some(&mut bridge));
        assert!(bridge.closed.contains(&second.id));
        assert_eq!(ids(&store.tabs()), vec![first.id.clone()]);
        assert_eq!(store.active_tab_id().as_deref(), Some(first.id.as_str()));
        store.close_tab(&first.id, Some(&mut bridge));
        assert_eq!(store.active_tab_id(), None);
    }

    #[core::prelude::v1::test]
    fn restarts_a_tab_in_place_reusing_its_cwd() {
        let mut bridge = Bridge::default();
        let store = store_with(&mut bridge);
        store.new_tab(Some("/a"), None, Some(&mut bridge));
        let second = store.new_tab(Some("/b"), None, Some(&mut bridge)).unwrap();
        store.new_tab(Some("/c"), None, Some(&mut bridge));
        store.restart_tab(&second.id, None, Some(&mut bridge));
        assert!(bridge.closed.contains(&second.id));
        assert_eq!(cwds(&store.tabs()), vec!["/a", "/b", "/c"]);
        let restarted = store.tabs()[1].clone();
        assert_ne!(restarted.id, second.id);
        assert_eq!(store.active_tab_id().as_deref(), Some(restarted.id.as_str()));
    }

    #[core::prelude::v1::test]
    fn forwards_the_resolved_ssh_target_and_preserves_it_across_restart() {
        let mut bridge = Bridge::default();
        let ssh = Rc::new(RefCell::new(Some(NativeTerminalSshTarget {
            host: "dev".to_string(),
            identity_file: Some("/home/u/.ssh/id_ed25519".to_string()),
        })));
        let resolver = ssh.clone();
        let store = NativeTerminalStore::create(Some(&mut bridge), move || Ok(resolver.borrow().clone()));
        let tab = store.new_tab(Some("/remote/app"), None, Some(&mut bridge)).unwrap();
        let target = bridge.created.last().unwrap().ssh.clone().unwrap();
        assert_eq!(target.host, "dev");
        assert_eq!(target.identity_file.as_deref(), Some("/home/u/.ssh/id_ed25519"));
        *ssh.borrow_mut() = None;
        store.restart_tab(&tab.id, None, Some(&mut bridge));
        let target = bridge.created.last().unwrap().ssh.clone().unwrap();
        assert_eq!(target.host, "dev");
    }

    #[core::prelude::v1::test]
    fn keeps_the_old_tab_and_selection_when_a_restart_spawn_fails() {
        let mut bridge = Bridge::default();
        let store = store_with(&mut bridge);
        let first = store.new_tab(Some("/a"), None, Some(&mut bridge)).unwrap();
        let second = store.new_tab(Some("/b"), None, Some(&mut bridge)).unwrap();
        bridge.fail_create = true;
        store.restart_tab(&second.id, None, Some(&mut bridge));
        assert_eq!(store.error().as_deref(), Some("spawn failed"));
        assert_eq!(ids(&store.tabs()), vec![first.id, second.id.clone()]);
        assert_eq!(store.active_tab_id().as_deref(), Some(second.id.as_str()));
        assert!(!bridge.closed.contains(&second.id));
    }

    #[core::prelude::v1::test]
    fn restart_landing_after_the_target_was_closed_kills_the_replacement() {
        let mut bridge = Bridge::default();
        let store = store_with(&mut bridge);
        let first = store.new_tab(Some("/a"), None, Some(&mut bridge)).unwrap();
        let token = store.begin_restart_tab(&first.id, None, Some(&mut bridge)).unwrap();
        store.close_tab(&first.id, Some(&mut bridge));
        store.settle_create(token, Some(&mut bridge));
        assert!(bridge.closed.contains(&"t2".to_string()));
        assert!(store.tabs().is_empty());
    }

    #[core::prelude::v1::test]
    fn writes_and_resizes_only_running_tabs() {
        let mut bridge = Bridge::default();
        let store = store_with(&mut bridge);
        let tab = store.new_tab(Some("/a"), None, Some(&mut bridge)).unwrap();
        store.write(&tab.id, "ls\n", Some(&mut bridge));
        store.resize(&tab.id, 120.0, 30.0, Some(&mut bridge));
        assert_eq!(bridge.inputs, vec![(tab.id.clone(), "ls\n".to_string())]);
        assert_eq!(bridge.resizes, vec![(tab.id.clone(), 120.0, 30.0)]);
        bridge.emit_exit(&tab.id, Some(0));
        store.write(&tab.id, "nope", Some(&mut bridge));
        store.resize(&tab.id, 1.0, 1.0, Some(&mut bridge));
        store.write("unknown", "nope", Some(&mut bridge));
        assert_eq!(bridge.inputs.len(), 1);
        assert_eq!(bridge.resizes.len(), 1);
    }

    #[core::prelude::v1::test]
    fn ensure_tab_dedupes_first_tab_creation() {
        let mut bridge = Bridge::default();
        let store = store_with(&mut bridge);
        let token = store.toggle(Some("/work"), Some(&mut bridge)).unwrap();
        store.close_panel(Some(&mut bridge));
        assert!(store.toggle(Some("/work"), Some(&mut bridge)).is_none());
        assert!(store.ensure_tab(Some("/work"), Some(&mut bridge)).is_none());
        assert_eq!(bridge.created.len(), 1);
        store.settle_create(token, Some(&mut bridge));
        assert!(store.ensure_tab(Some("/work"), Some(&mut bridge)).is_none());
        assert_eq!(bridge.created.len(), 1);
    }

    #[core::prelude::v1::test]
    fn keeps_separate_buckets_per_session_and_swaps_on_switch() {
        let mut bridge = Bridge::default();
        let store = store_with(&mut bridge);
        let token = store.open_panel(Some("/draft"), Some(&mut bridge)).unwrap();
        store.settle_create(token, Some(&mut bridge));
        store.switch_session(Some("session-a"), Some(&mut bridge));
        assert!(store.tabs().is_empty());
        assert!(!store.open());
        let token = store.open_panel(Some("/wa"), Some(&mut bridge)).unwrap();
        store.settle_create(token, Some(&mut bridge));
        store.new_tab(Some("/wa"), None, Some(&mut bridge));
        assert_eq!(store.tabs().len(), 2);
        store.switch_session(Some("session-b"), Some(&mut bridge));
        assert!(store.tabs().is_empty());
        assert!(!store.open());
        let mut keys: Vec<String> = store.buckets_with_tabs().iter().map(|bucket| bucket.key.clone()).collect();
        keys.sort();
        assert_eq!(keys, vec!["__draft__".to_string(), "session-a".to_string()]);
        store.switch_session(Some("session-a"), Some(&mut bridge));
        assert!(store.open());
        assert_eq!(cwds(&store.tabs()), vec!["/wa", "/wa"]);
        store.switch_session(None, Some(&mut bridge));
        assert!(store.open());
        assert_eq!(cwds(&store.tabs()), vec!["/draft"]);
    }

    #[core::prelude::v1::test]
    fn routes_output_by_tab_id_across_buckets() {
        let mut bridge = Bridge::default();
        let store = store_with(&mut bridge);
        let draft = store.new_tab(Some("/draft"), None, Some(&mut bridge)).unwrap();
        store.switch_session(Some("session-a"), Some(&mut bridge));
        let a = store.new_tab(Some("/wa"), None, Some(&mut bridge)).unwrap();
        let seen_draft = Rc::new(RefCell::new(Vec::new()));
        let seen_a = Rc::new(RefCell::new(Vec::new()));
        let d = seen_draft.clone();
        let s = seen_a.clone();
        let _ = store.on_output(&draft.id, move |data, _| d.borrow_mut().push(data.to_string()));
        let _ = store.on_output(&a.id, move |data, _| s.borrow_mut().push(data.to_string()));
        bridge.emit_output(&draft.id, "bg");
        bridge.emit_output(&a.id, "fg");
        assert_eq!(*seen_draft.borrow(), vec!["bg"]);
        assert_eq!(*seen_a.borrow(), vec!["fg"]);
    }

    #[core::prelude::v1::test]
    fn kills_a_create_that_resolves_after_its_bucket_was_evicted() {
        let mut bridge = Bridge::default();
        let store = store_with(&mut bridge);
        let draft_token = store.open_panel(Some("/draft"), Some(&mut bridge)).unwrap();
        for i in 0..MAX_TERMINAL_SESSIONS {
            store.switch_session(Some(&format!("s{}", i)), Some(&mut bridge));
            let token = store.ensure_tab(Some(&format!("/w{}", i)), Some(&mut bridge)).unwrap();
            store.settle_create(token, Some(&mut bridge));
        }
        assert!(!store.buckets_with_tabs().iter().any(|bucket| bucket.key == "__draft__"));
        store.settle_create(draft_token, Some(&mut bridge));
        assert!(bridge.closed.contains(&"t1".to_string()));
    }

    #[core::prelude::v1::test]
    fn kills_a_create_that_resolves_after_its_bucket_was_destroyed_and_recreated() {
        let mut bridge = Bridge::default();
        let store = store_with(&mut bridge);
        let stale = store.open_panel(Some("/draft"), Some(&mut bridge)).unwrap();
        store.destroy_session("__draft__", Some(&mut bridge));
        let fresh = store.ensure_tab(Some("/work"), Some(&mut bridge)).unwrap();
        store.settle_create(fresh, Some(&mut bridge));
        assert_eq!(ids(&store.tabs()), vec!["t2".to_string()]);
        store.settle_create(stale, Some(&mut bridge));
        assert!(bridge.closed.contains(&"t1".to_string()));
        assert_eq!(ids(&store.tabs()), vec!["t2".to_string()]);
    }

    #[core::prelude::v1::test]
    fn does_not_evict_running_terminals_when_browsing_sessions() {
        let mut bridge = Bridge::default();
        let store = store_with(&mut bridge);
        let first = store.new_tab(Some("/w"), None, Some(&mut bridge)).unwrap();
        for i in 0..MAX_TERMINAL_SESSIONS + 2 {
            store.switch_session(Some(&format!("s{}", i)), Some(&mut bridge));
        }
        store.switch_session(None, Some(&mut bridge));
        assert_eq!(ids(&store.tabs()), vec![first.id]);
        assert!(bridge.closed.is_empty());
    }

    #[core::prelude::v1::test]
    fn migrates_draft_terminals_into_the_first_created_session() {
        let mut bridge = Bridge::default();
        let store = store_with(&mut bridge);
        let token = store.open_panel(Some("/work"), Some(&mut bridge)).unwrap();
        store.settle_create(token, Some(&mut bridge));
        store.migrate_draft_to("__draft__", "new-session", Some(&mut bridge));
        store.switch_session(Some("new-session"), Some(&mut bridge));
        assert_eq!(store.current_key(), "new-session");
        assert!(store.open());
        assert_eq!(cwds(&store.tabs()), vec!["/work"]);
        store.switch_session(None, Some(&mut bridge));
        assert!(store.tabs().is_empty());
        assert!(!store.open());
    }

    #[core::prelude::v1::test]
    fn migration_rekeys_the_bucket_so_an_inflight_create_lands_in_the_new_session() {
        let mut bridge = Bridge::default();
        let store = store_with(&mut bridge);
        let token = store.open_panel(Some("/work"), Some(&mut bridge)).unwrap();
        store.migrate_draft_to("__draft__", "new-session", Some(&mut bridge));
        store.switch_session(Some("new-session"), Some(&mut bridge));
        store.settle_create(token, Some(&mut bridge));
        assert_eq!(store.current_key(), "new-session");
        assert_eq!(store.tabs()[0].id, "t1");
        assert!(bridge.closed.is_empty());
    }

    #[core::prelude::v1::test]
    fn merges_draft_terminals_into_an_existing_session_bucket() {
        let mut bridge = Bridge::default();
        let store = store_with(&mut bridge);
        store.switch_session(Some("session-a"), Some(&mut bridge));
        let own = store.new_tab(Some("/wa"), None, Some(&mut bridge)).unwrap();
        store.switch_session(None, Some(&mut bridge));
        let draft = store.new_tab(Some("/draft"), None, Some(&mut bridge)).unwrap();
        store.migrate_draft_to("__draft__", "session-a", Some(&mut bridge));
        assert!(bridge.closed.is_empty());
        store.switch_session(Some("session-a"), Some(&mut bridge));
        assert_eq!(ids(&store.tabs()), vec![own.id.clone(), draft.id.clone()]);
        assert_eq!(store.active_tab_id(), Some(own.id));
        store.switch_session(None, Some(&mut bridge));
        assert!(store.tabs().is_empty());
    }

    #[core::prelude::v1::test]
    fn keeps_both_inflight_creates_when_merging_into_an_existing_bucket() {
        let mut bridge = Bridge::default();
        let store = store_with(&mut bridge);
        let draft = store.open_panel(Some("/draft"), Some(&mut bridge)).unwrap();
        store.switch_session(Some("new-session"), Some(&mut bridge));
        let session = store.ensure_tab(Some("/w"), Some(&mut bridge)).unwrap();
        store.migrate_draft_to("__draft__", "new-session", Some(&mut bridge));
        store.settle_create(draft, Some(&mut bridge));
        store.settle_create(session, Some(&mut bridge));
        let mut names = ids(&store.tabs());
        names.sort();
        assert_eq!(names, vec!["t1".to_string(), "t2".to_string()]);
        assert!(bridge.closed.is_empty());
    }

    #[core::prelude::v1::test]
    fn stays_deduped_until_every_inherited_inflight_create_settles() {
        let mut bridge = Bridge::default();
        let store = store_with(&mut bridge);
        let draft = store.open_panel(Some("/draft"), Some(&mut bridge)).unwrap();
        store.switch_session(Some("new-session"), Some(&mut bridge));
        let session = store.ensure_tab(Some("/w"), Some(&mut bridge)).unwrap();
        store.migrate_draft_to("__draft__", "new-session", Some(&mut bridge));
        assert!(store.ensure_tab(Some("/w"), Some(&mut bridge)).is_none());
        assert_eq!(bridge.created.len(), 2);
        store.settle_create(draft, Some(&mut bridge));
        assert!(store.ensure_tab(Some("/w"), Some(&mut bridge)).is_none());
        assert_eq!(bridge.created.len(), 2);
        store.settle_create(session, Some(&mut bridge));
        assert_eq!(store.tabs().len(), 2);
        assert!(store.ensure_tab(Some("/w"), Some(&mut bridge)).is_none());
    }

    #[core::prelude::v1::test]
    fn re_arms_a_guard_adopted_from_the_dropped_bucket_so_it_clears_on_settle() {
        let mut bridge = Bridge::default();
        let store = store_with(&mut bridge);
        let first = store.open_panel(Some("/draft"), Some(&mut bridge)).unwrap();
        store.settle_create(first, Some(&mut bridge));
        store.switch_session(Some("new-session"), Some(&mut bridge));
        let session = store.ensure_tab(Some("/w"), Some(&mut bridge)).unwrap();
        store.migrate_draft_to("__draft__", "new-session", Some(&mut bridge));
        store.settle_create(session, Some(&mut bridge));
        for id in ["t1", "t2"] {
            store.close_tab(id, Some(&mut bridge));
        }
        assert!(store.ensure_tab(Some("/w"), Some(&mut bridge)).is_some());
        assert_eq!(bridge.created.len(), 3);
    }

    #[core::prelude::v1::test]
    fn is_a_noop_when_the_draft_bucket_is_already_keyed_to_the_target() {
        let mut bridge = Bridge::default();
        let store = store_with(&mut bridge);
        let first = store.new_tab(Some("/draft"), None, Some(&mut bridge)).unwrap();
        let second = store.new_tab(Some("/draft"), None, Some(&mut bridge)).unwrap();
        store.migrate_draft_to("__draft__", "__draft__", Some(&mut bridge));
        assert_eq!(ids(&store.tabs()), vec![first.id, second.id]);
    }

    #[core::prelude::v1::test]
    fn destroys_a_session_bucket_and_its_ptys() {
        let mut bridge = Bridge::default();
        let store = store_with(&mut bridge);
        let tab = store.new_tab(Some("/w"), None, Some(&mut bridge)).unwrap();
        let key = store.current_key();
        store.destroy_session(&key, Some(&mut bridge));
        assert!(bridge.closed.contains(&tab.id));
        assert!(store.tabs().is_empty());
        assert!(store.buckets_with_tabs().is_empty());
    }

    #[core::prelude::v1::test]
    fn evicts_the_least_recently_used_bucket_beyond_the_cap() {
        let mut bridge = Bridge::default();
        let store = store_with(&mut bridge);
        let first = store.new_tab(Some("/draft"), None, Some(&mut bridge)).unwrap();
        for i in 0..MAX_TERMINAL_SESSIONS {
            store.switch_session(Some(&format!("s{}", i)), Some(&mut bridge));
            let token = store.open_panel(Some(&format!("/w{}", i)), Some(&mut bridge));
            if let Some(token) = token {
                store.settle_create(token, Some(&mut bridge));
            }
        }
        assert!(!store.buckets_with_tabs().iter().any(|bucket| bucket.key == "__draft__"));
        assert!(bridge.closed.contains(&first.id));
        assert_eq!(store.current_key(), format!("s{}", MAX_TERMINAL_SESSIONS - 1));
        assert_eq!(store.tabs().len(), 1);
    }

    #[core::prelude::v1::test]
    fn empty_buckets_do_not_count_against_the_lru_cap() {
        let mut bridge = Bridge::default();
        let store = store_with(&mut bridge);
        let first = store.new_tab(Some("/draft"), None, Some(&mut bridge)).unwrap();
        for i in 0..MAX_TERMINAL_SESSIONS + 3 {
            store.switch_session(Some(&format!("s{}", i)), Some(&mut bridge));
            let tab = store.new_tab(Some(&format!("/w{}", i)), None, Some(&mut bridge)).unwrap();
            store.close_tab(&tab.id, Some(&mut bridge));
        }
        store.switch_session(None, Some(&mut bridge));
        assert_eq!(ids(&store.tabs()), vec![first.id]);
        assert_eq!(bridge.closed.len(), (MAX_TERMINAL_SESSIONS + 3) as usize);
    }

    #[core::prelude::v1::test]
    fn does_not_accumulate_buckets_for_sessions_that_never_kept_a_terminal() {
        let mut bridge = Bridge::default();
        let store = store_with(&mut bridge);
        let last = format!("s{}", MAX_TERMINAL_SESSIONS * 3 - 1);
        for i in 0..MAX_TERMINAL_SESSIONS * 3 {
            store.switch_session(Some(&format!("s{}", i)), Some(&mut bridge));
            store.set_open(true, Some(&mut bridge));
        }
        assert_eq!(store.bucket_keys(), vec![last]);
        assert!(bridge.closed.is_empty());
    }

    #[core::prelude::v1::test]
    fn drops_the_previous_bucket_on_switch_once_it_holds_nothing() {
        let mut bridge = Bridge::default();
        let store = store_with(&mut bridge);
        let tab = store.new_tab(Some("/w"), None, Some(&mut bridge)).unwrap();
        store.close_tab(&tab.id, Some(&mut bridge));
        store.switch_session(Some("session-a"), Some(&mut bridge));
        store.set_open(true, Some(&mut bridge));
        assert_eq!(store.bucket_keys(), vec!["session-a".to_string()]);
        store.switch_session(None, Some(&mut bridge));
        assert!(store.bucket_keys().is_empty());
        store.set_open(true, Some(&mut bridge));
        assert_eq!(store.bucket_keys(), vec!["__draft__".to_string()]);
    }

    #[core::prelude::v1::test]
    fn keeps_a_bucket_alive_while_a_bare_new_tab_spawn_is_pending() {
        let mut bridge = Bridge::default();
        let store = store_with(&mut bridge);
        let token = store.ensure_tab(Some("/w"), Some(&mut bridge)).unwrap();
        store.switch_session(Some("other"), Some(&mut bridge));
        store.set_open(true, Some(&mut bridge));
        store.settle_create(token, Some(&mut bridge));
        assert!(bridge.closed.is_empty());
        store.switch_session(None, Some(&mut bridge));
        assert_eq!(ids(&store.tabs()), vec!["t1".to_string()]);
    }

    #[core::prelude::v1::test]
    fn moves_tabs_between_panel_and_dock_without_touching_their_process() {
        let mut bridge = Bridge::default();
        let store = store_with(&mut bridge);
        let token = store.open_panel(Some("/w"), Some(&mut bridge)).unwrap();
        store.settle_create(token, Some(&mut bridge));
        let second = store.new_tab(Some("/w"), None, Some(&mut bridge)).unwrap();
        store.move_tab(&second.id, 0.0, Some(&mut bridge));
        assert_eq!(ids(&store.tabs()), vec!["t2".to_string(), "t1".to_string()]);
        assert_eq!(store.move_tab_to_panel("t2").map(|tab| tab.id), Some("t2".to_string()));
        assert_eq!(ids(&store.tabs()), vec!["t1".to_string()]);
        assert_eq!(store.active_tab_id().as_deref(), Some("t1"));
        assert_eq!(store.panel_tab_of("t2").map(|tab| tab.id), Some("t2".to_string()));
        assert!(store.open());
        store.move_tab_to_panel("t1");
        assert!(!store.open());
        assert_eq!(store.active_tab_id(), None);
        assert!(store.move_tab_to_panel("missing").is_none());
        assert_eq!(store.move_tab_to_bottom("t1", 0.0, Some(&mut bridge)).map(|tab| tab.id), Some("t1".to_string()));
        assert!(store.open());
        assert_eq!(store.active_tab_id().as_deref(), Some("t1"));
        assert!(store.panel_tab_of("t1").is_none());
        store.move_tab_to_bottom("t2", 0.0, Some(&mut bridge));
        assert_eq!(ids(&store.tabs()), vec!["t2".to_string(), "t1".to_string()]);
        assert_eq!(store.active_tab_id().as_deref(), Some("t2"));
        assert!(store.move_tab_to_bottom("missing", 0.0, Some(&mut bridge)).is_none());
        assert!(bridge.closed.is_empty());
    }

    #[core::prelude::v1::test]
    fn panel_tabs_spawn_independently_and_close_by_id_across_buckets() {
        let mut bridge = Bridge::default();
        let store = store_with(&mut bridge);
        let token = store.open_panel(Some("/work"), Some(&mut bridge)).unwrap();
        store.settle_create(token, Some(&mut bridge));
        let panel = store.begin_panel_tab(Some("/work"), None, None, Some(&mut bridge));
        let pty = store.settle_panel_tab(panel, Some(&mut bridge)).tab.unwrap();
        assert_eq!(pty.id, "t2");
        assert_eq!(pty.status, NativeTerminalTabStatus::Running);
        assert_eq!(ids(&store.tabs()), vec!["t1".to_string()]);
        assert_eq!(store.active_tab_id().as_deref(), Some("t1"));
        assert!(store.open());
        store.switch_session(Some("session-a"), Some(&mut bridge));
        store.close_panel_tab(&pty.id, Some(&mut bridge));
        assert!(bridge.closed.contains(&pty.id));
        assert!(store.panel_tab_of(&pty.id).is_none());
        store.close_panel_tab(&pty.id, Some(&mut bridge));
        assert_eq!(bridge.closed.iter().filter(|id| **id == pty.id).count(), 1);
    }

    #[core::prelude::v1::test]
    fn panel_spawn_failure_reports_to_the_caller_and_leaves_the_bottom_error_alone() {
        let mut bridge = Bridge { fail_create: true, ..Default::default() };
        let store = store_with(&mut bridge);
        let token = store.begin_panel_tab(Some("/work"), None, None, Some(&mut bridge));
        let spawned = store.settle_panel_tab(token, Some(&mut bridge));
        assert!(spawned.tab.is_none());
        assert_eq!(spawned.error.as_deref(), Some("spawn failed"));
        assert_eq!(store.error(), None);
    }

    #[core::prelude::v1::test]
    fn a_still_valid_veto_kills_the_pty_before_it_joins_the_bucket() {
        let mut bridge = Bridge::default();
        let store = store_with(&mut bridge);
        let valid = Rc::new(Cell::new(true));
        let check = valid.clone();
        let token = store.begin_panel_tab(
            Some("/draft"),
            None,
            Some(Rc::new(move || check.get())),
            Some(&mut bridge),
        );
        valid.set(false);
        let spawned = store.settle_panel_tab(token, Some(&mut bridge));
        assert!(spawned.tab.is_none());
        assert!(bridge.closed.contains(&"t1".to_string()));
        assert!(store.panel_tab_of("t1").is_none());
    }

    #[core::prelude::v1::test]
    fn inspect_updates_program_names_for_dock_and_panel_tabs() {
        let mut bridge = Bridge::default();
        let store = store_with(&mut bridge);
        let dock = store.new_tab(Some("/work"), None, Some(&mut bridge)).unwrap();
        let panel_token = store.begin_panel_tab(Some("/work"), None, None, Some(&mut bridge));
        let panel = store.settle_panel_tab(panel_token, Some(&mut bridge)).tab.unwrap();
        assert_eq!(store.all_tabs().len(), 2);
        bridge.activities = Some(vec![TerminalActivity {
            id: panel.id.clone(),
            state: "busy".to_string(),
            binary: "node".to_string(),
            cwd: "/work".to_string(),
            processes: Vec::new(),
        }]);
        let all: Vec<String> = ids(&store.all_tabs());
        let activities = store.inspect(&all, Some(&mut bridge));
        assert_eq!(activities.len(), 1);
        assert_eq!(store.find_tab(&panel.id).unwrap().binary.as_deref(), Some("node"));
        assert_eq!(store.find_tab(&dock.id).unwrap().binary, None);
        assert_eq!(store.active_tab_id(), Some(dock.id));
    }

    #[core::prelude::v1::test]
    fn inspect_without_the_bridge_member_reports_unknown_rows() {
        let mut bridge = Bridge::default();
        let store = store_with(&mut bridge);
        let tab = store.new_tab(Some("/w"), None, Some(&mut bridge)).unwrap();
        let rows = store.inspect(&[tab.id.clone()], Some(&mut bridge));
        assert_eq!(rows[0].state, "unknown");
        assert_eq!(rows[0].binary, "zsh");
        assert_eq!(rows[0].cwd, "/w");
        assert!(rows[0].processes.is_empty());
    }

    #[core::prelude::v1::test]
    fn ssh_targets_throw_when_the_host_is_not_configured() {
        let target = to_ssh_target("h1", Some(&serde_json::json!({ "host": "example.com" }))).unwrap();
        assert_eq!(target.host, "example.com");
        assert_eq!(to_ssh_target("h1", None), Err("SSH host \"h1\" is not configured".to_string()));
        assert_eq!(
            to_ssh_target("h1", Some(&serde_json::json!({ "host": "-oProxy" }))),
            Err("SSH host \"h1\" is not configured".to_string())
        );
    }

    struct Hosts {
        host_id: Option<String>,
        hosts: BTreeMap<String, Value>,
        loaded: bool,
        load_calls: usize,
    }

    impl Hosts {
        fn new(host_id: Option<&str>) -> Self {
            Self { host_id: host_id.map(str::to_string), hosts: BTreeMap::new(), loaded: false, load_calls: 0 }
        }
    }

    impl NativeTerminalHosts for Hosts {
        fn visible_workspace_host_id(&self) -> Option<String> {
            self.host_id.clone()
        }
        fn host_for(&self, host_id: &str) -> Option<Value> {
            self.hosts.get(host_id).cloned()
        }
        fn loaded(&self) -> bool {
            self.loaded
        }
        fn load(&mut self) -> Result<Vec<Value>, String> {
            self.load_calls += 1;
            self.loaded = true;
            self.hosts.insert("h3".to_string(), serde_json::json!({ "host": "late" }));
            Ok(Vec::new())
        }
    }

    #[core::prelude::v1::test]
    fn resolves_the_active_workspace_ssh_target() {
        let mut none = Hosts::new(None);
        assert_eq!(active_workspace_ssh_target(&mut none), Ok(None));

        let mut ready = Hosts::new(Some("h1"));
        ready.hosts.insert("h1".to_string(), serde_json::json!({ "host": "dev" }));
        assert_eq!(active_workspace_ssh_target(&mut ready).unwrap().unwrap().host, "dev");

        let mut loaded = Hosts::new(Some("h2"));
        loaded.loaded = true;
        assert_eq!(
            active_workspace_ssh_target(&mut loaded),
            Err("SSH host \"h2\" is not configured".to_string())
        );

        let mut late = Hosts::new(Some("h3"));
        let target = active_workspace_ssh_target(&mut late).unwrap().unwrap();
        assert_eq!(target.host, "late");
        assert_eq!(late.load_calls, 1);
    }

    #[core::prelude::v1::test]
    fn bridge_members_gate_optional_methods() {
        let mut bridge = Bridge::default();
        {
            let mut members = NativeTerminalBridgeMembers::new(
                &mut bridge,
                &["createNativeTerminal", "onNativeTerminalOutput", "onNativeTerminalExit"],
            );
            assert!(can_use_native_terminal(Some(&members as &dyn NativeTerminalHost)));
            assert!(members.on_native_terminal_output(Box::new(|_, _| {})).is_some());
            assert!(members.inspect_native_terminals(&[]).is_none());
            members.native_terminal_input("t1", "x");
        }
        assert!(bridge.inputs.is_empty());
        let mut bridge = Bridge::default();
        {
            let members = NativeTerminalBridgeMembers::new(&mut bridge, &["createNativeTerminal"]);
            assert!(!can_use_native_terminal(Some(&members as &dyn NativeTerminalHost)));
        }
    }

    #[core::prelude::v1::test]
    fn refuses_an_ssh_host_that_is_not_configured() {
        let mut bridge = Bridge::default();
        let store = NativeTerminalStore::create(Some(&mut bridge), || Err("SSH host \"h1\" is not configured".to_string()));
        assert_eq!(store.new_tab(Some("/a"), None, Some(&mut bridge)), None);
        assert_eq!(store.error().as_deref(), Some("SSH host \"h1\" is not configured"));
        assert!(store.tabs().is_empty());
    }

    #[core::prelude::v1::test]
    fn use_native_terminal_creates_the_singleton_once() {
        let mut bridge = Bridge::default();
        GLOBAL_NATIVE_TERMINAL.with(|cell| *cell.borrow_mut() = None);
        let first = use_native_terminal(Some(&mut bridge), || Ok(None));
        first.set_open(true, Some(&mut bridge));
        let second = use_native_terminal(None, || Ok(None));
        assert!(second.open());
        assert!(Rc::ptr_eq(&first.state, &second.state), "later calls return the singleton");
        assert!(second.available());
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct NativeTerminalBucket {
    pub key: String,
    pub tabs: Vec<NativeTerminalTab>,
    pub panel_tabs: Vec<NativeTerminalTab>,
    pub active_tab_id: Option<String>,
    pub open: bool,
    pub pending: usize,
    pub last_used: u64,
    pub inflight: bool,
    pub panel_inflight: bool,
    pub merged_into: Option<String>,
}

pub fn make_bucket(key: &str) -> NativeTerminalBucket {
    NativeTerminalBucket {
        key: key.to_string(),
        ..Default::default()
    }
}

pub fn is_empty_bucket(bucket: &NativeTerminalBucket) -> bool {
    bucket.tabs.is_empty()
        && bucket.panel_tabs.is_empty()
        && !bucket.inflight
        && !bucket.panel_inflight
        && bucket.pending == 0
}

pub fn peek_bucket<'a>(
    buckets: &'a std::collections::HashMap<String, NativeTerminalBucket>,
    key: &str,
) -> Option<&'a NativeTerminalBucket> {
    buckets.get(key)
}

pub fn resolve_home(
    buckets: &std::collections::HashMap<String, NativeTerminalBucket>,
    start_key: &str,
) -> Option<String> {
    let mut current = start_key.to_string();
    let mut hops = 0usize;
    while hops < 32 {
        let bucket = buckets.get(&current)?;
        match bucket.merged_into.as_deref() {
            Some(next) if next != current => {
                current = next.to_string();
                hops += 1;
            }
            _ => return Some(current),
        }
    }
    None
}

pub fn to_running_tab(
    id: &str,
    shell: &str,
    cwd: &str,
    ssh: Option<NativeTerminalSshTarget>,
    pending_exit: Option<Option<i64>>,
) -> NativeTerminalTab {
    NativeTerminalTab {
        id: id.to_string(),
        shell: shell.to_string(),
        binary: None,
        cwd: cwd.to_string(),
        ssh,
        status: if pending_exit.is_some() {
            NativeTerminalTabStatus::Exited
        } else {
            NativeTerminalTabStatus::Running
        },
        exitCode: pending_exit.flatten(),
    }
}

pub fn spawn(
    bridge_available: bool,
    cols: Option<u16>,
    rows: Option<u16>,
) -> Option<(u16, u16)> {
    if !bridge_available {
        return None;
    }
    Some((cols.unwrap_or(80), rows.unwrap_or(24)))
}

pub fn new_tab_into(
    bucket: &mut NativeTerminalBucket,
    tab: NativeTerminalTab,
    is_panel: bool,
) {
    let id = tab.id.clone();
    if is_panel {
        bucket.panel_tabs.push(tab);
    } else {
        bucket.tabs.push(tab);
        bucket.active_tab_id = Some(id);
    }
}

pub fn new_panel_tab(
    bucket: &mut NativeTerminalBucket,
    tab: NativeTerminalTab,
    still_valid: bool,
) -> Result<NativeTerminalTab, &'static str> {
    if !still_valid {
        return Err("stale-panel-tab");
    }
    let out = tab.clone();
    new_tab_into(bucket, tab, true);
    Ok(out)
}
