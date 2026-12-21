#[derive(Debug, Clone, PartialEq)]
pub struct PanelTabSlot {
    pub id: String,
    pub start: f64,
    pub size: f64,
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
    let left = match next {
        Some(slot) => slot.start - gap / 2.0,
        None => match last {
            Some(slot) => slot.start + slot.size + gap / 2.0,
            None => 0.0,
        },
    };
    left.max(gap / 2.0)
}

pub trait PanelTabIdLike {
    fn id(&self) -> &str;
}

pub fn reordered_panel_tabs<T: Clone + PanelTabIdLike>(
    tabs: &[T],
    id: &str,
    index: f64,
) -> Option<Vec<T>> {
    let from = tabs.iter().position(|tab| tab.id() == id)?;
    if !index.is_finite() {
        return None;
    }
    let clamped = index.trunc().max(0.0).min((tabs.len() as f64) - 1.0);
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

pub fn panel_tab_preview_offset(index: usize, from: usize, to: usize, dragged_size: f64, gap: f64) -> f64 {
    if from < to && index > from && index <= to {
        return -dragged_size - gap;
    }
    if from > to && index >= to && index < from {
        return dragged_size + gap;
    }
    0.0
}

pub fn panel_tab_scroll_speed(
    pointer_x: f64,
    pointer_y: f64,
    left: f64,
    right: f64,
    top: f64,
    bottom: f64,
) -> f64 {
    if pointer_y < top || pointer_y > bottom {
        return 0.0;
    }
    let edge = 48.0f64.min((right - left) / 3.0);
    if edge <= 0.0 {
        return 0.0;
    }
    let left_amount = ((left + edge - pointer_x) / edge).clamp(0.0, 1.0);
    let right_amount = ((pointer_x - right + edge) / edge).clamp(0.0, 1.0);
    (right_amount - left_amount) * 720.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone)]
    struct Tab(&'static str);
    impl PanelTabIdLike for Tab {
        fn id(&self) -> &str {
            self.0
        }
    }

    fn slots() -> Vec<PanelTabSlot> {
        vec![
            PanelTabSlot { id: "a".to_string(), start: 0.0, size: 100.0 },
            PanelTabSlot { id: "b".to_string(), start: 100.0, size: 80.0 },
            PanelTabSlot { id: "c".to_string(), start: 180.0, size: 120.0 },
        ]
    }

    #[core::prelude::v1::test]
    fn computes_drop_index_skipping_dragged_slot() {
        let slots = slots();
        assert_eq!(panel_tab_drop_index(&slots, "b", 40.0), 0);
        assert_eq!(panel_tab_drop_index(&slots, "b", 60.0), 1);
        assert_eq!(panel_tab_drop_index(&slots, "a", 500.0), 2);
        assert_eq!(panel_tab_drop_index(&[], "a", 10.0), 0);
    }

    #[core::prelude::v1::test]
    fn computes_insert_left_and_slot_starts() {
        let slots = slots();
        assert_eq!(panel_tab_insert_left(&slots, 1, 8.0), 96.0);
        assert_eq!(panel_tab_insert_left(&slots, 3, 8.0), 304.0);
        assert_eq!(panel_tab_insert_left(&[], 0, 8.0), 4.0);
        assert_eq!(panel_tab_slot_start(&slots, 0, 1), 80.0);
        assert_eq!(panel_tab_slot_start(&slots, 2, 0), 0.0);
        assert_eq!(panel_tab_slot_start(&slots, 2, 9), 180.0);
        assert_eq!(panel_tab_slot_start(&slots, 9, 0), 0.0);
    }

    #[core::prelude::v1::test]
    fn reorders_tabs_with_clamped_target_index() {
        let tabs = vec![Tab("a"), Tab("b"), Tab("c")];
        let moved = reordered_panel_tabs(&tabs, "a", 2.9).unwrap();
        assert_eq!(moved.iter().map(|t| t.id()).collect::<Vec<_>>(), vec!["b", "c", "a"]);
        let back = reordered_panel_tabs(&tabs, "c", -5.0).unwrap();
        assert_eq!(back.iter().map(|t| t.id()).collect::<Vec<_>>(), vec!["c", "a", "b"]);
        assert!(reordered_panel_tabs(&tabs, "a", 0.0).is_none());
        assert!(reordered_panel_tabs(&tabs, "a", f64::NAN).is_none());
        assert!(reordered_panel_tabs(&tabs, "missing", 1.0).is_none());
    }

    #[core::prelude::v1::test]
    fn computes_preview_offsets_and_edge_scroll_speed() {
        assert_eq!(panel_tab_preview_offset(2, 0, 2, 100.0, 8.0), -108.0);
        assert_eq!(panel_tab_preview_offset(1, 2, 0, 100.0, 8.0), 108.0);
        assert_eq!(panel_tab_preview_offset(3, 0, 2, 100.0, 8.0), 0.0);
        assert_eq!(panel_tab_scroll_speed(0.0, 100.0, 0.0, 300.0, 0.0, 200.0), -720.0);
        assert_eq!(panel_tab_scroll_speed(300.0, 100.0, 0.0, 300.0, 0.0, 200.0), 720.0);
        assert_eq!(panel_tab_scroll_speed(150.0, 100.0, 0.0, 300.0, 0.0, 200.0), 0.0);
        assert_eq!(panel_tab_scroll_speed(0.0, 500.0, 0.0, 300.0, 0.0, 200.0), 0.0);
    }
}