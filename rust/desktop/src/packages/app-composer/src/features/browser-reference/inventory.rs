//! Port of `packages/app-composer/src/features/browser-reference/inventory.ts`.
//!
//! The TS module defines ProseMirror steps and a plugin. Rust keeps the pure
//! inventory logic: active reference ids from a document, step application,
//! pruning of references/captures that left the document, and the update
//! transaction guards.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use std::collections::{HashMap, HashSet};

use crate::packages::app_composer::src::model::positionMapping::PmDoc;
use crate::packages::app_core::src::browserReference::{BrowserCapture, BrowserReference};

pub const TS_SOURCE: &str = "packages/app-composer/src/features/browser-reference/inventory.ts";
pub const TS_LINES: usize = 236;

pub const TS_FUNCTIONS: &[&str] = &[
    "activeBrowserReferenceIds",
    "browserReferenceInventory",
    "createBrowserReferencePlugin",
    "insertBrowserReferenceTransaction",
    "updateBrowserReferenceTransaction",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("BrowserReferenceInventory", "interface"),
    ("BrowserReferenceInitialState", "interface"),
    ("activeBrowserReferenceIds", "function"),
    ("browserReferenceInventory", "function"),
    ("createBrowserReferencePlugin", "function"),
    ("insertBrowserReferenceTransaction", "function"),
    ("updateBrowserReferenceTransaction", "function"),
];

