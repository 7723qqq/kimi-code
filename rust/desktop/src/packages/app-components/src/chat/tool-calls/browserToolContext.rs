//! Port of `packages/app-components/src/chat/tool-calls/browserToolContext.ts`.
//!
//! The TS module is the Vue injection key for the computed map of browser
//! tool contexts:
//!
//! ```ts
//! export const BrowserToolContextKey: InjectionKey<ComputedRef<ReadonlyMap<ToolCall, BrowserToolContext>>> =
//!   Symbol('BrowserToolContext');
//! ```
//!
//! The Rust port keeps the key identity and models the reactive types with
//! the desktop port's usual host traits: `ComputedRef` becomes a
//! `Computed<T>` backed by any `ComputedHost`, `ReadonlyMap<ToolCall, …>`
//! becomes an immutable `BrowserToolContextMap` keyed by tool call identity,
//! and Vue's provide/inject pair becomes `BrowserToolContextProvider`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

use std::cell::RefCell;
use std::collections::BTreeMap;

use crate::packages::app_components::src::chat::tool_calls::browserToolPresentation::BrowserToolContext;
use crate::packages::app_core::src::client::types::ToolCall;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/tool-calls/browserToolContext.ts";
pub const TS_LINES: usize = 6;

pub const TS_EXPORTS: &[(&str, &str)] = &[("BrowserToolContextKey", "const")];

/// The key's identity: `Symbol('BrowserToolContext')`.
pub const BROWSER_TOOL_CONTEXT_KEY: &str = "symbol:BrowserToolContext";

/// The identity of a `ToolCall` used as a map key.
///
/// The TS map keys on the whole `ToolCall` object; the id is what identifies a
/// tool call, and two distinct calls never share one.
pub fn tool_call_key(tool: &ToolCall) -> String {
    tool.id.clone()
}

/// `ReadonlyMap<ToolCall, BrowserToolContext>`: immutable lookups only.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserToolContextMap {
    entries: BTreeMap<String, BrowserToolContext>,
}

impl BrowserToolContextMap {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn from_entries(entries: impl IntoIterator<Item = (String, BrowserToolContext)>) -> Self {
        Self { entries: entries.into_iter().collect() }
    }

    pub fn get(&self, tool: &ToolCall) -> Option<&BrowserToolContext> {
        self.entries.get(&tool_call_key(tool))
    }

    pub fn has(&self, tool: &ToolCall) -> bool {
        self.entries.contains_key(&tool_call_key(tool))
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Iteration in key order, as `Map` iteration is insertion order in the TS.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &BrowserToolContext)> {
        self.entries.iter().map(|(id, context)| (id.as_str(), context))
    }
}

/// A ref that the host may change; `Computed` reads the latest value.
pub struct Ref<T> {
    value: RefCell<T>,
}

impl<T> Ref<T> {
    pub fn new(value: T) -> Self {
        Self { value: RefCell::new(value) }
    }

    pub fn set(&self, value: T) {
        *self.value.borrow_mut() = value;
    }

    pub fn get(&self) -> T
    where
        T: Clone,
    {
        self.value.borrow().clone()
    }

    pub fn with<R>(&self, read: impl FnOnce(&T) -> R) -> R {
        read(&self.value.borrow())
    }
}

/// `ComputedRef<T>`: a lazily evaluated, cached read over its dependencies.
///
/// The TS computed dedupes by dependency identity; here the host decides when
/// the cached value is stale through `is_stale`, and `get` recomputes only
/// then.
pub trait ComputedHost {
    type Output;

    fn is_stale(&self) -> bool;
    fn compute(&mut self) -> Self::Output;
}

pub struct Computed<H: ComputedHost> {
    host: RefCell<H>,
    cached: RefCell<Option<H::Output>>,
}

impl<H: ComputedHost> Computed<H> {
    pub fn new(host: H) -> Self {
        Self { host: RefCell::new(host), cached: RefCell::new(None) }
    }

