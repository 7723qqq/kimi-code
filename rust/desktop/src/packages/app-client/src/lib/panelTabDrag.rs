//! Port of packages/app-client/src/lib/panelTabDrag.ts.

#[derive(Clone, Debug, PartialEq)]
pub struct PanelTabSlot {
    pub id: String,
    pub start: f64,
    pub size: f64,
}

pub trait ReorderableTab {
    fn id(&self) -> &str;
}

pub fn panel_tab_drop_index(slots: &[PanelTabSlot], id: &str, content_x: f64) -> usize {
    let mut index = 0usize;
    for slot in slots {
        if slot.id == id {
            continue;
        }
        if content_x < slot.start + slot.size / 2.0 {
            return index;
        }
        index += 1;
    }
    index
}

pub fn panel_tab_insert_left(slots: &[PanelTabSlot], index: usize, gap: f64) -> f64 {
    let next = slots.get(index);
    let last = slots.last();
    let left = match (next, last) {
        (Some(next), _) => next.start - gap / 2.0,
        (None, Some(last)) => last.start + last.size + gap / 2.0,
        (None, None) => 0.0,
    };
    (gap / 2.0).max(left)
}

pub fn reordered_panel_tabs<T: ReorderableTab + Clone>(
    tabs: &[T],
    id: &str,
    index: f64,
) -> Option<Vec<T>> {
    let from = tabs.iter().position(|tab| tab.id() == id)?;
    if !index.is_finite() {
        return None;
    }
    let clamped = index.trunc().clamp(0.0, tabs.len().saturating_sub(1) as f64);
    let to = clamped as usize;
    if from == to {
        return None;
    }
    let mut next = tabs.to_vec();
    let tab = next.remove(from);
    next.insert(to, tab);
    Some(next)
}

pub fn panel_tab_slot_start(slots: &[PanelTabSlot], from: usize, to: usize) -> f64 {
    let source = slots.get(from);
    let target = slots.get(to);
    match (source, target) {
        (None, _) => 0.0,
        (Some(source), None) => source.start,
        (Some(source), Some(target)) => {
            if from < to {
                target.start + target.size - source.size
            } else {
                target.start
            }
        }
    }
}

pub fn panel_tab_preview_offset(
    index: usize,
    from: usize,
    to: usize,
    dragged_size: f64,
    gap: f64,
) -> f64 {
    if from < to && index > from && index <= to {
        -dragged_size - gap
    } else if from > to && index >= to && index < from {
        dragged_size + gap
    } else {
        0.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PanelTabRect {
    pub left: f64,
    pub right: f64,
    pub top: f64,
    pub bottom: f64,
}

pub fn panel_tab_scroll_speed(pointer_x: f64, pointer_y: f64, rect: PanelTabRect) -> f64 {
    if pointer_y < rect.top || pointer_y > rect.bottom {
        return 0.0;
    }
    let edge = 48.0_f64.min((rect.right - rect.left) / 3.0);
    if edge <= 0.0 {
        return 0.0;
    }
    let left = ((rect.left + edge - pointer_x) / edge).clamp(0.0, 1.0);
    let right = ((pointer_x - rect.right + edge) / edge).clamp(0.0, 1.0);
    (right - left) * 720.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone, Debug, PartialEq)]
    struct Tab(&'static str);
    impl ReorderableTab for Tab {
        fn id(&self) -> &str {
            self.0
        }
    }

    fn slots() -> Vec<PanelTabSlot> {
        vec![
            PanelTabSlot { id: "a".to_string(), start: 0.0, size: 100.0 },
            PanelTabSlot { id: "b".to_string(), start: 110.0, size: 60.0 },
            PanelTabSlot { id: "c".to_string(), start: 180.0, size: 80.0 },
        ]
    }

    #[core::prelude::v1::test]
    fn computes_drop_index_skipping_dragged_slot() {
        let slots = slots();
        assert_eq!(panel_tab_drop_index(&slots, "a", 10.0), 0);
        assert_eq!(panel_tab_drop_index(&slots, "a", 120.0), 0);
        assert_eq!(panel_tab_drop_index(&slots, "c", 100.0), 1);
        assert_eq!(panel_tab_drop_index(&slots, "a", 1000.0), 2);
    }

    #[core::prelude::v1::test]
    fn computes_insert_left_and_slot_starts() {
        let slots = slots();
        assert_eq!(panel_tab_insert_left(&slots, 0, 8.0), 4.0);
        assert_eq!(panel_tab_insert_left(&slots, 1, 8.0), 106.0);
        assert_eq!(panel_tab_insert_left(&slots, 3, 8.0), 264.0);
        assert_eq!(panel_tab_insert_left(&[], 0, 8.0), 4.0);
        assert_eq!(panel_tab_slot_start(&slots, 0, 2), 160.0);
        assert_eq!(panel_tab_slot_start(&slots, 2, 0), 0.0);
        assert_eq!(panel_tab_slot_start(&slots, 1, 1), 110.0);
        assert_eq!(panel_tab_slot_start(&slots, 9, 9), 0.0);
    }

    #[core::prelude::v1::test]
    fn reorders_tabs_and_computes_offsets() {
        let tabs = vec![Tab("a"), Tab("b"), Tab("c")];
        assert_eq!(reordered_panel_tabs(&tabs, "a", 2.0), Some(vec![Tab("b"), Tab("c"), Tab("a")]));
        assert_eq!(reordered_panel_tabs(&tabs, "c", -4.0), Some(vec![Tab("c"), Tab("a"), Tab("b")]));
        assert_eq!(reordered_panel_tabs(&tabs, "a", 0.0), None);
        assert_eq!(reordered_panel_tabs(&tabs, "a", f64::NAN), None);
        assert_eq!(reordered_panel_tabs(&tabs, "x", 1.0), None);
        assert_eq!(panel_tab_preview_offset(1, 0, 2, 50.0, 4.0), -54.0);
        assert_eq!(panel_tab_preview_offset(1, 2, 0, 50.0, 4.0), 54.0);
        assert_eq!(panel_tab_preview_offset(0, 0, 2, 50.0, 4.0), 0.0);
    }

    #[core::prelude::v1::test]
    fn computes_scroll_speed() {
        let rect = PanelTabRect { left: 0.0, right: 300.0, top: 0.0, bottom: 40.0 };
        assert_eq!(panel_tab_scroll_speed(150.0, 41.0, rect), 0.0);
        assert_eq!(panel_tab_scroll_speed(0.0, 20.0, rect), -720.0);
        assert_eq!(panel_tab_scroll_speed(300.0, 20.0, rect), 720.0);
        assert_eq!(panel_tab_scroll_speed(150.0, 20.0, rect), 0.0);
    }
}