pub const STEP_ID: &str = "composerBrowserReference";
pub const CAPTURE_STEP_ID: &str = "composerBrowserCapture";
pub const MAX_REFERENCE_COMMENT: usize = 10_000;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserReferenceInventory {
    pub references: HashMap<String, BrowserReference>,
    pub captures: HashMap<String, BrowserCapture>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserReferenceInitialState {
    pub browserReferences: Vec<BrowserReference>,
    pub browserCaptures: Vec<BrowserCapture>,
}

impl BrowserReferenceInventory {
    /// TS plugin `state.init`.
    pub fn from_initial(initial: &BrowserReferenceInitialState) -> Self {
        Self {
            references: initial.browserReferences.iter().map(|reference| (reference.id.clone(), reference.clone())).collect(),
            captures: initial.browserCaptures.iter().map(|capture| (capture.id.clone(), capture.clone())).collect(),
        }
    }
}

/// One applied reference/capture step: set `after` or delete `before`.
#[derive(Clone, Debug, PartialEq)]
pub enum InventoryStep {
    Reference { before: Option<BrowserReference>, after: Option<BrowserReference> },
    Capture { before: Option<BrowserCapture>, after: Option<BrowserCapture> },
}

impl InventoryStep {
    /// TS `BrowserReferenceStep.fromJSON` / `BrowserCaptureStep.fromJSON`
    /// validation: exactly one side, or both with the same id.
    pub fn is_valid(&self) -> bool {
        match self {
            Self::Reference { before, after } => sides_valid(before.as_ref().map(|v| v.id.as_str()), after.as_ref().map(|v| v.id.as_str())),
            Self::Capture { before, after } => sides_valid(before.as_ref().map(|v| v.id.as_str()), after.as_ref().map(|v| v.id.as_str())),
        }
    }
}

fn sides_valid(before: Option<&str>, after: Option<&str>) -> bool {
    match (before, after) {
        (None, None) => false,
        (Some(b), Some(a)) => b == a,
        _ => true,
    }
}

/// TS plugin `state.apply` for the step list (meta captures handled by caller).
pub fn apply_steps(inventory: &BrowserReferenceInventory, steps: &[InventoryStep]) -> BrowserReferenceInventory {
    let mut references = inventory.references.clone();
    let mut captures = inventory.captures.clone();
    for step in steps {
        match step {
            InventoryStep::Reference { before, after } => {
                if let Some(after) = after {
                    references.insert(after.id.clone(), after.clone());
                } else if let Some(before) = before {
                    references.remove(&before.id);
                }
            }
            InventoryStep::Capture { before, after } => {
                if let Some(after) = after {
                    captures.insert(after.id.clone(), after.clone());
                } else if let Some(before) = before {
                    captures.remove(&before.id);
                }
            }
        }
    }
    BrowserReferenceInventory { references, captures }
}

/// Meta-added captures are only inserted when absent.
pub fn add_meta_captures(inventory: &BrowserReferenceInventory, captures: &[BrowserCapture]) -> BrowserReferenceInventory {
    let mut next = inventory.clone();
    for capture in captures {
        next.captures.entry(capture.id.clone()).or_insert_with(|| capture.clone());
    }
    next
}

/// `activeBrowserReferenceIds`: every `browser_reference` refId in the document.
pub fn active_browser_reference_ids(doc: &PmDoc) -> HashSet<String> {
    let mut ids = HashSet::new();
    for paragraph in &doc.paragraphs {
        for child in &paragraph.children {
            if let crate::packages::app_composer::src::model::positionMapping::PmInline::BrowserReference { ref_id, .. } = child {
                ids.insert(ref_id.clone());
            }
        }
    }
    ids
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PrunePlan {
    pub remove_references: Vec<BrowserReference>,
    pub remove_captures: Vec<BrowserCapture>,
    pub kept_references: HashMap<String, BrowserReference>,
}

/// TS `appendTransaction` pruning: references not in the document are removed,
/// then captures no kept reference points at.
pub fn plan_prune(inventory: &BrowserReferenceInventory, active: &HashSet<String>) -> PrunePlan {
    let mut plan = PrunePlan::default();
    for (id, reference) in &inventory.references {
        if active.contains(id) {
            plan.kept_references.insert(id.clone(), reference.clone());
        } else {
            plan.remove_references.push(reference.clone());
        }
    }
    let kept_capture_ids: HashSet<&str> = plan.kept_references.values().map(|reference| reference.captureId.as_str()).collect();
    for (id, capture) in &inventory.captures {
        if !kept_capture_ids.contains(id.as_str()) {
            plan.remove_captures.push(capture.clone());
        }
    }
    plan
}

/// Wanted screenshot attachment ids for active references (region captures
/// always want theirs; others only when the reference does not opt out).
pub fn wanted_screenshot_attachments(
    inventory: &BrowserReferenceInventory,
    active: &HashSet<String>,
) -> HashSet<String> {
    let mut wanted = HashSet::new();
    for id in active {
        let Some(reference) = inventory.references.get(id) else {
            continue;
        };
        let Some(capture) = inventory.captures.get(&reference.captureId) else {
            continue;
        };
        if !capture.screenshot.is_object() {
            continue;
        }
        let is_region = capture.target.get("kind").and_then(serde_json::Value::as_str) == Some("region");
        if is_region || reference.includeScreenshot {
            if let Some(att) = capture.screenshot.get("attachmentId").and_then(serde_json::Value::as_str) {
                wanted.insert(att.to_string());
            }
        }
    }
    wanted
}

/// `insertBrowserReferenceTransaction` identity guards (before touching state).
pub fn validate_insert(
    inventory: &BrowserReferenceInventory,
    capture: &BrowserCapture,
    reference: &BrowserReference,
) -> Result<(), &'static str> {
    if reference.captureId != capture.id || inventory.references.contains_key(&reference.id) {
        return Err("Invalid browser reference identity");
    }
    if let Some(existing) = inventory.captures.get(&capture.id) {
        if existing.to_json() != capture.to_json() {
            return Err("Browser capture is immutable");
        }
    }
    Ok(())
}

/// `updateBrowserReferenceTransaction`: returns the next reference, or None
/// when the reference is missing/inactive or nothing changed.
pub fn plan_update(
    inventory: &BrowserReferenceInventory,
    doc: &PmDoc,
    id: &str,
    comment: &str,
    include_screenshot: Option<bool>,
) -> Result<Option<BrowserReference>, &'static str> {
    let Some(before) = inventory.references.get(id) else {
        return Ok(None);
    };
    if !active_browser_reference_ids(doc).contains(id) {
        return Ok(None);
    }
    let is_region = inventory
        .captures
        .get(&before.captureId)
        .map(|capture| capture.target.get("kind").and_then(serde_json::Value::as_str) == Some("region"))
        .unwrap_or(false);
    let include = if is_region { true } else { include_screenshot.unwrap_or(before.includeScreenshot) };
    if before.comment == comment && before.includeScreenshot == include {
        return Ok(None);
    }
    if comment.encode_utf16().count() > MAX_REFERENCE_COMMENT {
        return Err("Browser reference comment is too long");
    }
    let mut next = before.clone();
    next.comment = comment.to_string();
    next.includeScreenshot = include;
    Ok(Some(next))
}