    /// Reads `.value`: recompute when the dependencies changed, else reuse.
    pub fn get(&self) -> H::Output
    where
        H::Output: Clone,
    {
        let stale = self.cached.borrow().is_none() || self.host.borrow().is_stale();
        if stale {
            let value = self.host.borrow_mut().compute();
            *self.cached.borrow_mut() = Some(value);
        }
        self.cached.borrow().as_ref().cloned().expect("computed value was just filled")
    }
}

/// A computed `BrowserToolContextMap`, the type the injection key carries.
pub type BrowserToolContextComputed = Computed<BrowserToolContextHost>;

/// The host of `BrowserToolContextKey`'s computed map: recompute from the
/// caller's turns whenever `is_stale` reports a change.
pub struct BrowserToolContextHost {
    turns: Ref<Vec<crate::packages::app_components::src::chat::tool_calls::browserToolPresentation::BrowserTurnSource>>,
    generation: Ref<u64>,
    computed_generation: RefCell<u64>,
}

impl BrowserToolContextHost {
    pub fn new(turns: Vec<crate::packages::app_components::src::chat::tool_calls::browserToolPresentation::BrowserTurnSource>) -> Self {
        Self { turns: Ref::new(turns), generation: Ref::new(0), computed_generation: RefCell::new(0) }
    }

    /// Replaces the turns the computed map is derived from.
    pub fn set_turns(&self, turns: Vec<crate::packages::app_components::src::chat::tool_calls::browserToolPresentation::BrowserTurnSource>) {
        self.turns.set(turns);
        self.generation.set(self.generation.get() + 1);
    }
}

impl ComputedHost for BrowserToolContextHost {
    type Output = BrowserToolContextMap;

    fn is_stale(&self) -> bool {
        *self.computed_generation.borrow() != self.generation.get()
    }

    fn compute(&mut self) -> Self::Output {
        *self.computed_generation.borrow_mut() = self.generation.get();
        let turns = self.turns.get();
        let contexts = crate::packages::app_components::src::chat::tool_calls::browserToolPresentation::browser_tool_contexts(&turns);
        let mut entries = BTreeMap::new();
        for (turn_index, tool_index, context) in contexts.entries {
            let id = turns
                .get(turn_index)
                .and_then(|turn| turn.tools.get(tool_index))
                .and_then(|tool| tool.id.clone())
                .unwrap_or_else(|| format!("{turn_index}:{tool_index}"));
            entries.insert(id, context);
        }
        BrowserToolContextMap { entries }
    }
}

/// Vue's `app.provide`/`inject` pair for `BrowserToolContextKey`.
pub struct BrowserToolContextProvider<H: ComputedHost<Output = BrowserToolContextMap> = BrowserToolContextHost> {
    value: Computed<H>,
}

impl<H: ComputedHost<Output = BrowserToolContextMap>> BrowserToolContextProvider<H> {
    pub fn new(value: Computed<H>) -> Self {
        Self { value }
    }

    /// `provide(BrowserToolContextKey, value)` hands the computed ref down.
    pub fn provide(&self) -> &Computed<H> {
        &self.value
    }

