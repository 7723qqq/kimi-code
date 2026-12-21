//! Port of packages/app-client/src/lib/wrapReorder.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

#[derive(Clone, Debug, PartialEq)]
pub struct WrapSlot {
    pub id: String,
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WrapFrame {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub column_gap: f64,
    pub row_gap: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WrapPoint {
    pub x: f64,
    pub y: f64,
}

pub fn wrap_layout(sizes: &[(f64, f64)], frame: WrapFrame) -> Vec<WrapPoint> {
    let mut x = frame.left;
    let mut y = frame.top;
    let mut row_height = 0.0;
    sizes
        .iter()
        .map(|(width, height)| {
            if x > frame.left && x + width > frame.right {
                x = frame.left;
                y += row_height + frame.row_gap;
                row_height = 0.0;
            }
            let position = WrapPoint { x, y };
            x += width + frame.column_gap;
            row_height = row_height.max(*height);
            position
        })
        .collect()
}

pub fn wrap_drop_index(slots: &[WrapSlot], from: usize, offset: WrapPoint, frame: WrapFrame) -> usize {
    let Some(source) = slots.get(from) else { return from };
    let others: Vec<WrapSlot> = slots
        .iter()
        .enumerate()
        .filter(|(index, _)| *index != from)
        .map(|(_, slot)| slot.clone())
        .collect();
    if others.is_empty() {
        return 0;
    }
    let mut rows: Vec<Vec<WrapSlot>> = Vec::new();
    for slot in &others {
        let same_row = rows
            .last()
            .is_some_and(|row| (row[0].top - slot.top).abs() < row[0].height / 2.0);
        if same_row {
            rows.last_mut().unwrap().push(slot.clone());
        } else {
            rows.push(vec![slot.clone()]);
        }
    }
    let left = source.left + offset.x;
    let top = source.top + offset.y;
    let y = top + source.height / 2.0;
    let mut row = &rows[0];
    let mut best = f64::INFINITY;
    for candidate in &rows {
        let row_top = candidate[0].top;
        let bottom = candidate.iter().map(|s| s.top + s.height).fold(f64::NEG_INFINITY, f64::max);
        let distance = if y < row_top {
            row_top - y
        } else if y > bottom {
            y - bottom
        } else {
            0.0
        };
        if distance < best {
            best = distance;
            row = candidate;
        }
    }
    let before = others.iter().position(|s| s.id == row[0].id).unwrap_or(0);
    let mut index = before;
    let mut nearest = f64::INFINITY;
    for to in before..=before + row.len() {
        let order = moved_order_ref(slots, from, to);
        let sizes: Vec<(f64, f64)> = order.iter().map(|s| (s.width, s.height)).collect();
        let placed = wrap_layout(&sizes, frame)[to];
        let distance = ((placed.x - left).powi(2) + (placed.y - top).powi(2)).sqrt();
        if distance < nearest {
            nearest = distance;
            index = to;
        }
    }
    index
}

pub fn moved_order_ref<T>(items: &[T], from: usize, to: usize) -> Vec<&T> {
    let mut next: Vec<&T> = items.iter().collect();
    if from >= next.len() {
        return next;
    }
    let item = next.remove(from);
    let at = to.min(next.len());
    next.insert(at, item);
    next
}

pub fn moved_order<T: Clone>(items: &[T], from: usize, to: usize) -> Vec<T> {
    let mut next = items.to_vec();
    if from >= next.len() {
        return next;
    }
    let item = next.remove(from);
    let at = to.min(next.len());
    next.insert(at, item);
    next
}

pub fn wrap_preview_offsets(slots: &[WrapSlot], from: usize, to: usize, frame: WrapFrame) -> Vec<WrapPoint> {
    let indices: Vec<usize> = (0..slots.len()).collect();
    let order = moved_order(&indices, from, to);
    let sizes: Vec<(f64, f64)> = order.iter().map(|i| (slots[*i].width, slots[*i].height)).collect();
    let placed = wrap_layout(&sizes, frame);
    let mut offsets = vec![WrapPoint { x: 0.0, y: 0.0 }; slots.len()];
    for (position, index) in order.iter().enumerate() {
        let slot = &slots[*index];
        let target = placed[position];
        offsets[*index] = WrapPoint { x: target.x - slot.left, y: target.y - slot.top };
    }
    offsets
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slot(id: &str, left: f64, top: f64) -> WrapSlot {
        WrapSlot { id: id.to_string(), left, top, width: 100.0, height: 20.0 }
    }

    fn frame() -> WrapFrame {
        WrapFrame { left: 0.0, top: 0.0, right: 220.0, column_gap: 10.0, row_gap: 5.0 }
    }

    #[core::prelude::v1::test]
    fn lays_out_and_reorders_wrapped_slots() {
        let positions = wrap_layout(&[(100.0, 20.0), (100.0, 30.0), (100.0, 10.0)], frame());
        assert_eq!(positions[0], WrapPoint { x: 0.0, y: 0.0 });
        assert_eq!(positions[1], WrapPoint { x: 110.0, y: 0.0 });
        assert_eq!(positions[2], WrapPoint { x: 0.0, y: 35.0 });
        assert_eq!(moved_order(&[1, 2, 3], 0, 2), vec![2, 3, 1]);
        let slots = vec![slot("a", 0.0, 0.0), slot("b", 110.0, 0.0), slot("c", 0.0, 25.0)];
        let index = wrap_drop_index(&slots, 0, WrapPoint { x: 115.0, y: 25.0 }, frame());
        assert!(index <= slots.len());
        let offsets = wrap_preview_offsets(&slots, 0, 2, frame());
        assert_eq!(offsets.len(), 3);
    }
}