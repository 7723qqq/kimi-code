//! Pure state-machine portion of packages/app-composer/src/features/attachment/inventory.ts.
//! ProseMirror step/plugin plumbing is represented by serializable operations and doc trees.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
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
    pub text: String,
}

impl AttachmentDocNode {
    pub fn node_size(&self) -> usize {
        match self.node_type.as_str() {
            "text" => self.text.encode_utf16().count(),
            "doc" => self.children.iter().map(Self::node_size).sum(),
            "paragraph" => 2 + self.children.iter().map(Self::node_size).sum::<usize>(),
            _ if self.children.is_empty() => 1,
            _ => 2 + self.children.iter().map(Self::node_size).sum::<usize>(),
        }
    }

    pub fn from_document(doc: &crate::packages::app_composer::src::model::positionMapping::PmDoc) -> Self {
        use crate::packages::app_composer::src::model::positionMapping::PmInline;
        Self { node_type: "doc".into(), attrs: Value::Null, text: String::new(), children: doc.paragraphs.iter().map(|paragraph| {
            Self { node_type: "paragraph".into(), attrs: Value::Null, text: String::new(), children: paragraph.children.iter().map(|child| {
                let (node_type, attrs, text) = match child {
                    PmInline::Text(text) => ("text", Value::Null, text.clone()),
                    PmInline::Attachment { att_id, name, kind, comment } => ("attachment", serde_json::json!({
                        "attId": att_id, "name": name, "kind": kind, "comment": comment,
                    }), String::new()),
                    _ => ("atom", Value::Null, String::new()),
                };
                Self { node_type: node_type.into(), attrs, children: Vec::new(), text }
            }).collect() }
        }).collect() }
    }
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
            text: String::new(),
        }
    }

    fn doc_with(nodes: Vec<AttachmentDocNode>) -> AttachmentDocNode {
        AttachmentDocNode {
            node_type: "doc".to_string(),
            attrs: json!({}),
            children: nodes,
            text: String::new(),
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
                text: String::new(),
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
    fn inventory_steps_round_trip_and_invert_without_changing_document() {
        let doc = doc_with(vec![attachment_node("a", "file")]);
        for operation in [AttachmentInventoryOperation::Activate { att_id: "a".into(), index: 2 },
            AttachmentInventoryOperation::Deactivate { att_id: "a".into(), index: 2 },
            AttachmentInventoryOperation::Reorder { att_id: "a".into(), from: 2, to: 0 }] {
            let step = AttachmentInventoryStep { operation };
            assert_eq!(AttachmentInventoryStep::from_json(&step.to_json()).unwrap(), step);
            assert_eq!(step.invert().invert(), step);
            assert_eq!(step.map(), step);
            assert_eq!(step.apply(&doc), doc);
        }
        assert!(AttachmentInventoryStep::from_json(&serde_json::json!({ "stepType": ATTACHMENT_INVENTORY_STEP_ID })).is_err());
    }

    #[core::prelude::v1::test]
    fn inventory_plugin_releases_non_media_after_last_reference() {
        let old = doc_with(vec![attachment_node("file", "file"), attachment_node("file", "file"), attachment_node("image", "image")]);
        let partial = doc_with(vec![attachment_node("file", "file")]);
        let empty = doc_with(Vec::new());
        let mut plugin = create_attachment_inventory_plugin(&["file".into(), "image".into()], &old);
        assert!(plugin.append_transaction(&old, &partial).is_empty());
        plugin.apply(&[], false, &partial);
        assert_eq!(plugin.state.ref_counts.get("file"), Some(&1));
        assert!(plugin.state.active_ids.contains("image"));
        let steps = plugin.append_transaction(&partial, &empty);
        assert_eq!(steps, vec![AttachmentInventoryStep { operation: AttachmentInventoryOperation::Deactivate { att_id: "file".into(), index: 0 } }]);
        plugin.apply(&steps, false, &empty);
        assert_eq!(plugin.state.ordered_ids, vec!["image"]);
        assert!(plugin.state.ref_counts.is_empty());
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

pub const ATTACHMENT_INVENTORY_STEP_ID: &str = "composerAttachmentInventory";

pub fn is_attachment_inventory_step(step_type: &str) -> bool {
    step_type == ATTACHMENT_INVENTORY_STEP_ID
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AttachmentInventoryStep {
    pub operation: AttachmentInventoryOperation,
}

impl AttachmentInventoryStep {
    pub fn apply(&self, doc: &AttachmentDocNode) -> AttachmentDocNode { doc.clone() }
    pub fn invert(&self) -> Self { Self { operation: invert_attachment_inventory_operation(&self.operation) } }
    pub fn map(&self) -> Self { self.clone() }
    pub fn to_json(&self) -> Value {
        use AttachmentInventoryOperation::*;
        let operation = match &self.operation {
            Activate { att_id, index } => serde_json::json!({ "type": "activate", "attId": att_id, "index": index }),
            Deactivate { att_id, index } => serde_json::json!({ "type": "deactivate", "attId": att_id, "index": index }),
            Reorder { att_id, from, to } => serde_json::json!({ "type": "reorder", "attId": att_id, "from": from, "to": to }),
        };
        serde_json::json!({ "stepType": ATTACHMENT_INVENTORY_STEP_ID, "operation": operation })
    }
    pub fn from_json(value: &Value) -> Result<Self, String> {
        let invalid = || "Invalid attachment inventory step".to_string();
        let value = value.get("operation").ok_or_else(invalid)?;
        let id = value.get("attId").and_then(Value::as_str).ok_or_else(invalid)?.to_string();
        let number = |key: &str| value.get(key).and_then(Value::as_u64).and_then(|number| usize::try_from(number).ok()).ok_or_else(invalid);
        let operation = match value.get("type").and_then(Value::as_str) {
            Some("activate") => AttachmentInventoryOperation::Activate { att_id: id, index: number("index")? },
            Some("deactivate") => AttachmentInventoryOperation::Deactivate { att_id: id, index: number("index")? },
            Some("reorder") => AttachmentInventoryOperation::Reorder { att_id: id, from: number("from")?, to: number("to")? },
            _ => return Err(invalid()),
        };
        Ok(Self { operation })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AttachmentInventoryPlugin {
    pub state: AttachmentInventoryState,
}

impl AttachmentInventoryPlugin {
    pub fn apply(&mut self, steps: &[AttachmentInventoryStep], resource_revision: bool, doc: &AttachmentDocNode) {
        let operations: Vec<_> = steps.iter().map(|step| step.operation.clone()).collect();
        self.state = apply_attachment_inventory_update(&self.state, &operations, resource_revision, doc);
    }

    pub fn append_transaction(&self, old_doc: &AttachmentDocNode, new_doc: &AttachmentDocNode) -> Vec<AttachmentInventoryStep> {
        if old_doc == new_doc { return Vec::new(); }
        removed_non_media_attachments(&self.state, old_doc, new_doc).into_iter().map(|operation| AttachmentInventoryStep { operation }).collect()
    }
}

pub fn create_attachment_inventory_plugin(
    initial_ids: &[String],
    doc: &AttachmentDocNode,
) -> AttachmentInventoryPlugin {
    AttachmentInventoryPlugin { state: init_attachment_inventory(initial_ids, doc) }
}

pub fn attachment_inventory(state: &AttachmentInventoryState) -> &AttachmentInventoryState {
    state
}

pub fn activate_attachment_step(
    state: &AttachmentInventoryState,
    att_id: &str,
    index: Option<usize>,
) -> AttachmentInventoryOperation {
    let insertion_index = index.unwrap_or(state.ordered_ids.len());
    AttachmentInventoryOperation::Activate {
        att_id: att_id.to_string(),
        index: insertion_index,
    }
}

pub fn deactivate_attachment_step(
    state: &AttachmentInventoryState,
    att_id: &str,
) -> Option<AttachmentInventoryOperation> {
    let index = state.ordered_ids.iter().position(|id| id == att_id)?;
    Some(AttachmentInventoryOperation::Deactivate {
        att_id: att_id.to_string(),
        index,
    })
}

pub fn reorder_attachment_step(
    state: &AttachmentInventoryState,
    att_id: &str,
    to: usize,
) -> Option<AttachmentInventoryOperation> {
    let from = state.ordered_ids.iter().position(|id| id == att_id)?;
    let dest = clamp_index(to as i64, state.ordered_ids.len().saturating_sub(1));
    if from == dest {
        return None;
    }
    Some(AttachmentInventoryOperation::Reorder {
        att_id: att_id.to_string(),
        from,
        to: dest,
    })
}

pub fn attachment_reference_positions(doc: &AttachmentDocNode, att_id: &str) -> Vec<usize> {
    let mut positions = Vec::new();
    fn walk(node: &AttachmentDocNode, target: &str, position: usize, out: &mut Vec<usize>) {
        if node.node_type == "attachment" {
            if node.attrs.get("attId").and_then(Value::as_str) == Some(target) { out.push(position); }
            return;
        }
        let mut cursor = position + usize::from(node.node_type != "doc");
        for child in &node.children {
            walk(child, target, cursor, out);
            cursor += child.node_size();
        }
    }
    walk(doc, att_id, 0, &mut positions);
    positions
}

pub fn deactivate_attachment_transaction(
    state: &mut AttachmentInventoryState,
    att_id: &str,
) -> Option<AttachmentInventoryOperation> {
    let step = deactivate_attachment_step(state, att_id)?;
    *state = apply_attachment_inventory_operation(state, &step);
    Some(step)
}

pub fn remove_attachment_references_transaction(
    doc: &mut AttachmentDocNode,
    att_id: &str,
) -> usize {
    fn strip(node: &mut AttachmentDocNode, target: &str) -> usize {
        let mut removed = 0usize;
        let mut kept = Vec::with_capacity(node.children.len());
        for mut child in std::mem::take(&mut node.children) {
            if child.node_type == "attachment"
                && child.attrs.get("attId").and_then(Value::as_str) == Some(target)
            {
                removed += 1;
            } else {
                removed += strip(&mut child, target);
                kept.push(child);
            }
        }
        node.children = kept;
        removed
    }
    strip(doc, att_id)
}

pub fn insert_attachments_transaction(
    state: &mut AttachmentInventoryState,
    att_ids: &[String],
) -> Vec<AttachmentInventoryOperation> {
    let mut ops = Vec::new();
    for att_id in att_ids {
        if state.active_ids.contains(att_id) {
            continue;
        }
        let step = activate_attachment_step(state, att_id, None);
        *state = apply_attachment_inventory_operation(state, &step);
        ops.push(step);
    }
    ops
}