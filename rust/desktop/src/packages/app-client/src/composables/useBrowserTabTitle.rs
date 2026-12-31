//! Port of packages/app-client/src/composables/useBrowserTabTitle.ts.
//! Persistence is provided by app-core storage; this module mirrors the pure
//! segment mutations and the reactive-state transitions.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::packages::app_core::src::lib::storage::{
    BrowserTabTitleSegment, BrowserTabTitleToken,
};

pub fn toggle_segment(segments: &[BrowserTabTitleSegment], id: BrowserTabTitleToken) -> Vec<BrowserTabTitleSegment> {
    segments
        .iter()
        .map(|segment| BrowserTabTitleSegment {
            id: segment.id,
            enabled: if segment.id == id {
                !segment.enabled
            } else {
                segment.enabled
            },
        })
        .collect()
}

pub fn move_segment(
    segments: &[BrowserTabTitleSegment],
    id: BrowserTabTitleToken,
    to_index: i64,
) -> Option<Vec<BrowserTabTitleSegment>> {
    let from_index = segments.iter().position(|segment| segment.id == id)?;
    let max_index = segments.len().saturating_sub(1) as i64;
    let clamped = to_index.clamp(0, max_index) as usize;
    if from_index == clamped {
        return None;
    }
    let mut list = segments.to_vec();
    let moved = list.remove(from_index);
    list.insert(clamped, moved);
    Some(list)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrowserTabTitleStore {
    pub segments: Vec<BrowserTabTitleSegment>,
}

pub fn reload_browser_tab_title(store: &mut BrowserTabTitleStore, next: Vec<BrowserTabTitleSegment>) {
    store.set_segments(next);
}

pub fn use_browser_tab_title(segments: Vec<BrowserTabTitleSegment>) -> BrowserTabTitleStore {
    BrowserTabTitleStore::new(segments)
}

impl BrowserTabTitleStore {
    pub fn new(segments: Vec<BrowserTabTitleSegment>) -> Self {
        Self { segments }
    }

    pub fn set_segments(&mut self, next: Vec<BrowserTabTitleSegment>) {
        self.segments = next;
    }

    pub fn toggle(&mut self, id: BrowserTabTitleToken) -> bool {
        let next = toggle_segment(&self.segments, id);
        let changed = next != self.segments;
        self.segments = next;
        changed
    }

    pub fn move_to(&mut self, id: BrowserTabTitleToken, to_index: i64) -> bool {
        let Some(next) = move_segment(&self.segments, id, to_index) else {
            return false;
        };
        self.segments = next;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::app_core::src::lib::storage::{
        default_browser_tab_title_segments, BrowserTabTitleSegment, BrowserTabTitleToken,
    };

    fn seg(id: BrowserTabTitleToken, enabled: bool) -> BrowserTabTitleSegment {
        BrowserTabTitleSegment { id, enabled }
    }

    #[core::prelude::v1::test]
    fn toggles_matching_segment_only() {
        let segments = vec![
            seg(BrowserTabTitleToken::Workspace, true),
            seg(BrowserTabTitleToken::Session, true),
        ];
        let toggled = toggle_segment(&segments, BrowserTabTitleToken::Session);
        assert_eq!(
            toggled,
            vec![
                seg(BrowserTabTitleToken::Workspace, true),
                seg(BrowserTabTitleToken::Session, false),
            ]
        );
    }

    #[core::prelude::v1::test]
    fn moves_segments_with_clamping_and_noops() {
        let segments = vec![
            seg(BrowserTabTitleToken::Workspace, true),
            seg(BrowserTabTitleToken::Session, true),
        ];
        assert_eq!(
            move_segment(&segments, BrowserTabTitleToken::Session, 0),
            Some(vec![
                seg(BrowserTabTitleToken::Session, true),
                seg(BrowserTabTitleToken::Workspace, true),
            ])
        );
        assert_eq!(
            move_segment(&segments, BrowserTabTitleToken::Workspace, 99),
            Some(vec![
                seg(BrowserTabTitleToken::Session, true),
                seg(BrowserTabTitleToken::Workspace, true),
            ])
        );
        assert_eq!(move_segment(&segments, BrowserTabTitleToken::Workspace, -5), None);
        assert_eq!(move_segment(&segments, BrowserTabTitleToken::Session, 99), None);
        assert_eq!(move_segment(&segments, BrowserTabTitleToken::Session, 1), None);
    }

    #[core::prelude::v1::test]
    fn store_applies_mutations_and_reports_change() {
        let mut store = BrowserTabTitleStore::new(default_browser_tab_title_segments());
        assert!(store.toggle(BrowserTabTitleToken::Session));
        assert!(!store.segments[1].enabled);
        assert!(store.move_to(BrowserTabTitleToken::Session, 0));
        assert_eq!(store.segments[0].id, BrowserTabTitleToken::Session);
        assert!(!store.move_to(BrowserTabTitleToken::Session, 0));
    }
}