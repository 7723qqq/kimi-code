//! Port of `packages/app-components/src/chat/VirtualList.vue` (140 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::collections::{BTreeSet, HashMap, HashSet};

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/VirtualList.vue";
pub const TS_LINES: usize = 140;

pub const TS_FUNCTIONS: &[&str] = &[
    "layout",
    "measure",
    "trackFocus",
    "reveal",
    "release",
    "adjustScrollForKeys",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[("Entry", "type")];

pub const MIN_OVERSCAN_PX: f64 = 400.0;

pub fn virtual_list_el(
    state: ListState,
    render_item: impl FnMut(usize, &mut Window, &mut App) -> AnyElement + 'static,
) -> List {
    list(state, render_item).size_full()
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub key: String,
    pub index: usize,
    pub space: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct VirtualLayout {
    pub entries: Vec<Entry>,
    pub space_after: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Viewport {
    pub top: f64,
    pub height: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub items: Vec<Value>,
    pub itemKey: Value,
    pub itemSize: f64,
    pub gap: f64,
    pub enabled: bool,
    pub overscan: f64,
    pub scrollRoot: String,
}

#[derive(Clone, Debug, Default)]
pub struct VirtualListState {
    pub viewport: Option<Viewport>,
    pub pinned: HashSet<String>,
    pub focused: Option<String>,
}

impl VirtualListState {
    pub fn stride(item_size: f64, gap: f64) -> f64 {
        item_size + gap
    }

    pub fn measure(&mut self, scroller_top: f64, root_top: f64, client_height: f64) -> bool {
        let top = scroller_top - root_top;
        let next = Viewport { top, height: client_height };
        if self.viewport == Some(next) {
            return false;
        }
        self.viewport = Some(next);
        true
    }

    pub fn layout(
        &self,
        keys: &[String],
        item_size: f64,
        gap: f64,
        enabled: bool,
        overscan: f64,
    ) -> VirtualLayout {
        let count = keys.len();
        if !enabled || count == 0 {
            return VirtualLayout { entries: Vec::new(), space_after: 0.0 };
        }
        let stride = Self::stride(item_size, gap);
        let positions: HashMap<&str, usize> = keys
            .iter()
            .enumerate()
            .map(|(idx, k)| (k.as_str(), idx))
            .collect();
        let mut chosen = BTreeSet::new();
        if let Some(vp) = self.viewport {
            let padding = MIN_OVERSCAN_PX.max(vp.height * overscan);
            let first = ((vp.top - padding) / stride).floor().max(0.0) as usize;
            let last = ((vp.top + vp.height + padding) / stride)
                .ceil()
                .max(0.0)
                .min((count - 1) as f64) as usize;
            for i in first..=last {
                chosen.insert(i);
            }
        }
        for key in self.pinned.iter().chain(self.focused.iter()) {
            if let Some(&idx) = positions.get(key.as_str()) {
                chosen.insert(idx);
            }
        }
        let mut entries = Vec::with_capacity(chosen.len());
        let mut previous: isize = -1;
        for index in chosen {
            let space = if previous < 0 {
                index as f64 * stride
            } else if index as isize > previous + 1 {
                (index as isize - previous) as f64 * stride - item_size
            } else {
                0.0
            };
            entries.push(Entry { key: keys[index].clone(), index, space });
            previous = index as isize;
        }
        let space_after = if previous < 0 {
            (count - 1) as f64 * stride + item_size
        } else {
            (count as isize - 1 - previous) as f64 * stride
        };
        VirtualLayout { entries, space_after }
    }

    pub fn reveal(&mut self, keys: &[String], key: &str) -> bool {
        if !keys.iter().any(|k| k == key) {
            return false;
        }
        self.pinned.insert(key.to_string());
        true
    }

    pub fn release(&mut self) {
        self.pinned.clear();
    }

    pub fn set_focused(&mut self, key: Option<String>) {
        self.focused = key;
    }

    pub fn scroll_delta_for_keys(
        &self,
        previous: &[String],
        next: &[String],
        item_size: f64,
        gap: f64,
        enabled: bool,
    ) -> f64 {
        let Some(current) = self.viewport else {
            return 0.0;
        };
        if !enabled || previous.is_empty() {
            return 0.0;
        }
        let stride = Self::stride(item_size, gap);
        let index = (current.top / stride)
            .floor()
            .max(0.0)
            .min((previous.len() - 1) as f64) as usize;
        let Some(moved) = next.iter().position(|k| k == &previous[index]) else {
            return 0.0;
        };
        if moved == index {
            0.0
        } else {
            (moved as isize - index as isize) as f64 * stride
        }
    }

    pub fn bind(&mut self, scroller_top: f64, root_top: f64, client_height: f64) -> bool {
        self.measure(scroller_top, root_top, client_height)
    }

    pub fn unbind(&mut self) {
        self.viewport = None;
        self.focused = None;
    }

    pub fn on_focus_change(&mut self, key: Option<String>) {
        self.track_focus(key);
    }

    pub fn track_focus(&mut self, key: Option<String>) {
        self.set_focused(key);
    }

    pub fn adjust_scroll_for_keys(
        &self,
        previous: &[String],
        next: &[String],
        item_size: f64,
        gap: f64,
        enabled: bool,
    ) -> f64 {
        self.scroll_delta_for_keys(previous, next, item_size, gap, enabled)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn computes_window_spaces_pinned_focus_and_scroll_shift() {
        let keys: Vec<String> = (0..50).map(|i| format!("row-{i}")).collect();
        let mut state = VirtualListState::default();
        assert!(state.measure(1000.0, 0.0, 200.0));
        assert!(state.reveal(&keys, "row-0"));
        state.set_focused(Some("row-49".into()));
        let layout = state.layout(&keys, 40.0, 10.0, true, 1.0);
        assert_eq!(layout.entries.first().map(|e| e.index), Some(0));
        assert_eq!(layout.entries.last().map(|e| e.index), Some(49));
        assert!(layout.entries[1].space > 0.0);
        assert_eq!(layout.space_after, 0.0);

        let mut next = vec!["new-head".to_string()];
        next.extend(keys.clone());
        let delta = state.scroll_delta_for_keys(&keys, &next, 40.0, 10.0, true);
        assert_eq!(delta, 50.0);
        state.release();
        assert!(state.pinned.is_empty());
    }
}
