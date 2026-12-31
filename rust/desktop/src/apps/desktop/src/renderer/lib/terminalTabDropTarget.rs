//! Port of `apps/desktop/src/renderer/lib/terminalTabDropTarget.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use crate::packages::app_client::src::lib::panel_tab_drag::{panel_tab_drop_index, panel_tab_insert_left, PanelTabSlot};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/lib/terminalTabDropTarget.ts";
pub const TS_LINES: usize = 61;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DropRect {
    pub left: f64,
    pub right: f64,
    pub top: f64,
    pub bottom: f64,
    pub width: f64,
    pub height: f64,
}

pub trait TabDropElement: Send + Sync {
    fn rect(&self) -> DropRect;
    fn scroll_left(&self) -> f64 { 0.0 }
    fn tab_slots(&self) -> Vec<(String, DropRect)> { vec![] }
    fn column_gap(&self) -> f64 { 0.0 }
}

pub fn point_inside_element(element: Option<&dyn TabDropElement>, x: f64, y: f64) -> bool {
    let Some(element) = element else { return false; };
    let rect = element.rect();
    rect.width > 0.0 && rect.height > 0.0 && x >= rect.left && x <= rect.right && y >= rect.top && y <= rect.bottom
}

pub trait TerminalTabDropTarget: Send + Sync {
    fn hover(&self, x: f64, y: f64) -> Option<usize>;
    fn clear(&self);
}

struct RegisteredTarget {
    id: u64,
    target: Arc<dyn TerminalTabDropTarget>,
}

pub struct DropTargetsRegistry {
    targets: Mutex<Vec<RegisteredTarget>>,
    next_id: AtomicU64,
}

impl DropTargetsRegistry {
    pub fn new() -> Self { Self { targets: Mutex::new(vec![]), next_id: AtomicU64::new(0) } }

    pub fn register(&self, target: Arc<dyn TerminalTabDropTarget>) -> u64 {
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        self.targets.lock().unwrap().push(RegisteredTarget { id, target });
        id
    }

    pub fn unregister(&self, id: u64) -> bool {
        let mut targets = self.targets.lock().unwrap();
        let before = targets.len();
        targets.retain(|entry| entry.id != id);
        targets.len() != before
    }

    pub fn hover(&self, x: f64, y: f64) -> Option<usize> {
        let mut index = None;
        for entry in self.targets.lock().unwrap().iter() {
            if let Some(next) = entry.target.hover(x, y) {
                index = Some(next);
            }
        }
        index
    }

    pub fn clear(&self) {
        for entry in self.targets.lock().unwrap().iter() {
            entry.target.clear();
        }
    }
}

impl Default for DropTargetsRegistry {
    fn default() -> Self { Self::new() }
}

fn right_registry() -> &'static DropTargetsRegistry {
    static CELL: OnceLock<DropTargetsRegistry> = OnceLock::new();
    CELL.get_or_init(DropTargetsRegistry::new)
}
fn bottom_registry() -> &'static DropTargetsRegistry {
    static CELL: OnceLock<DropTargetsRegistry> = OnceLock::new();
    CELL.get_or_init(DropTargetsRegistry::new)
}

pub fn right_panel_drop_targets() -> &'static DropTargetsRegistry { right_registry() }
pub fn bottom_panel_drop_targets() -> &'static DropTargetsRegistry { bottom_registry() }

pub struct TabBarDropTarget {
    bar: Option<Arc<dyn TabDropElement + Send + Sync>>,
    tabs: Option<Arc<dyn TabDropElement + Send + Sync>>,
    enabled: Box<dyn Fn() -> bool + Send + Sync>,
    left: Mutex<Option<f64>>,
}

impl TabBarDropTarget {
    pub fn new(
        bar: Option<Arc<dyn TabDropElement + Send + Sync>>,
        tabs: Option<Arc<dyn TabDropElement + Send + Sync>>,
        enabled: impl Fn() -> bool + Send + Sync + 'static,
    ) -> Self {
        Self { bar, tabs, enabled: Box::new(enabled), left: Mutex::new(None) }
    }

    pub fn left(&self) -> Option<f64> { *self.left.lock().unwrap() }
}

impl TerminalTabDropTarget for TabBarDropTarget {
    fn hover(&self, x: f64, y: f64) -> Option<usize> {
        let (Some(bar), Some(container)) = (self.bar.as_ref(), self.tabs.as_ref()) else {
            *self.left.lock().unwrap() = None;
            return None;
        };
        if !(self.enabled)() || !point_inside_element(Some(bar.as_ref()), x, y) {
            *self.left.lock().unwrap() = None;
            return None;
        }
        let origin = container.rect().left - container.scroll_left();
        let slots: Vec<PanelTabSlot> = container
            .tab_slots()
            .into_iter()
            .map(|(id, bounds)| PanelTabSlot { id, start: bounds.left - origin, size: bounds.width })
            .collect();
        let index = panel_tab_drop_index(&slots, "", x - origin);
        let gap = container.column_gap();
        *self.left.lock().unwrap() = Some(panel_tab_insert_left(&slots, index, gap));
        Some(index)
    }

    fn clear(&self) { *self.left.lock().unwrap() = None; }
}

pub fn use_tab_bar_drop_target(
    targets: &DropTargetsRegistry,
    target: Arc<TabBarDropTarget>,
) -> (u64, Arc<TabBarDropTarget>) {
    let id = targets.register(target.clone());
    (id, target)
}

fn create_drop_targets() -> DropTargetsRegistry {
    DropTargetsRegistry::default()
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Elem { rect: DropRect, scroll: f64, tabs: Vec<(String, DropRect)>, gap: f64 }
    impl TabDropElement for Elem {
        fn rect(&self) -> DropRect { self.rect }
        fn scroll_left(&self) -> f64 { self.scroll }
        fn tab_slots(&self) -> Vec<(String, DropRect)> { self.tabs.clone() }
        fn column_gap(&self) -> f64 { self.gap }
    }
    fn r(left: f64, width: f64) -> DropRect { DropRect { left, right: left + width, top: 0.0, bottom: 20.0, width, height: 20.0 } }

    #[core::prelude::v1::test]
    fn registry_and_tab_bar_hover_compute_insertion() {
        let reg = DropTargetsRegistry::new();
        let bar: Arc<dyn TabDropElement> = Arc::new(Elem { rect: r(0.0, 200.0), scroll: 0.0, tabs: vec![], gap: 0.0 });
        let tabs: Arc<dyn TabDropElement> = Arc::new(Elem {
            rect: r(0.0, 200.0), scroll: 10.0, gap: 4.0,
            tabs: vec![("a".into(), r(10.0, 40.0)), ("b".into(), r(54.0, 40.0))],
        });
        let target = Arc::new(TabBarDropTarget::new(Some(bar), Some(tabs), || true));
        let id = reg.register(target.clone());
        assert!(point_inside_element(Some(target.bar.as_ref().unwrap().as_ref()), 10.0, 10.0));
        assert!(!point_inside_element(None, 1.0, 1.0));
        let idx = reg.hover(20.0, 10.0).unwrap();
        assert_eq!(idx, 0);
        assert!(target.left().is_some());
        assert!(reg.hover(500.0, 10.0).is_none());
        assert!(target.left().is_none());
        target.clear();
        reg.clear();
        assert!(reg.unregister(id));
        assert!(reg.hover(20.0, 10.0).is_none());
    }
}