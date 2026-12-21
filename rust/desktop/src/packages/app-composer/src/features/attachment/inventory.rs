//! Pure state-machine portion of packages/app-composer/src/features/attachment/inventory.ts.
//! ProseMirror step/plugin plumbing is represented by serializable operations and doc trees.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AttachmentInventoryState {
    pub ordered_ids: Vec<String>,
    pub active_ids: BTreeSet<String>,
    pub ref_counts: BTreeMap<String, usize>,
    pub resource_revision: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AttachmentInventoryOperation {
    Activate { att_id: String, index: usize },
    Deactivate { att_id: String, index: usize },
    Reorder { att_id: String, from: usize, to: usize },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AttachmentDocNode {
    pub node_type: String,
    pub attrs: Value,
    pub children: Vec<AttachmentDocNode>,
}

fn clamp_index(index: i64, length: usize) -> usize {
    let clamped = index.max(0) as usize;
    clamped.min(length)
}

fn walk_attachments<'a>(node: &'a AttachmentDocNode, visit: &mut impl FnMut(&'a AttachmentDocNode)) {
    if node.node_type == "attachment" {
        visit(node);
        return;
    }
    for child in &node.children {
        walk_attachments(child, visit);
    }
}

pub fn attachment_ref_counts(doc: &AttachmentDocNode) -> BTreeMap<String, usize> {
    let mut counts = BTreeMap::new();
    walk_attachments(doc, &mut |node| {
        if let Some(att_id) = node.attrs.get("attId").and_then(Value::as_str) {
            *counts.entry(att_id.to_string()).or_insert(0) += 1;
        }
    });
    counts
}

pub fn non_media_attachment_ids(doc: &AttachmentDocNode) -> BTreeSet<String> {
    let mut ids = BTreeSet::new();
    walk_attachments(doc, &mut |node| {
        let kind = node.attrs.get("kind").and_then(Value::as_str);
        if matches!(kind, Some("file") | Some("folder")) {
            if let Some(att_id) = node.attrs.get("attId").and_then(Value::as_str) {
                ids.insert(att_id.to_string());
            }
        }
    });
    ids
}

pub fn equal_counts(left: &BTreeMap<String, usize>, right: &BTreeMap<String, usize>) -> bool {
    left == right
}

pub fn apply_attachment_inventory_operation(
    state: &AttachmentInventoryState,
    operation: &AttachmentInventoryOperation,
) -> AttachmentInventoryState {
    let mut next = state.clone();
    match operation {
        AttachmentInventoryOperation::Activate { att_id, index } => {
            if next.active_ids.contains(att_id) {
                return state.clone();
            }
            let index = clamp_index(*index as i64, next.ordered_ids.len());
            next.active_ids.insert(att_id.clone());
            next.ordered_ids.insert(index, att_id.clone());
        }
        AttachmentInventoryOperation::Deactivate { att_id, .. } => {
            if !next.active_ids.remove(att_id) {
                return state.clone();
            }
            if let Some(index) = next.ordered_ids.iter().position(|id| id == att_id) {
                next.ordered_ids.remove(index);
            }
        }
        AttachmentInventoryOperation::Reorder { att_id, to, .. } => {
            if !next.active_ids.contains(att_id) {
                return state.clone();
            }
            let Some(from) = next.ordered_ids.iter().position(|id| id == att_id) else {
                return state.clone();
            };
            let length = next.ordered_ids.len();
            let to = clamp_index(*to as i64, length.saturating_sub(1));
            if from == to {
                return state.clone();
            }
            let moved = next.ordered_ids.remove(from);
            next.ordered_ids.insert(to, moved);
        }
    }
    next
}

pub fn invert_attachment_inventory_operation(
    operation: &AttachmentInventoryOperation,
) -> AttachmentInventoryOperation {
    match operation {
        AttachmentInventoryOperation::Activate { att_id, index } => {
            AttachmentInventoryOperation::Deactivate {
                att_id: att_id.clone(),
                index: *index,
            }
        }
        AttachmentInventoryOperation::Deactivate { att_id, index } => {
            AttachmentInventoryOperation::Activate {
                att_id: att_id.clone(),
                index: *index,
            }
        }
        AttachmentInventoryOperation::Reorder { att_id, from, to } => {
            AttachmentInventoryOperation::Reorder {
                att_id: att_id.clone(),
                from: *to,
                to: *from,
            }
        }
    }
}

pub fn init_attachment_inventory(
    initial_ids: &[String],
    doc: &AttachmentDocNode,
) -> AttachmentInventoryState {
    let mut ordered_ids = Vec::new();
    for id in initial_ids {
        if !ordered_ids.contains(id) {
            ordered_ids.push(id.clone());
        }
    }
    let active_ids = ordered_ids.iter().cloned().collect();
    AttachmentInventoryState {
        ordered_ids,
        active_ids,
        ref_counts: attachment_ref_counts(doc),
        resource_revision: 0,
    }
}

pub fn apply_attachment_inventory_update(
    state: &AttachmentInventoryState,
    operations: &[AttachmentInventoryOperation],
    resource_revision_bump: bool,
    new_doc: &AttachmentDocNode,
) -> AttachmentInventoryState {
    let mut next = state.clone();
    for operation in operations {
        next = apply_attachment_inventory_operation(&next, operation);
    }
    if resource_revision_bump {
        next.resource_revision += 1;
    }
    let ref_counts = attachment_ref_counts(new_doc);
    if !equal_counts(&next.ref_counts, &ref_counts) {
        next.ref_counts = ref_counts;
    }
    next
}

pub fn removed_non_media_attachments(
    inventory: &AttachmentInventoryState,
    old_doc: &AttachmentDocNode,
    new_doc: &AttachmentDocNode,
) -> Vec<AttachmentInventoryOperation> {
    let after = attachment_ref_counts(new_doc);
    non_media_attachment_ids(old_doc)
        .into_iter()
        .filter(|att_id| inventory.active_ids.contains(att_id) && !after.contains_key(att_id))
        .filter_map(|att_id| {
            inventory
                .ordered_ids
                .iter()
                .position(|id| *id == att_id)
                .map(|index| AttachmentInventoryOperation::Deactivate { att_id, index })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::collections::{BTreeMap, BTreeSet};

    fn attachment_node(att_id: &str, kind: &str) -> AttachmentDocNode {
        AttachmentDocNode {
            node_type: "attachment".to_string(),
            attrs: json!({"attId": att_id, "name": att_id, "kind": kind}),
            children: Vec::new(),
        }
    }

    fn doc_with(nodes: Vec<AttachmentDocNode>) -> AttachmentDocNode {
        AttachmentDocNode {
            node_type: "doc".to_string(),
            attrs: json!({}),
            children: nodes,
        }
    }

    fn state(ids: &[&str]) -> AttachmentInventoryState {
        AttachmentInventoryState {
            ordered_ids: ids.iter().map(|id| id.to_string()).collect(),
            active_ids: ids.iter().map(|id| id.to_string()).collect::<BTreeSet<_>>(),
            ref_counts: BTreeMap::new(),
            resource_revision: 0,
        }
    }

    #[core::prelude::v1::test]
    fn counts_references_and_non_media_ids() {
        let doc = doc_with(vec![
            attachment_node("a", "file"),
            AttachmentDocNode {
                node_type: "paragraph".to_string(),
                attrs: json!({}),
                children: vec![attachment_node("a", "image"), attachment_node("b", "folder")],
            },
        ]);
        let counts = attachment_ref_counts(&doc);
        assert_eq!(counts.get("a"), Some(&2));
        assert_eq!(counts.get("b"), Some(&1));
        assert_eq!(init_attachment_inventory(&["a".to_string(), "a".to_string(), "c".to_string()], &doc).ordered_ids, vec!["a", "c"]);
    }

    #[core::prelude::v1::test]
    fn applies_activate_deactivate_reorder_with_clamping() {
        let initial = state(&["a", "b"]);
        let active = apply_attachment_inventory_operation(
            &initial,
            &AttachmentInventoryOperation::Activate { att_id: "c".to_string(), index: 99 },
        );
        assert_eq!(active.ordered_ids, vec!["a", "b", "c"]);
        assert!(active.active_ids.contains("c"));
        let duplicate = apply_attachment_inventory_operation(
            &active,
            &AttachmentInventoryOperation::Activate { att_id: "c".to_string(), index: 0 },
        );
        assert_eq!(duplicate.ordered_ids, vec!["a", "b", "c"]);
        let reordered = apply_attachment_inventory_operation(
            &active,
            &AttachmentInventoryOperation::Reorder { att_id: "a".to_string(), from: 0, to: 99 },
        );
        assert_eq!(reordered.ordered_ids, vec!["b", "c", "a"]);
        let removed = apply_attachment_inventory_operation(
            &reordered,
            &AttachmentInventoryOperation::Deactivate { att_id: "c".to_string(), index: 1 },
        );
        assert_eq!(removed.ordered_ids, vec!["b", "a"]);
        assert!(!removed.active_ids.contains("c"));
        let inverse = invert_attachment_inventory_operation(&AttachmentInventoryOperation::Reorder { att_id: "a".to_string(), from: 0, to: 2 });
        assert_eq!(inverse, AttachmentInventoryOperation::Reorder { att_id: "a".to_string(), from: 2, to: 0 });
    }

    #[core::prelude::v1::test]
    fn appends_deactivation_for_removed_non_media_attachments_and_updates_refcounts() {
        let old_doc = doc_with(vec![attachment_node("a", "file"), attachment_node("b", "image")]);
        let mut inventory = init_attachment_inventory(&["a".to_string(), "b".to_string()], &old_doc);
        assert_eq!(inventory.ref_counts.get("a"), Some(&1));
        let new_doc = doc_with(vec![attachment_node("b", "image")]);
        let ops = removed_non_media_attachments(&inventory, &old_doc, &new_doc);
        assert_eq!(ops, vec![AttachmentInventoryOperation::Deactivate { att_id: "a".to_string(), index: 0 }]);
        inventory = apply_attachment_inventory_update(&inventory, &ops, true, &new_doc);
        assert_eq!(inventory.ordered_ids, vec!["b"]);
        assert_eq!(inventory.resource_revision, 1);
        assert!(!inventory.ref_counts.contains_key("a"));
        assert_eq!(inventory.ref_counts.get("b"), Some(&1));
    }
}