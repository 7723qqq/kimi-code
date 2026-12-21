//! Port of packages/transcript/src/model/item.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use super::ids::{MarkerId, TaskId, TaskRefId};
use super::turn::TranscriptTurn;
use crate::prelude::Value;

pub const TS_SOURCE: &str = "packages/transcript/src/model/item.ts";

pub type MarkerKey = String;

pub const KNOWN_MARKERS: &[&str] = &[
    "compaction",
    "undo",
    "clear",
    "goal",
    "plan.enter",
    "plan.exit",
    "plan.revision",
    "swarm.enter",
    "swarm.exit",
    "hello-world.enter",
    "hello-world.exit",
    "hello-world.stage",
    "skill",
    "cron.fired",
    "notice",
    "hook",
];

#[derive(Clone, Debug, PartialEq)]
pub struct TranscriptMarker {
    pub kind: &'static str,
    pub marker_id: MarkerId,
    pub marker: MarkerKey,
    pub payload: Option<Value>,
    pub at: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TranscriptTaskRef {
    pub kind: &'static str,
    pub ref_id: TaskRefId,
    pub task_id: TaskId,
    pub at: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum TranscriptItem {
    Turn(TranscriptTurn),
    Marker(TranscriptMarker),
    TaskRef(TranscriptTaskRef),
}

pub fn item_id(item: &TranscriptItem) -> String {
    match item {
        TranscriptItem::Turn(turn) => turn.turn_id.clone(),
        TranscriptItem::Marker(marker) => marker.marker_id.clone(),
        TranscriptItem::TaskRef(task_ref) => task_ref.ref_id.clone(),
    }
}

pub fn item_kind(item: &TranscriptItem) -> &'static str {
    match item {
        TranscriptItem::Turn(_) => "turn",
        TranscriptItem::Marker(_) => "marker",
        TranscriptItem::TaskRef(_) => "taskref",
    }
}

#[cfg(test)]
mod tests {
    use super::{TS_SOURCE, MarkerKey, KNOWN_MARKERS, TranscriptMarker, TranscriptTaskRef, TranscriptItem, item_id, item_kind};

    #[core::prelude::v1::test]
    fn item_id_uses_kind_specific_field() {
        let marker = TranscriptMarker {
            kind: "marker",
            marker_id: "m1".into(),
            marker: "undo".into(),
            payload: None,
            at: None,
        };
        assert_eq!(item_id(&TranscriptItem::Marker(marker)), "m1");
        let taskref = TranscriptTaskRef {
            kind: "taskref",
            ref_id: "r1".into(),
            task_id: "task1".into(),
            at: None,
        };
        assert_eq!(item_id(&TranscriptItem::TaskRef(taskref)), "r1");
    }

    #[core::prelude::v1::test]
    fn known_markers_contains_expected_entries() {
        assert!(KNOWN_MARKERS.contains(&"compaction"));
        assert!(KNOWN_MARKERS.contains(&"hello-world.stage"));
        assert_eq!(KNOWN_MARKERS.len(), 16);
    }
}