    /// `inject(BrowserToolContextKey)`: no provider yields no value.
    pub fn inject<'a>(current: Option<&'a Self>) -> Option<&'a Computed<H>> {
        current.map(|provider| provider.provide())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tool(id: &str) -> ToolCall {
        ToolCall { id: id.to_string(), ..Default::default() }
    }

    fn context(page: &str) -> BrowserToolContext {
        BrowserToolContext { page: Some(page.to_string()), ..Default::default() }
    }

    struct MapHost {
        map: BrowserToolContextMap,
        stale: Ref<u64>,
        generation: Ref<u64>,
        calls: Ref<u64>,
    }

    impl ComputedHost for MapHost {
        type Output = BrowserToolContextMap;

        fn is_stale(&self) -> bool {
            self.generation.get() != self.stale.get()
        }

        fn compute(&mut self) -> Self::Output {
            self.stale.set(self.generation.get());
            self.calls.set(self.calls.get() + 1);
            self.map.clone()
        }
    }

    #[core::prelude::v1::test]
    fn injection_key_keeps_its_symbol_description() {
        assert_eq!(BROWSER_TOOL_CONTEXT_KEY, "symbol:BrowserToolContext");
        assert_eq!(TS_EXPORTS, &[("BrowserToolContextKey", "const")]);
        assert_eq!(TS_LINES, 6);
    }

    #[core::prelude::v1::test]
    fn readonly_map_looks_up_by_tool_call_identity() {
        let map = BrowserToolContextMap::from_entries([
            (tool_call_key(&tool("a")), context("A")),
            (tool_call_key(&tool("b")), context("B")),
        ]);
        assert_eq!(map.len(), 2);
        assert!(!map.is_empty());
        assert_eq!(map.get(&tool("a")).and_then(|c| c.page.as_deref()), Some("A"));
        assert!(map.has(&tool("b")));
        assert_eq!(map.get(&tool("missing")), None);
        assert!(!map.has(&tool("missing")));
        let ids: Vec<&str> = map.iter().map(|(id, _)| id).collect();
        assert_eq!(ids, vec!["a", "b"]);
        assert!(BrowserToolContextMap::new().is_empty());
        // Same id, different payload fields: still the same map entry.
        let mut variant = tool("a");
        variant.name = "Browser".into();
        assert_eq!(map.get(&variant).and_then(|c| c.page.as_deref()), Some("A"));
    }

    #[core::prelude::v1::test]
    fn computed_reads_lazily_and_caches_until_stale() {
        let host = MapHost {
            map: BrowserToolContextMap::from_entries([("a".to_string(), context("A"))]),
            stale: Ref::new(0),
            generation: Ref::new(1),
            calls: Ref::new(0),
        };
        let computed = Computed::new(host);
        assert_eq!(computed.get().len(), 1);
        assert_eq!(computed.get().len(), 1);
        assert_eq!(computed.host.borrow().calls.get(), 1);
        computed.host.borrow().generation.set(2);
        let _ = computed.get();
        assert_eq!(computed.host.borrow().calls.get(), 2);
    }

    #[core::prelude::v1::test]
    fn provide_and_inject_hand_the_computed_down() {
        let computed = Computed::new(MapHost {
            map: BrowserToolContextMap::new(),
            stale: Ref::new(0),
            generation: Ref::new(0),
            calls: Ref::new(0),
        });
        let provider = BrowserToolContextProvider::new(computed);
        let injected = BrowserToolContextProvider::inject(Some(&provider)).unwrap();
        assert!(injected.get().is_empty());
        assert!(BrowserToolContextProvider::<MapHost>::inject(None).is_none());
    }

    #[core::prelude::v1::test]
    fn host_computes_contexts_from_turns() {
        use crate::packages::app_components::src::chat::tool_calls::browserToolPresentation::{
            BrowserToolSource, BrowserTurnSource, BROWSER_PROTOCOL,
        };
        use crate::packages::app_core::src::lib::normalize_tool_name::BROWSER_TOOL_NAME;
        use serde_json::json;

        let turn = BrowserTurnSource {
            session_id: Some("s".into()),
            tools: vec![BrowserToolSource {
                id: Some("t1".into()),
                name: Some(BROWSER_TOOL_NAME.into()),
                arg: json!({"protocol": BROWSER_PROTOCOL, "operation": "tab.navigate", "tabId": "tab1"})
                    .to_string(),
                output: Some(vec![json!({"ok": true, "tab": {"tabId": "tab1", "url": "https://a.test/", "title": "A"}}).to_string()]),
                status: Some("ok".into()),
                ..Default::default()
            }],
        };
        let host = BrowserToolContextHost::new(vec![turn]);
        let computed = Computed::new(host);
        let map = computed.get();
        assert_eq!(map.len(), 1);
        let page = map.get(&tool("t1")).and_then(|c| c.page.as_deref());
        assert_eq!(page, Some("A"));
        // Same turns, no change: no recompute.
        let again = computed.get();
        assert_eq!(again.len(), 1);
        // New turns invalidate the cached map.
        computed.host.borrow().set_turns(Vec::new());
        assert!(computed.get().is_empty());
    }
}
