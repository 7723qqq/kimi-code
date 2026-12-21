//! Ported from packages/app-core/src/client/rowMemo.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use std::collections::HashMap;
use std::rc::Rc;

pub struct RowMemo<T: Clone> {
    key_of: Rc<dyn Fn(&T) -> String>,
    equal: Rc<dyn Fn(&T, &T) -> bool>,
    prev_rows: Vec<T>,
    prev_by_key: HashMap<String, T>,
}

impl<T: Clone> RowMemo<T> {
    pub fn new(
        key_of: impl Fn(&T) -> String + 'static,
        equal: impl Fn(&T, &T) -> bool + 'static,
    ) -> Self {
        Self {
            key_of: Rc::new(key_of),
            equal: Rc::new(equal),
            prev_rows: Vec::new(),
            prev_by_key: HashMap::new(),
        }
    }

    pub fn stabilize(&mut self, next: &[T]) -> Vec<T> {
        let mut by_key: HashMap<String, T> = HashMap::new();
        let mut unchanged = next.len() == self.prev_rows.len();
        let mut rows = Vec::with_capacity(next.len());
        for (index, row) in next.iter().enumerate() {
            let key = (self.key_of)(row);
            let kept = match self.prev_by_key.get(&key) {
                Some(prev) if (self.equal)(prev, row) => prev.clone(),
                _ => row.clone(),
            };
            by_key.insert((self.key_of)(&kept), kept.clone());
            if unchanged {
                let same = self
                    .prev_rows
                    .get(index)
                    .map(|old| (self.equal)(old, &kept))
                    .unwrap_or(false);
                if !same {
                    unchanged = false;
                }
            }
            rows.push(kept);
        }
        self.prev_by_key = by_key;
        if unchanged {
            return self.prev_rows.clone();
        }
        self.prev_rows = rows.clone();
        rows
    }
}

pub fn createRowMemo<T: Clone + 'static>(
    key_of: impl Fn(&T) -> String + 'static,
    equal: impl Fn(&T, &T) -> bool + 'static,
) -> RowMemo<T> {
    RowMemo::new(key_of, equal)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone, Debug, PartialEq)]
    struct Row {
        id: String,
        v: i32,
    }

    #[core::prelude::v1::test]
    fn keeps_equal_rows_and_replaces_changed() {
        let mut memo = createRowMemo(|r: &Row| r.id.clone(), |a, b| a.v == b.v);
        let a1 = memo.stabilize(&[Row { id: "a".into(), v: 1 }, Row { id: "b".into(), v: 2 }]);
        let a2 = memo.stabilize(&[Row { id: "a".into(), v: 1 }, Row { id: "b".into(), v: 3 }]);
        assert_eq!(a1.len(), 2);
        assert_eq!(a2[1].v, 3);
        assert_eq!(a2[0].v, 1);
    }
}