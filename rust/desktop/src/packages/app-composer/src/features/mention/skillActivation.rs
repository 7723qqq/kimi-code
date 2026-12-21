//! Port of `packages/app-composer/src/features/mention/skillActivation.ts`.
#![allow(
    dead_code,
    unused_imports,
    unused_variables,
    non_snake_case,
    non_upper_case_globals
)]

use crate::prelude::*;

use crate::packages::app_composer::src::model::inlineLinks::{
    parse_mention_links, MentionLinkMatch,
};
use crate::packages::app_composer::src::model::positionMapping::serialize_mention;
use crate::packages::app_composer::src::model::snapshot::ComposerDocumentSnapshot;
use crate::packages::app_core::src::lib::slash_commands::{
    parse_slash, skill_identity, skill_ref_matches, SkillRef,
};

pub const TS_SOURCE: &str = "packages/app-composer/src/features/mention/skillActivation.ts";
pub const TS_LINES: usize = 235;

pub const TS_FUNCTIONS: &[&str] = &[
    "skillActivationHasPill",
    "skillActivationEditText",
    "canUndoSkillActivation",
    "skillActivationsEditText",
    "skillSnapshotWithVariantPaths",
    "canUndoSkillActivations",
    "skillActivationsBubbleText",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("SkillActivationRef", "interface"),
    ("skillActivationHasPill", "function"),
    ("skillActivationEditText", "function"),
    ("canUndoSkillActivation", "function"),
    ("skillActivationsEditText", "function"),
    ("skillSnapshotWithVariantPaths", "function"),
    ("canUndoSkillActivations", "function"),
    ("skillActivationsBubbleText", "function"),
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SkillActivationRef {
    pub name: String,
    pub path: String,
    pub args: String,
}

impl SkillActivationRef {
    pub fn new(name: &str, path: &str, args: &str) -> Self {
        Self {
            name: name.to_string(),
            path: path.to_string(),
            args: args.to_string(),
        }
    }

    pub fn path_ref(&self) -> SkillRef {
        SkillRef {
            name: self.name.clone(),
            path: if self.path.is_empty() {
                None
            } else {
                Some(self.path.clone())
            },
        }
    }
}

fn skill_ref_from_attrs(attrs: &Value) -> SkillRef {
    SkillRef {
        name: attrs
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        path: attrs
            .get("path")
            .and_then(Value::as_str)
            .filter(|path| !path.is_empty())
            .map(str::to_string),
    }
}

fn normalize_skill_ref(reference: &SkillRef) -> SkillRef {
    SkillRef {
        name: reference.name.clone(),
        path: reference
            .path
            .clone()
            .filter(|path| !path.is_empty()),
    }
}

fn skill_activation_identity(act: &SkillActivationRef) -> String {
    skill_identity(&act.path_ref())
}

fn skill_activation_matches(act: &SkillActivationRef, reference: &SkillRef) -> bool {
    skill_ref_matches(&act.path_ref(), &normalize_skill_ref(reference))
}

fn skill_activation_pill(act: &SkillActivationRef) -> Option<MentionLinkMatch> {
    let skills: Vec<MentionLinkMatch> = parse_mention_links(&act.args)
        .into_iter()
        .filter(|matched| matched.attrs.get("kind").and_then(Value::as_str) == Some("skill"))
        .collect();
    if skills.len() != 1 {
        return None;
    }
    let candidate = skills.into_iter().next()?;
    let reference = skill_ref_from_attrs(&candidate.attrs);
    skill_activation_matches(act, &reference).then_some(candidate)
}

pub fn skill_activation_has_pill(act: &SkillActivationRef) -> bool {
    skill_activation_pill(act).is_some()
}

pub fn skill_activation_edit_text(
    act: &SkillActivationRef,
    revive_pill: bool,
    default_path: Option<&str>,
) -> Option<String> {
    if let Some(pill) = skill_activation_pill(act) {
        if !revive_pill {
            return None;
        }
        if act.path.is_empty() || Some(act.path.as_str()) == default_path {
            return Some(act.args.clone());
        }
        let linked = serialize_mention("skill", &act.name, &act.path, None);
        return Some(format!(
            "{}{}{}",
            &act.args[..pill.start],
            linked,
            &act.args[pill.end..]
        ));
    }
    if act.name.contains(' ') || (!act.path.is_empty() && Some(act.path.as_str()) != default_path) {
        return None;
    }
    Some(format!(
        "/skill:{}{}",
        act.name,
        if act.args.is_empty() {
            String::new()
        } else {
            format!(" {}", act.args)
        }
    ))
}

pub fn can_undo_skill_activation(
    act: &SkillActivationRef,
    revive_pill: bool,
    default_path: Option<&str>,
) -> bool {
    skill_activation_edit_text(act, revive_pill, default_path).is_some()
}

fn bind_skill_activations(
    acts: &[SkillActivationRef],
    pills: &[SkillRef],
    default_path: Option<&dyn Fn(&str) -> Option<String>>,
) -> Option<Vec<Option<usize>>> {
    let unique: std::collections::HashSet<String> =
        acts.iter().map(skill_activation_identity).collect();
    if unique.len() != acts.len() {
        return None;
    }
    let mut act_by_pill: Vec<Option<usize>> = vec![None; pills.len()];
    let mut explicit_acts: std::collections::HashSet<usize> = std::collections::HashSet::new();
    for (pill_index, pill) in pills.iter().enumerate() {
        if pill.path.as_deref().is_none_or(str::is_empty) {
            continue;
        }
        let reference = normalize_skill_ref(pill);
        let act_index = acts
            .iter()
            .position(|act| skill_activation_matches(act, &reference));
        let act_index = act_index?;
        act_by_pill[pill_index] = Some(act_index);
        explicit_acts.insert(act_index);
    }
    for (pill_index, pill) in pills.iter().enumerate() {
        if pill.path.as_deref().is_some_and(|path| !path.is_empty()) {
            continue;
        }
        let normalized_name = pill.name.to_lowercase();
        let candidates: Vec<usize> = acts
            .iter()
            .enumerate()
            .filter_map(|(act_index, act)| {
                (act.name.to_lowercase() == normalized_name).then_some(act_index)
            })
            .collect();
        let pill_default_path = default_path.and_then(|resolve| resolve(&pill.name));
        let unclaimed: Vec<usize> = candidates
            .iter()
            .copied()
            .filter(|candidate| !explicit_acts.contains(candidate))
            .collect();
        let act_index = if candidates.len() == 1 {
            Some(candidates[0])
        } else if unclaimed.len() == 1 {
            Some(unclaimed[0])
        } else if let Some(default_path) = pill_default_path {
            candidates.iter().copied().find(|candidate| {
                acts[*candidate]
                    .path
                    .is_empty()
                    .then_some(None::<&str>)
                    .unwrap_or(Some(acts[*candidate].path.as_str()))
                    == Some(default_path.as_str())
            })
        } else {
            None
        };
        act_by_pill[pill_index] = Some(act_index?);
    }
    let mut activation_order: Vec<usize> = Vec::new();
    for act_index in act_by_pill.iter().flatten() {
        if !activation_order.contains(act_index) {
            activation_order.push(*act_index);
        }
    }
    if activation_order.len() != acts.len()
        || activation_order
            .iter()
            .enumerate()
            .any(|(index, act_index)| *act_index != index)
    {
        return None;
    }
    Some(act_by_pill)
}

fn skill_pill_counts(text: &str) -> std::collections::HashMap<String, usize> {
    let mut counts = std::collections::HashMap::new();
    for matched in parse_mention_links(text) {
        if matched.attrs.get("kind").and_then(Value::as_str) != Some("skill") {
            continue;
        }
        let key = skill_identity(&skill_ref_from_attrs(&matched.attrs));
        *counts.entry(key).or_insert(0) += 1;
    }
    counts
}

pub fn skill_activations_edit_text(
    acts: &[SkillActivationRef],
    text: &str,
    revive_pill: bool,
    default_path: Option<&dyn Fn(&str) -> Option<String>>,
) -> Option<String> {
    if !revive_pill {
        return None;
    }
    if acts.iter().any(|act| !act.args.is_empty()) {
        return None;
    }
    let unique: std::collections::HashSet<String> =
        acts.iter().map(skill_activation_identity).collect();
    if unique.len() != acts.len() {
        return None;
    }
    let pill_count: usize = skill_pill_counts(text).values().sum();
    if pill_count < 2 {
        return None;
    }
    if parse_slash(text).is_some() {
        return None;
    }
    let matches: Vec<MentionLinkMatch> = parse_mention_links(text)
        .into_iter()
        .filter(|matched| matched.attrs.get("kind").and_then(Value::as_str) == Some("skill"))
        .collect();
    let pills: Vec<SkillRef> = matches
        .iter()
        .map(|matched| skill_ref_from_attrs(&matched.attrs))
        .collect();
    let act_by_pill = bind_skill_activations(acts, &pills, default_path)?;
    let mut restored = text.to_string();
    for match_index in (0..matches.len()).rev() {
        let matched = &matches[match_index];
        if matched
            .attrs
            .get("path")
            .and_then(Value::as_str)
            .is_some_and(|path| !path.is_empty())
        {
            continue;
        }
        let act_index = act_by_pill[match_index]?;
        let act = acts.get(act_index)?;
        let Some(actual_path) = (!act.path.is_empty()).then_some(act.path.as_str()) else {
            continue;
        };
        let default_for_act = default_path.and_then(|resolve| resolve(&act.name));
        if default_for_act.as_deref() == Some(actual_path) {
            continue;
        }
        let linked = serialize_mention("skill", &act.name, actual_path, None);
        restored.replace_range(matched.start..matched.end, &linked);
    }
    Some(restored)
}

pub fn can_undo_skill_activations(
    acts: &[SkillActivationRef],
    text: &str,
    revive_pill: bool,
    default_path: Option<&dyn Fn(&str) -> Option<String>>,
) -> bool {
    skill_activations_edit_text(acts, text, revive_pill, default_path).is_some()
}

pub fn skill_snapshot_with_variant_paths(
    acts: &[SkillActivationRef],
    snapshot: &ComposerDocumentSnapshot,
    default_path: Option<&dyn Fn(&str) -> Option<String>>,
) -> ComposerDocumentSnapshot {
    let mut pills: Vec<SkillRef> = Vec::new();
    if let Some(paragraphs) = snapshot.doc.content.as_array() {
        for paragraph in paragraphs {
            if let Some(nodes) = paragraph.get("content").and_then(Value::as_array) {
                for node in nodes {
                    if node.get("type").and_then(Value::as_str) != Some("mention") {
                        continue;
                    }
                    let Some(attrs) = node.get("attrs") else {
                        continue;
                    };
                    if attrs.get("kind").and_then(Value::as_str) != Some("skill") {
                        continue;
                    }
                    pills.push(skill_ref_from_attrs(attrs));
                }
            }
        }
    }
    let Some(act_by_pill) = bind_skill_activations(acts, &pills, default_path) else {
        return snapshot.clone();
    };
    let Some(paragraphs) = snapshot.doc.content.as_array() else {
        return snapshot.clone();
    };
    let mut pill_index = 0usize;
    let mut changed = false;
    let mut new_paragraphs: Vec<Value> = Vec::with_capacity(paragraphs.len());
    for paragraph in paragraphs {
        let mut next_paragraph = paragraph.clone();
        if let Some(nodes) = paragraph.get("content").and_then(Value::as_array) {
            let mut new_nodes: Vec<Value> = Vec::with_capacity(nodes.len());
            for node in nodes {
                let is_skill_mention =
                    node.get("type").and_then(Value::as_str) == Some("mention")
                        && node
                            .get("attrs")
                            .and_then(|attrs| attrs.get("kind"))
                            .and_then(Value::as_str)
                            == Some("skill");
                if !is_skill_mention {
                    new_nodes.push(node.clone());
                    continue;
                }
                let act_index = act_by_pill
                    .get(pill_index)
                    .copied()
                    .flatten()
                    .unwrap_or(0);
                pill_index += 1;
                let Some(act) = acts.get(act_index) else {
                    new_nodes.push(node.clone());
                    continue;
                };
                let node_has_path = node
                    .get("attrs")
                    .and_then(|attrs| attrs.get("path"))
                    .is_some_and(|path| match path {
                        Value::Null => false,
                        Value::Bool(value) => *value,
                        Value::Number(number) => number.as_f64().is_some_and(|n| n != 0.0),
                        Value::String(text) => !text.is_empty(),
                        Value::Array(items) => !items.is_empty(),
                        Value::Object(map) => !map.is_empty(),
                    });
                if node_has_path || act.path.is_empty() {
                    new_nodes.push(node.clone());
                    continue;
                }
                changed = true;
                let mut next_node = node.clone();
                if let Some(object) = next_node.as_object_mut() {
                    let attrs = object
                        .entry("attrs".to_string())
                        .or_insert_with(|| Value::Object(serde_json::Map::new()));
                    if let Some(attrs_object) = attrs.as_object_mut() {
                        attrs_object.insert("path".into(), Value::String(act.path.clone()));
                    }
                }
                new_nodes.push(next_node);
            }
            if let Some(object) = next_paragraph.as_object_mut() {
                object.insert("content".into(), Value::Array(new_nodes));
            }
        }
        new_paragraphs.push(next_paragraph);
    }
    if !changed {
        return snapshot.clone();
    }
    let mut next = snapshot.clone();
    next.doc.content = Value::Array(new_paragraphs);
    next
}

fn has_adjacent_args(text: &str, args: &str) -> bool {
    let adjacent = text.trim_start();
    if !adjacent.starts_with(args) {
        return false;
    }
    if adjacent.len() == args.len()
        || args.chars().last().is_some_and(char::is_whitespace)
    {
        return true;
    }
    let boundary = adjacent[args.len()..].chars().next();
    match boundary {
        None => true,
        Some(ch) => !(ch.is_alphanumeric() || ch == '_'),
    }
}

fn visible_mention_text(text: &str) -> String {
    let mut visible = text.to_string();
    for matched in parse_mention_links(text).into_iter().rev() {
        let name = matched
            .attrs
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("");
        visible.replace_range(matched.start..matched.end, name);
    }
    visible
}

pub fn skill_activations_bubble_text(
    acts: &[SkillActivationRef],
    text: &str,
) -> String {
    let skill_matches: Vec<MentionLinkMatch> = parse_mention_links(text)
        .into_iter()
        .filter(|matched| matched.attrs.get("kind").and_then(Value::as_str) == Some("skill"))
        .collect();
    let mut argument_insertions: Vec<(usize, String)> = Vec::new();
    let mut consumed: std::collections::HashSet<usize> = std::collections::HashSet::new();
    let occurrences: Vec<Option<usize>> = acts
        .iter()
        .map(|act| {
            let index = skill_matches.iter().enumerate().find_map(
                |(candidate_index, matched)| {
                    if consumed.contains(&candidate_index) {
                        return None;
                    }
                    let reference = skill_ref_from_attrs(&matched.attrs);
                    skill_activation_matches(act, &reference).then_some(candidate_index)
                },
            );
            match index {
                Some(index) => {
                    consumed.insert(index);
                    Some(index)
                }
                None => None,
            }
        })
        .collect();
    for (index, act) in acts.iter().enumerate() {
        let Some(occurrence_index) = occurrences[index] else {
            continue;
        };
        let occurrence = &skill_matches[occurrence_index];
        let args = act.args.as_str();
        if args.is_empty() {
            continue;
        }
        let visible_from_pill: String = {
            let end = occurrence.end;
            let next_start = skill_matches
                .get(occurrence_index + 1)
                .map(|next| next.start)
                .unwrap_or(text.len());
            text[end..next_start].to_string()
        };
        let args_have_mentions = !parse_mention_links(args).is_empty();
        let comparable_text = if args_have_mentions {
            text[occurrence.end..].to_string()
        } else {
            visible_mention_text(&visible_from_pill)
        };
        let comparable_args = if args_have_mentions {
            args.to_string()
        } else {
            visible_mention_text(args)
        };
        if has_adjacent_args(&comparable_text, &comparable_args) {
            continue;
        }
        argument_insertions.push((occurrence.end, format!(" {args}")));
    }

    let mut missing_by_position: Vec<(usize, Vec<String>)> = Vec::new();
    for (index, act) in acts.iter().enumerate() {
        if occurrences[index].is_some() {
            continue;
        }
        let next_occurrence = occurrences[index + 1..]
            .iter()
            .filter_map(|item| *item)
            .next();
        let at = match next_occurrence {
            Some(next_index) => skill_matches[next_index].start,
            None => {
                if skill_matches.is_empty() {
                    0
                } else {
                    text.len()
                }
            }
        };
        let pill = serialize_mention("skill", &act.name, &act.path, None);
        let rendered = if act.args.is_empty() {
            pill
        } else {
            format!("{pill} {}", act.args)
        };
        if let Some((_, rendered_list)) = missing_by_position
            .iter_mut()
            .find(|(position, _)| *position == at)
        {
            rendered_list.push(rendered);
        } else {
            missing_by_position.push((at, vec![rendered]));
        }
    }

    let mut insertions: Vec<(usize, String)> = Vec::new();
    for (at, rendered) in missing_by_position {
        let joined = rendered.join(" ");
        if at == 0 {
            let suffix = if text.is_empty() { "" } else { " " };
            insertions.push((at, format!("{joined}{suffix}")));
        } else if at == text.len() {
            let prefix = if text.chars().last().is_some_and(char::is_whitespace) {
                ""
            } else {
                " "
            };
            insertions.push((at, format!("{prefix}{joined}")));
        } else {
            insertions.push((at, format!("{joined} ")));
        }
    }
    insertions.extend(argument_insertions);
    insertions.sort_by(|left, right| right.0.cmp(&left.0));
    let mut body = text.to_string();
    for (at, insertion) in insertions {
        let at = at.min(body.len());
        body.insert_str(at, &insertion);
    }
    body
}

pub fn skillActivationHasPill(act: &SkillActivationRef) -> bool {
    skill_activation_has_pill(act)
}

pub fn skillActivationEditText(
    act: &SkillActivationRef,
    revive_pill: bool,
    default_path: Option<&str>,
) -> Option<String> {
    skill_activation_edit_text(act, revive_pill, default_path)
}

pub fn canUndoSkillActivation(
    act: &SkillActivationRef,
    revive_pill: bool,
    default_path: Option<&str>,
) -> bool {
    can_undo_skill_activation(act, revive_pill, default_path)
}

pub fn skillActivationsEditText(
    acts: &[SkillActivationRef],
    text: &str,
    revive_pill: bool,
    default_path: Option<&dyn Fn(&str) -> Option<String>>,
) -> Option<String> {
    skill_activations_edit_text(acts, text, revive_pill, default_path)
}

pub fn skillSnapshotWithVariantPaths(
    acts: &[SkillActivationRef],
    snapshot: &ComposerDocumentSnapshot,
    default_path: Option<&dyn Fn(&str) -> Option<String>>,
) -> ComposerDocumentSnapshot {
    skill_snapshot_with_variant_paths(acts, snapshot, default_path)
}

pub fn canUndoSkillActivations(
    acts: &[SkillActivationRef],
    text: &str,
    revive_pill: bool,
    default_path: Option<&dyn Fn(&str) -> Option<String>>,
) -> bool {
    can_undo_skill_activations(acts, text, revive_pill, default_path)
}

pub fn skillActivationsBubbleText(
    acts: &[SkillActivationRef],
    text: &str,
) -> String {
    skill_activations_bubble_text(acts, text)
}