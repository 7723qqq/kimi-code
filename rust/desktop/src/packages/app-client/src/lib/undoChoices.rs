//! Port of `packages/app-client/src/lib/undoChoices.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use crate::packages::app_core::src::client::types::{ChatTurn, TurnAttachment};
use crate::packages::app_composer::src::features::mention::skillActivation::{
    can_undo_skill_activation, skill_activation_edit_text, SkillActivationRef,
};
use crate::packages::app_composer::src::model::snapshot::ComposerDocumentSnapshot;

pub const TS_SOURCE: &str = "packages/app-client/src/lib/undoChoices.ts";
pub const TS_LINES: usize = 128;

pub const TS_FUNCTIONS: &[&str] = &[
    "undoTurnSnapshotOf",
    "canUndoTurn",
    "undoChoicePayloadOf",
    "undoChoicesOf",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("UndoTurnOptions", "interface"),
    ("UndoChoicePayload", "interface"),
    ("UndoChoice", "interface"),
    ("undoTurnSnapshotOf", "function"),
    ("canUndoTurn", "function"),
    ("undoChoicePayloadOf", "function"),
    ("undoChoicesOf", "function"),
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct UndoTurnOptions {
    pub defaultSkillPath: Option<std::collections::HashMap<String, String>>,
}

impl UndoTurnOptions {
    pub fn default_path_for(&self, name: &str) -> Option<String> {
        self.defaultSkillPath.as_ref().and_then(|map| map.get(name)).cloned()
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct UndoChoicePayload {
    pub text: String,
    pub attachments: Vec<TurnAttachment>,
    pub snapshot: Option<ComposerDocumentSnapshot>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct UndoChoice {
    pub text: String,
    pub attachments: Vec<TurnAttachment>,
    pub snapshot: Option<ComposerDocumentSnapshot>,
    pub turnId: String,
    pub label: String,
}

/// TS `editRefillAttachments`: inline attachments win when the turn carries them.
pub fn edit_refill_attachments(turn: &ChatTurn) -> Vec<TurnAttachment> {
    if !turn.inlineAttachments.is_empty() {
        turn.inlineAttachments.clone()
    } else {
        turn.attachments.clone()
    }
}

fn skill_activation_ref(value: &serde_json::Value) -> Option<SkillActivationRef> {
    let record = value.as_object()?;
    Some(SkillActivationRef {
        name: record.get("name").and_then(serde_json::Value::as_str).unwrap_or("").to_string(),
        path: record.get("path").and_then(serde_json::Value::as_str).unwrap_or("").to_string(),
        args: record.get("args").and_then(serde_json::Value::as_str).unwrap_or("").to_string(),
    })
}

fn skill_activation_refs(value: &serde_json::Value) -> Vec<SkillActivationRef> {
    match value {
        serde_json::Value::Array(items) => items.iter().filter_map(skill_activation_ref).collect(),
        serde_json::Value::Null => vec![],
        other => skill_activation_ref(other).into_iter().collect(),
    }
}

pub fn undo_turn_snapshot_of(turn: &ChatTurn, opts: &UndoTurnOptions) -> Option<ComposerDocumentSnapshot> {
    let snapshot = crate::packages::app_client::src::lib::composerMessageSnapshot::composer_snapshot_from_metadata(
        &serde_json::Value::Array(turn.clientMetadata.clone()),
    )?;
    let acts = if turn.skillActivation.is_null() {
        skill_activation_refs(&turn.skillActivations)
    } else {
        skill_activation_ref(&turn.skillActivation).into_iter().collect()
    };
    let rebound = crate::packages::app_client::src::lib::composerMessageSnapshot::rebind_composer_snapshot_media(
        &snapshot,
        &edit_refill_attachments(turn),
    );
    Some(skill_snapshot_with_variant_paths(&acts, &rebound, opts))
}

pub fn can_undo_turn(turn: &ChatTurn, opts: &UndoTurnOptions) -> bool {
    if turn.role != "user"
        || turn.undoTurnId.is_empty()
        || turn.steered
    {
        return false;
    }
    if !turn.pluginCommand.is_null() {
        return false;
    }
    if !turn.skillActivation.is_null() {
        if let Some(act) = skill_activation_ref(&turn.skillActivation) {
            let default = opts.default_path_for(&act.name);
            if !can_undo_skill_activation(&act, true, default.as_deref()) {
                return false;
            }
        }
    }
    if !turn.skillActivations.is_null() {
        let acts = skill_activation_refs(&turn.skillActivations);
        if !can_undo_skill_activations(&acts, &turn.text, opts) {
            return false;
        }
    }
    true
}

fn undoable_turns_of<'a>(turns: &'a [ChatTurn], opts: &UndoTurnOptions) -> Vec<&'a ChatTurn> {
    let last_compaction = turns
        .iter()
        .rposition(|turn| turn.role == "compaction");
    let start = last_compaction.map(|index| index + 1).unwrap_or(0);
    turns[start..].iter().filter(|turn| can_undo_turn(turn, opts)).collect()
}

pub fn undo_choice_payload_of(turn: &ChatTurn, opts: &UndoTurnOptions) -> UndoChoicePayload {
    let text = if !turn.skillActivation.is_null() {
        match skill_activation_ref(&turn.skillActivation) {
            Some(act) => {
                let default = opts.default_path_for(&act.name);
                skill_activation_edit_text(&act, true, default.as_deref()).unwrap_or_else(|| turn.text.clone())
            }
            None => turn.text.clone(),
        }
    } else if !turn.skillActivations.is_null() {
        let acts = skill_activation_refs(&turn.skillActivations);
        skill_activations_edit_text(&acts, &turn.text, opts).unwrap_or_else(|| turn.text.clone())
    } else {
        turn.text.clone()
    };
    UndoChoicePayload {
        text,
        attachments: edit_refill_attachments(turn),
        snapshot: undo_turn_snapshot_of(turn, opts),
    }
}

/// The selector's rows, oldest first: one row per undoable anchor, labelled with
/// the message the user typed (skill activations as their slash form).
pub fn undo_choices_of(
    turns: &[ChatTurn],
    opts: &UndoTurnOptions,
    translate: &dyn Fn(&str, Option<&serde_json::Value>) -> String,
) -> Vec<UndoChoice> {
    undoable_turns_of(turns, opts)
        .into_iter()
        .map(|turn| {
            let payload = undo_choice_payload_of(turn, opts);
            UndoChoice {
                text: payload.text,
                attachments: payload.attachments,
                snapshot: payload.snapshot,
                turnId: turn.undoTurnId.clone(),
                label: undo_choice_label(turn, translate),
            }
        })
        .collect()
}

fn single_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn undo_choice_label(turn: &ChatTurn, translate: &dyn Fn(&str, Option<&serde_json::Value>) -> String) -> String {
    if let Some(act) = skill_activation_ref(&turn.skillActivation) {
        let name = single_line(&act.name);
        let args = single_line(&act.args);
        if name.is_empty() {
            return translate("commands.undo.skillUnknown", None);
        }
        return if args.is_empty() { format!("/{name}") } else { format!("/{name} {args}") };
    }
    let content = single_line(&turn.text);
    if !content.is_empty() {
        return content;
    }
    let image_count = turn.attachments.iter().filter(|attachment| attachment.kind == "image").count();
    if image_count > 0 {
        return translate("commands.undo.userMessageWithImage", Some(&serde_json::json!({ "count": image_count })));
    }
    translate("commands.undo.userMessage", None)
}

fn skill_pill_counts(text: &str) -> std::collections::HashMap<String, usize> {
    let mut counts = std::collections::HashMap::new();
    for matched in crate::packages::app_composer::src::model::inlineLinks::parse_mention_links(text) {
        if matched.attrs.get("kind").and_then(serde_json::Value::as_str) != Some("skill") {
            continue;
        }
        let key = crate::packages::app_core::src::lib::slash_commands::skill_identity(
            &crate::packages::app_core::src::lib::slash_commands::SkillRef {
                name: matched.attrs.get("name").and_then(serde_json::Value::as_str).unwrap_or("").to_string(),
                path: matched.attrs.get("path").and_then(serde_json::Value::as_str).filter(|p| !p.is_empty()).map(str::to_string),
            },
        );
        *counts.entry(key).or_insert(0) += 1;
    }
    counts
}

fn bind_skill_activations(
    acts: &[SkillActivationRef],
    pills: &[crate::packages::app_core::src::lib::slash_commands::SkillRef],
    default_path: &dyn Fn(&str) -> Option<String>,
) -> Option<Vec<Option<usize>>> {
    let identities: std::collections::HashSet<String> =
        acts.iter().map(|act| crate::packages::app_core::src::lib::slash_commands::skill_identity(&act.path_ref())).collect();
    if identities.len() != acts.len() {
        return None;
    }
    let mut act_by_pill: Vec<Option<usize>> = vec![None; pills.len()];
    let mut explicit_acts: std::collections::HashSet<usize> = std::collections::HashSet::new();
    for (pill_index, pill) in pills.iter().enumerate() {
        if pill.path.is_none() {
            continue;
        }
        let act_index = acts.iter().position(|act| skill_activation_matches_local(act, pill))?;
        act_by_pill[pill_index] = Some(act_index);
        explicit_acts.insert(act_index);
    }
    for (pill_index, pill) in pills.iter().enumerate() {
        if pill.path.is_some() {
            continue;
        }
        let candidates: Vec<usize> = acts
            .iter()
            .enumerate()
            .flat_map(|(act_index, act)| {
                if act.name.to_lowercase() == pill.name.to_lowercase() { vec![act_index] } else { vec![] }
            })
            .collect();
        let pill_default_path = default_path(&pill.name);
        let unclaimed: Vec<usize> = candidates.iter().copied().filter(|candidate| !explicit_acts.contains(candidate)).collect();
        let act_index = if candidates.len() == 1 {
            Some(candidates[0])
        } else if unclaimed.len() == 1 {
            Some(unclaimed[0])
        } else if let Some(default) = pill_default_path {
            candidates
                .iter()
                .copied()
                .find(|candidate| acts[*candidate].path == default)
        } else {
            None
        };
        act_by_pill[pill_index] = Some(act_index?);
    }
    let activation_order: Vec<usize> = {
        let mut seen = std::collections::HashSet::new();
        act_by_pill.iter().flatten().copied().filter(|index| seen.insert(*index)).collect()
    };
    if activation_order.len() != acts.len() || activation_order.iter().enumerate().any(|(index, act)| *act != index) {
        return None;
    }
    Some(act_by_pill)
}

fn skill_activation_matches_local(
    act: &SkillActivationRef,
    reference: &crate::packages::app_core::src::lib::slash_commands::SkillRef,
) -> bool {
    crate::packages::app_core::src::lib::slash_commands::skill_ref_matches(&act.path_ref(), reference)
}

pub fn skill_activations_edit_text(acts: &[SkillActivationRef], text: &str, opts: &UndoTurnOptions) -> Option<String> {
    if acts.iter().any(|act| !act.args.is_empty()) {
        return None;
    }
    let identities: std::collections::HashSet<String> =
        acts.iter().map(|act| crate::packages::app_core::src::lib::slash_commands::skill_identity(&act.path_ref())).collect();
    if identities.len() != acts.len() {
        return None;
    }
    let pill_count: usize = skill_pill_counts(text).values().sum();
    if pill_count < 2 {
        return None;
    }
    if crate::packages::app_core::src::lib::slash_commands::parse_slash(text).is_some() {
        return None;
    }
    let matches: Vec<crate::packages::app_composer::src::model::inlineLinks::MentionLinkMatch> =
        crate::packages::app_composer::src::model::inlineLinks::parse_mention_links(text)
            .into_iter()
            .filter(|matched| matched.attrs.get("kind").and_then(serde_json::Value::as_str) == Some("skill"))
            .collect();
    let pills: Vec<crate::packages::app_core::src::lib::slash_commands::SkillRef> = matches
        .iter()
        .map(|matched| crate::packages::app_core::src::lib::slash_commands::SkillRef {
            name: matched.attrs.get("name").and_then(serde_json::Value::as_str).unwrap_or("").to_string(),
            path: matched.attrs.get("path").and_then(serde_json::Value::as_str).filter(|p| !p.is_empty()).map(str::to_string),
        })
        .collect();
    let default_path_fn = |name: &str| opts.default_path_for(name);
    let act_by_pill = bind_skill_activations(acts, &pills, &default_path_fn)?;
    let mut restored = text.to_string();
    for match_index in (0..matches.len()).rev() {
        let matched = &matches[match_index];
        if pills[match_index].path.is_some() {
            continue;
        }
        let act = &acts[act_by_pill[match_index]?];
        if act.path.is_empty() || Some(act.path.as_str()) == opts.default_path_for(&act.name).as_deref() {
            continue;
        }
        let linked = crate::packages::app_composer::src::model::positionMapping::serialize_mention(
            "skill",
            &act.name,
            &act.path,
            None,
        );
        restored = format!("{}{}{}", &restored[..matched.start], linked, &restored[matched.end..]);
    }
    Some(restored)
}

pub fn can_undo_skill_activations(acts: &[SkillActivationRef], text: &str, opts: &UndoTurnOptions) -> bool {
    skill_activations_edit_text(acts, text, opts).is_some()
}

pub fn skill_snapshot_with_variant_paths(
    acts: &[SkillActivationRef],
    snapshot: &ComposerDocumentSnapshot,
    opts: &UndoTurnOptions,
) -> ComposerDocumentSnapshot {
    let mut pills: Vec<crate::packages::app_core::src::lib::slash_commands::SkillRef> = Vec::new();
    if let Some(paragraphs) = snapshot.doc.content.as_array() {
        for paragraph in paragraphs {
            let Some(inline) = paragraph.get("content").and_then(serde_json::Value::as_array) else {
                continue;
            };
            for node in inline {
                if node.get("type").and_then(serde_json::Value::as_str) != Some("mention") {
                    continue;
                }
                let Some(attrs) = node.get("attrs") else {
                    continue;
                };
                if attrs.get("kind").and_then(serde_json::Value::as_str) != Some("skill") {
                    continue;
                }
                pills.push(crate::packages::app_core::src::lib::slash_commands::SkillRef {
                    name: attrs.get("name").and_then(serde_json::Value::as_str).unwrap_or("").to_string(),
                    path: attrs.get("path").and_then(serde_json::Value::as_str).filter(|p| !p.is_empty()).map(str::to_string),
                });
            }
        }
    }
    let default_path_fn = |name: &str| opts.default_path_for(name);
    let Some(act_by_pill) = bind_skill_activations(acts, &pills, &default_path_fn) else {
        return snapshot.clone();
    };
    let mut pill_index = 0usize;
    let mut changed = false;
    let mut next = snapshot.clone();
    if let Some(paragraphs) = next.doc.content.as_array_mut() {
        for paragraph in paragraphs {
            let Some(inline) = paragraph.get_mut("content").and_then(serde_json::Value::as_array_mut) else {
                continue;
            };
            for node in inline {
                if node.get("type").and_then(serde_json::Value::as_str) != Some("mention") {
                    continue;
                }
                let Some(attrs) = node.get("attrs") else {
                    continue;
                };
                if attrs.get("kind").and_then(serde_json::Value::as_str) != Some("skill") {
                    continue;
                }
                let Some(Some(act_index)) = act_by_pill.get(pill_index).copied() else {
                    pill_index += 1;
                    continue;
                };
                pill_index += 1;
                let act = &acts[act_index];
                let has_path = attrs.get("path").and_then(serde_json::Value::as_str).is_some_and(|p| !p.is_empty());
                if has_path || act.path.is_empty() {
                    continue;
                }
                changed = true;
                if let Some(object) = node.as_object_mut() {
                    if let Some(attrs_object) = object.get_mut("attrs").and_then(serde_json::Value::as_object_mut) {
                        attrs_object.insert("path".into(), serde_json::json!(act.path));
                    }
                }
            }
        }
    }
    if changed { next } else { snapshot.clone() }
}

#[cfg(test)]
mod tests {
    use super::*;
    
    fn turn(role: &str, text: &str) -> ChatTurn {
        ChatTurn { role: role.to_string(), text: text.to_string(), undoTurnId: "t1".to_string(), ..Default::default() }
    }

    #[core::prelude::v1::test]
    fn gates_undoable_turns() {
        let opts = UndoTurnOptions::default();
        assert!(can_undo_turn(&turn("user", "hi"), &opts));
        let mut steered = turn("user", "hi");
        steered.steered = true;
        assert!(!can_undo_turn(&steered, &opts));
        let mut assistant = turn("assistant", "hi");
        assistant.undoTurnId = "t1".to_string();
        assert!(!can_undo_turn(&assistant, &opts));
        let mut no_undo = turn("user", "hi");
        no_undo.undoTurnId = String::new();
        assert!(!can_undo_turn(&no_undo, &opts));
        let mut plugin = turn("user", "hi");
        plugin.pluginCommand = serde_json::json!({ "name": "p" });
        assert!(!can_undo_turn(&plugin, &opts));
    }

    #[core::prelude::v1::test]
    fn collects_choices_after_last_compaction() {
        let translate = |key: &str, vars: Option<&serde_json::Value>| match key {
            "commands.undo.userMessageWithImage" => format!(
                "{} images",
                vars.and_then(|v| v.get("count")).and_then(serde_json::Value::as_u64).unwrap_or(0)
            ),
            "commands.undo.userMessage" => "message".to_string(),
            other => other.to_string(),
        };
        let mut first = turn("user", "first");
        first.undoTurnId = "t1".to_string();
        let mut second = turn("user", "");
        second.undoTurnId = "t2".to_string();
        second.attachments = vec![TurnAttachment {
            kind: "image".to_string(),
            url: "u".to_string(),
            fileId: "f".to_string(),
            ..Default::default()
        }];
        let compaction = turn("compaction", "c");
        let mut third = turn("user", "third");
        third.undoTurnId = "t3".to_string();
        let choices = undo_choices_of(&[first, second, compaction, third], &UndoTurnOptions::default(), &translate);
        assert_eq!(choices.len(), 1);
        assert_eq!(choices[0].turnId, "t3");
        assert_eq!(choices[0].label, "third");

        let choices = undo_choices_of(
            &[turn("user", ""), {
                let mut with_image = turn("user", "");
                with_image.attachments = vec![TurnAttachment { kind: "image".to_string(), ..Default::default() }];
                with_image
            }],
            &UndoTurnOptions::default(),
            &translate,
        );
        assert_eq!(choices[0].label, "message");
        assert_eq!(choices[1].label, "1 images");
    }

    #[core::prelude::v1::test]
    fn labels_skill_activations_as_slash_forms() {
        let translate = |key: &str, _: Option<&serde_json::Value>| key.to_string();
        let mut with_skill = turn("user", "ignored");
        with_skill.skillActivation = serde_json::json!({ "name": "review", "args": "a\nb" });
        let choices = undo_choices_of(&[with_skill], &UndoTurnOptions::default(), &translate);
        assert_eq!(choices[0].label, "/review a b");
        let mut unnamed = turn("user", "x");
        unnamed.skillActivation = serde_json::json!({ "name": "" });
        let choices = undo_choices_of(&[unnamed], &UndoTurnOptions::default(), &translate);
        assert_eq!(choices[0].label, "commands.undo.skillUnknown");
    }

    #[core::prelude::v1::test]
    fn edits_single_skill_activation_text() {
        assert_eq!(skill_activation_edit_text(&SkillActivationRef::new("rev", "", ""), true, None), Some("/skill:rev".to_string()));
        assert_eq!(skill_activation_edit_text(&SkillActivationRef::new("rev", "", "x"), true, None), Some("/skill:rev x".to_string()));
        assert_eq!(skill_activation_edit_text(&SkillActivationRef::new("rev", "/p", ""), true, Some("/p")), Some("/skill:rev".to_string()));
        assert_eq!(skill_activation_edit_text(&SkillActivationRef::new("rev", "/p", ""), true, None), None);
        assert_eq!(skill_activation_edit_text(&SkillActivationRef::new("a b", "", ""), true, None), None);
        // revivePill=false only blocks when the args actually carry a matching pill.
        assert_eq!(skill_activation_edit_text(&SkillActivationRef::new("rev", "", ""), false, None), Some("/skill:rev".to_string()));
        let with_pill = SkillActivationRef::new("rev", "", "[rev](kimi-code://skill/rev) tail");
        assert_eq!(skill_activation_edit_text(&with_pill, false, None), None);
        assert_eq!(skill_activation_edit_text(&with_pill, true, None), Some("[rev](kimi-code://skill/rev) tail".to_string()));
        let variant_pill = SkillActivationRef::new("rev", "/v", "[rev](kimi-code://skill/rev?path=%2Fv) t");
        assert_eq!(
            skill_activation_edit_text(&variant_pill, true, None),
            Some("[rev](kimi-code://skill/rev?path=%2Fv) t".to_string())
        );
        assert!(can_undo_skill_activation(&SkillActivationRef::new("rev", "", ""), true, None));
    }
}
