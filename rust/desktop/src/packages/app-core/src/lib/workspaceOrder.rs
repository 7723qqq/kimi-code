//! Port of packages/app-core/src/lib/workspaceOrder.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use serde_json::Value;
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DropPosition {
    Before,
    After,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkspaceSortMode {
    Manual,
    Recent,
}

pub fn reconcileWorkspaceOrder(
    currentIds: &[String],
    storedOrder: &[String],
    initialRank: Option<&HashMap<String, f64>>,
) -> Option<Vec<String>> {
    if currentIds.is_empty() {
        return None;
    }
    let current_set: std::collections::HashSet<&str> =
        currentIds.iter().map(String::as_str).collect();
    let kept: Vec<String> = storedOrder
        .iter()
        .filter(|id| current_set.contains(id.as_str()))
        .cloned()
        .collect();
    let new_ids: Vec<String> = currentIds
        .iter()
        .filter(|id| !storedOrder.contains(*id))
        .cloned()
        .collect();
    if new_ids.is_empty() && kept.len() == storedOrder.len() {
        return None;
    }
    if storedOrder.is_empty() {
        if let Some(rank) = initialRank {
            let mut sorted = new_ids;
            sorted.sort_by(|a, b| {
                let rb = rank.get(b).copied().unwrap_or(f64::NEG_INFINITY);
                let ra = rank.get(a).copied().unwrap_or(f64::NEG_INFINITY);
                rb.partial_cmp(&ra).unwrap_or(std::cmp::Ordering::Equal)
            });
            return Some(sorted);
        }
    }
    let mut out = new_ids;
    out.extend(kept);
    Some(out)
}

pub fn sortByWorkspaceOrder<T: Clone>(items: &[T], ids: impl Fn(&T) -> &str, order: &[String]) -> Vec<T> {
    let index: HashMap<&str, i64> = order
        .iter()
        .enumerate()
        .map(|(i, id)| (id.as_str(), i as i64))
        .collect();
    let mut out = items.to_vec();
    out.sort_by_key(|item| index.get(ids(item)).copied().unwrap_or(-1));
    out
}

pub fn moveInOrder(order: &[String], fromId: &str, toId: &str, position: DropPosition) -> Vec<String> {
    let Some(from_idx) = order.iter().position(|x| x == fromId) else {
        return order.to_vec();
    };
    let Some(to_idx) = order.iter().position(|x| x == toId) else {
        return order.to_vec();
    };
    if from_idx == to_idx {
        return order.to_vec();
    }
    let mut next = order.to_vec();
    next.remove(from_idx);
    let shifted_to_idx = if from_idx < to_idx { to_idx - 1 } else { to_idx };
    let insert_idx = if position == DropPosition::Before {
        shifted_to_idx
    } else {
        shifted_to_idx + 1
    };
    next.insert(insert_idx, fromId.to_string());
    next
}

pub fn sortWorkspacesByRecent<T: Clone>(
    items: &[T],
    ids: impl Fn(&T) -> &str,
    recencyKey: &HashMap<String, f64>,
) -> Vec<T> {
    let mut out = items.to_vec();
    out.sort_by(|a, b| {
        let rb = recencyKey
            .get(ids(b))
            .copied()
            .unwrap_or(f64::NEG_INFINITY);
        let ra = recencyKey
            .get(ids(a))
            .copied()
            .unwrap_or(f64::NEG_INFINITY);
        rb.partial_cmp(&ra).unwrap_or(std::cmp::Ordering::Equal)
    });
    out
}

pub fn reconcileRecencyFloor(
    floor: &HashMap<String, f64>,
    currentKeys: &HashMap<String, f64>,
) -> (HashMap<String, f64>, bool) {
    let mut changed = false;
    let mut next = floor.clone();
    for (id, key) in currentKeys {
        let prev = next.get(id).copied().unwrap_or(f64::NEG_INFINITY);
        if *key > prev {
            next.insert(id.clone(), *key);
            changed = true;
        }
    }
    (next, changed)
}

pub fn currentActivityKeys<T>(
    sessions: &[T],
    get: impl Fn(&T) -> (Option<&str>, bool, &str, String),
) -> HashMap<String, f64> {
    let mut keys: HashMap<String, f64> = HashMap::new();
    for s in sessions {
        let (parent, archived, updated_at, wid) = get(s);
        if parent.is_some() || archived {
            continue;
        }
        let Some(t) = parse_js_date_ms(updated_at) else {
            continue;
        };
        let entry = keys.entry(wid).or_insert(f64::NEG_INFINITY);
        if t > *entry {
            *entry = t;
        }
    }
    keys
}

pub fn buildWorkspaceRecencyKeys<T>(
    workspaces: &[T],
    floor: &HashMap<String, f64>,
    get: impl Fn(&T) -> (String, Option<&str>),
) -> HashMap<String, f64> {
    let mut keys = HashMap::new();
    for w in workspaces {
        let (id, last_opened_at) = get(w);
        let f = floor.get(&id).copied().unwrap_or(f64::NEG_INFINITY);
        let opened = last_opened_at
            .and_then(parse_js_date_ms)
            .unwrap_or(f64::NEG_INFINITY);
        keys.insert(id, f.max(opened));
    }
    keys
}

pub fn pruneRecencyFloor(
    floor: &HashMap<String, f64>,
    aliveIds: &std::collections::HashSet<String>,
) -> (HashMap<String, f64>, bool) {
    if floor.keys().all(|id| aliveIds.contains(id)) {
        return (floor.clone(), false);
    }
    let mut next = HashMap::new();
    for (id, v) in floor {
        if aliveIds.contains(id) {
            next.insert(id.clone(), *v);
        }
    }
    (next, true)
}

fn parse_js_date_ms(iso: &str) -> Option<f64> {
    let secs = super::parse_iso_secs(iso)?;
    let frac = iso
        .get(19..)
        .and_then(|rest| {
            let rest = rest.strip_prefix('.')?;
            let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
            if digits.is_empty() {
                None
            } else {
                digits.parse::<f64>().ok().map(|v| v / 10f64.powi(digits.len() as i32))
            }
        })
        .unwrap_or(0.0);
    Some(secs as f64 * 1000.0 + frac * 1000.0)
}

pub fn _value_id(v: &Value) -> String {
    v.get("id").and_then(Value::as_str).unwrap_or("").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn workspace_order_helpers_match_ts() {
        let cur = vec!["a".to_string(), "b".to_string()];
        let stored = vec!["b".to_string(), "gone".to_string()];
        assert_eq!(
            reconcileWorkspaceOrder(&cur, &stored, None),
            Some(vec!["a".to_string(), "b".to_string()])
        );
        assert_eq!(
            moveInOrder(&cur, "a", "b", DropPosition::After),
            vec!["b".to_string(), "a".to_string()]
        );
        let mut floor = HashMap::new();
        floor.insert("w".to_string(), 10.0);
        let mut cur_keys = HashMap::new();
        cur_keys.insert("w".to_string(), 20.0);
        let (next, changed) = reconcileRecencyFloor(&floor, &cur_keys);
        assert!(changed);
        assert_eq!(next["w"], 20.0);
    }
}