pub fn is_reference_step(step: &InventoryStep) -> bool {
    matches!(step, InventoryStep::Reference { .. })
}

pub fn is_capture_step(step: &InventoryStep) -> bool {
    matches!(step, InventoryStep::Capture { .. })
}

pub fn browser_reference_inventory(inventory: &BrowserReferenceInventory) -> &BrowserReferenceInventory {
    inventory
}

pub fn create_browser_reference_plugin(initial: &BrowserReferenceInitialState) -> BrowserReferenceInventory {
    BrowserReferenceInventory::from_initial(initial)
}

pub fn insert_browser_reference_transaction(
    inventory: &mut BrowserReferenceInventory,
    capture: BrowserCapture,
    reference: BrowserReference,
) -> Result<bool, &'static str> {
    validate_insert(inventory, &capture, &reference)?;
    inventory.references.insert(reference.id.clone(), reference);
    let added = if inventory.captures.contains_key(&capture.id) {
        false
    } else {
        inventory.captures.insert(capture.id.clone(), capture);
        true
    };
    Ok(added)
}

pub fn update_browser_reference_transaction(
    inventory: &mut BrowserReferenceInventory,
    doc: &PmDoc,
    id: &str,
    comment: &str,
    include_screenshot: Option<bool>,
) -> Result<Option<BrowserReference>, &'static str> {
    let next = plan_update(inventory, doc, id, comment, include_screenshot)?;
    if let Some(ref updated) = next {
        inventory.references.insert(updated.id.clone(), updated.clone());
    }
    Ok(next)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::app_composer::src::model::positionMapping::{PmInline, PmParagraph};
    use serde_json::json;

    fn reference(id: &str, capture_id: &str) -> BrowserReference {
        BrowserReference { id: id.into(), captureId: capture_id.into(), comment: String::new(), includeScreenshot: true }
    }

    fn capture(id: &str, kind: &str) -> BrowserCapture {
        BrowserCapture {
            id: id.into(),
            target: json!({ "kind": kind, "bounds": { "x": 0, "y": 0, "width": 1, "height": 1 } }),
            screenshot: json!({ "attachmentId": format!("att-{id}") }),
            ..Default::default()
        }
    }

    fn doc_with(ref_ids: &[&str]) -> PmDoc {
        PmDoc::from_paragraphs(vec![PmParagraph {
            children: ref_ids
                .iter()
                .map(|id| PmInline::BrowserReference { label: id.to_string(), ref_id: id.to_string() })
                .collect(),
        }])
    }

    #[core::prelude::v1::test]
    fn applies_steps_and_meta_captures() {
        let inventory = BrowserReferenceInventory::default();
        let r1 = reference("r1", "c1");
        let applied = apply_steps(
            &inventory,
            &[InventoryStep::Reference { before: None, after: Some(r1.clone()) }],
        );
        assert!(applied.references.contains_key("r1"));
        let removed = apply_steps(&applied, &[InventoryStep::Reference { before: Some(r1), after: None }]);
        assert!(removed.references.is_empty());

        let with_meta = add_meta_captures(&inventory, &[capture("c1", "element")]);
        assert!(with_meta.captures.contains_key("c1"));
        // Already present: not replaced.
        let kept = add_meta_captures(&with_meta, &[capture("c1", "region")]);
        assert_eq!(kept.captures["c1"].target["kind"], json!("element"));

        assert!(!InventoryStep::Reference { before: None, after: None }.is_valid());
        assert!(InventoryStep::Reference { before: Some(reference("a", "c")), after: Some(reference("a", "c")) }.is_valid());
        assert!(!InventoryStep::Capture { before: Some(capture("a", "region")), after: Some(capture("b", "region")) }.is_valid());
    }

    #[core::prelude::v1::test]
    fn prunes_inactive_references_then_orphan_captures() {
        let inventory = BrowserReferenceInventory {
            references: HashMap::from([("r1".to_string(), reference("r1", "c1")), ("r2".to_string(), reference("r2", "c2"))]),
            captures: HashMap::from([("c1".to_string(), capture("c1", "element")), ("c2".to_string(), capture("c2", "element"))]),
        };
        let active: HashSet<String> = ["r1".to_string()].into_iter().collect();
        let plan = plan_prune(&inventory, &active);
        assert_eq!(plan.remove_references.len(), 1);
        assert_eq!(plan.remove_references[0].id, "r2");
        assert_eq!(plan.remove_captures.len(), 1);
        assert_eq!(plan.remove_captures[0].id, "c2");
        assert_eq!(plan.kept_references.len(), 1);
    }

    #[core::prelude::v1::test]
    fn collects_wanted_screenshots_respecting_include_flag() {
        let mut inventory = BrowserReferenceInventory {
            references: HashMap::from([("r1".to_string(), reference("r1", "c1")), ("r2".to_string(), reference("r2", "c2"))]),
            captures: HashMap::from([("c1".to_string(), capture("c1", "region")), ("c2".to_string(), capture("c2", "element"))]),
        };
        let active: HashSet<String> = ["r1".to_string(), "r2".to_string()].into_iter().collect();
        let wanted = wanted_screenshot_attachments(&inventory, &active);
        assert!(wanted.contains("att-c1"));
        assert!(wanted.contains("att-c2"));
        inventory.references.get_mut("r2").unwrap().includeScreenshot = false;
        let wanted = wanted_screenshot_attachments(&inventory, &active);
        assert!(wanted.contains("att-c1"));
        assert!(!wanted.contains("att-c2"));
        // A region capture always wants its screenshot.
        inventory.captures.get_mut("c2").unwrap().target = json!({ "kind": "region", "bounds": { "x": 0, "y": 0, "width": 1, "height": 1 } });
        assert!(wanted_screenshot_attachments(&inventory, &active).contains("att-c2"));
    }

    #[core::prelude::v1::test]
    fn guards_insert_and_update() {
        let mut inventory = BrowserReferenceInventory::default();
        let c1 = capture("c1", "element");
        let r1 = reference("r1", "c1");
        assert_eq!(validate_insert(&inventory, &c1, &r1), Ok(()));
        assert_eq!(validate_insert(&inventory, &c1, &reference("r1", "other")), Err("Invalid browser reference identity"));
        inventory.references.insert("r1".to_string(), r1.clone());
        assert_eq!(validate_insert(&inventory, &c1, &r1), Err("Invalid browser reference identity"));
        let mut with_capture = BrowserReferenceInventory::default();
        with_capture.captures.insert("c1".to_string(), capture("c1", "region"));
        assert_eq!(validate_insert(&with_capture, &c1, &reference("r9", "c1")), Err("Browser capture is immutable"));

        let doc = doc_with(&["r1"]);
        assert_eq!(plan_update(&inventory, &doc, "missing", "x", None), Ok(None));
        assert_eq!(plan_update(&inventory, &doc_with(&[]), "r1", "x", None), Ok(None));
        assert_eq!(plan_update(&inventory, &doc, "r1", "", None), Ok(None));
        let updated = plan_update(&inventory, &doc, "r1", "why", Some(false)).unwrap().unwrap();
        assert_eq!(updated.comment, "why");
        assert!(!updated.includeScreenshot);
        let long = "x".repeat(MAX_REFERENCE_COMMENT + 1);
        assert_eq!(plan_update(&inventory, &doc, "r1", &long, None), Err("Browser reference comment is too long"));

        let mut region = BrowserReferenceInventory::default();
        region.references.insert("r1".to_string(), r1);
        region.captures.insert("c1".to_string(), capture("c1", "region"));
        let forced = plan_update(&region, &doc, "r1", "c", Some(false)).unwrap().unwrap();
        assert!(forced.includeScreenshot, "region captures always include the screenshot");
    }
}
