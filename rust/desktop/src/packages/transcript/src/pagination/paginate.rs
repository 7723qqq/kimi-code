//! Port of packages/transcript/src/pagination/paginate.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::packages::transcript::src::model::ids::compare_turn_ids;
use crate::packages::transcript::src::model::item::TranscriptItem;

pub const TS_SOURCE: &str = "packages/transcript/src/pagination/paginate.ts";

#[derive(Clone, Debug, Default)]
pub struct TurnPageQuery {
    pub before_turn: Option<String>,
    pub after_turn: Option<String>,
    pub page_size: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TurnPage {
    pub items: Vec<TranscriptItem>,
    pub has_more: bool,
}

#[derive(Clone, Debug)]
struct Segment {
    items: Vec<TranscriptItem>,
    turn_id: Option<String>,
}

fn split_segments(items: &[TranscriptItem]) -> Vec<Segment> {
    let mut segments: Vec<Segment> = Vec::new();
    let mut current: Vec<TranscriptItem> = Vec::new();
    let mut current_turn: Option<String> = None;
    let flush = |segments: &mut Vec<Segment>, current: &mut Vec<TranscriptItem>, current_turn: &mut Option<String>| {
        if !current.is_empty() {
            segments.push(Segment {
                items: std::mem::take(current),
                turn_id: current_turn.take(),
            });
        }
    };
    for item in items {
        match item {
            TranscriptItem::Turn(turn) => {
                flush(&mut segments, &mut current, &mut current_turn);
                current = vec![item.clone()];
                current_turn = Some(turn.turn_id.clone());
            }
            _ => current.push(item.clone()),
        }
    }
    flush(&mut segments, &mut current, &mut current_turn);
    segments
}

fn flatten(segments: &[Segment]) -> Vec<TranscriptItem> {
    segments.iter().flat_map(|s| s.items.iter().cloned()).collect()
}

fn page(segments: Vec<Segment>, page_size: usize, newer: bool) -> TurnPage {
    let head = if segments.first().map(|s| s.turn_id.is_none()).unwrap_or(false) {
        Some(segments[0].clone())
    } else {
        None
    };
    let turn_segments: Vec<Segment> = if head.is_some() {
        segments[1..].to_vec()
    } else {
        segments
    };
    if !newer {
        let len = turn_segments.len();
        let start = len.saturating_sub(page_size);
        let selected: Vec<Segment> = turn_segments[start..].to_vec();
        let reaches_first_turn = selected.len() == turn_segments.len();
        let has_more = turn_segments.len() > selected.len() && !selected.is_empty();
        let mut combined: Vec<Segment> = Vec::new();
        if reaches_first_turn {
            if let Some(h) = head {
                combined.push(h);
            }
        }
        combined.extend(selected);
        TurnPage {
            items: flatten(&combined),
            has_more,
        }
    } else {
        let selected: Vec<Segment> = turn_segments.iter().take(page_size).cloned().collect();
        let has_more = turn_segments.len() > selected.len() && !selected.is_empty();
        TurnPage {
            items: flatten(&selected),
            has_more,
        }
    }
}

pub fn paginate_turns(items: &[TranscriptItem], query: &TurnPageQuery) -> TurnPage {
    let page_size = query.page_size.max(1);
    let segments = split_segments(items);
    if segments.is_empty() {
        return TurnPage {
            items: Vec::new(),
            has_more: false,
        };
    }
    if let Some(after) = &query.after_turn {
        let filtered: Vec<Segment> = segments
            .into_iter()
            .filter(|seg| match &seg.turn_id {
                Some(id) => compare_turn_ids(id, after) > 0,
                None => false,
            })
            .collect();
        return page(filtered, page_size, true);
    }
    if let Some(before) = &query.before_turn {
        let filtered: Vec<Segment> = segments
            .into_iter()
            .filter(|seg| match &seg.turn_id {
                Some(id) => compare_turn_ids(id, before) < 0,
                None => true,
            })
            .collect();
        return page(filtered, page_size, false);
    }
    page(segments, page_size, false)
}

#[cfg(test)]
mod tests {
    use crate::packages::transcript::src::model::item::TranscriptItem;
    use super::{TS_SOURCE, TurnPageQuery, TurnPage, paginate_turns};
    use crate::packages::transcript::src::model::item::TranscriptMarker;

    fn turn(id: &str, ordinal: f64) -> TranscriptItem {
        use crate::packages::transcript::src::model::turn::*;
        TranscriptItem::Turn(TranscriptTurn {
            kind: "turn",
            turn_id: id.into(),
            trigger_prompt_id: None,
            ordinal,
            state: TurnState::Completed,
            origin: TurnOrigin::User { payload: None },
            prompt: None,
            attachment_ids: None,
            steps: vec![],
            started_at: None,
            ended_at: None,
            usage: None,
            duration_ms: None,
            error: None,
            wedged: None,
        })
    }

    fn marker(id: &str) -> TranscriptItem {
        TranscriptItem::Marker(TranscriptMarker {
            kind: "marker",
            marker_id: id.into(),
            marker: "undo".into(),
            payload: None,
            at: None,
        })
    }

    #[core::prelude::v1::test]
    fn paginates_older_and_newer() {
        let items = vec![marker("m0"), turn("t1", 1.0), turn("t2", 2.0), turn("t3", 3.0)];
        let page = paginate_turns(
            &items,
            &TurnPageQuery { before_turn: None, after_turn: None, page_size: 2 },
        );
        assert_eq!(page.items.len(), 2);
        assert!(page.has_more);

        let page = paginate_turns(
            &items,
            &TurnPageQuery { before_turn: Some("t3".into()), after_turn: None, page_size: 1 },
        );
        assert_eq!(page.items.len(), 1); // t2 only
        assert!(page.has_more);

        let page = paginate_turns(
            &items,
            &TurnPageQuery { before_turn: None, after_turn: Some("t1".into()), page_size: 1 },
        );
        assert_eq!(page.items.len(), 1);
        assert!(page.has_more);
    }
}