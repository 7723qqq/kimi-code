//! Port of `packages/app-components/src/settings/CompactionSettings.vue` (120 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;
use serde_json::Value;

use super::compaction::{compaction_settings, CompactionSettings, CompactionTriggerMode};
use crate::packages::app_i18n::src::i18n::{t, Locale};

pub const TS_SOURCE: &str = "packages/app-components/src/settings/CompactionSettings.vue";
pub const TS_LINES: usize = 120;

#[derive(Clone, Debug, PartialEq)]
pub struct CompactionPatch {
    pub compaction_trigger_mode: CompactionTriggerMode,
    pub compaction_trigger_turns: Option<i64>,
    pub compaction_trigger_ratio: Option<f64>,
}

pub fn select_mode(mode: &str, settings: &CompactionSettings) -> Option<CompactionPatch> {
    select_compaction_mode(mode, settings)
}

pub fn commit(draft: Option<&str>, settings: &CompactionSettings) -> Option<CompactionPatch> {
    commit_compaction_draft(draft, settings)
}

pub fn compaction_saved_value(settings: &CompactionSettings) -> f64 {
    if settings.mode == CompactionTriggerMode::Turns {
        settings.turns as f64
    } else {
        (settings.ratio * 100.0 * 1e10).round() / 1e10
    }
}

pub fn compaction_draft_invalid(draft: Option<&str>, mode: CompactionTriggerMode) -> bool {
    let Some(raw) = draft else {
        return false;
    };
    let text = raw.trim();
    if text.is_empty() {
        return true;
    }
    match mode {
        CompactionTriggerMode::Turns => {
            if !text.bytes().all(|b| b.is_ascii_digit()) {
                return true;
            }
            match text.parse::<i64>() {
                Ok(v) => v < 1 || v > 9_007_199_254_740_991,
                Err(_) => true,
            }
        }
        CompactionTriggerMode::Tokens => {
            let mut dots = 0usize;
            for (i, b) in text.bytes().enumerate() {
                if b == b'.' {
                    dots += 1;
                    if dots > 1 || i == 0 || i + 1 == text.len() {
                        return true;
                    }
                } else if !b.is_ascii_digit() {
                    return true;
                }
            }
            match text.parse::<f64>() {
                Ok(v) => !v.is_finite() || v < 50.0 || v > 99.0,
                Err(_) => true,
            }
        }
    }
}

pub fn select_compaction_mode(mode: &str, settings: &CompactionSettings) -> Option<CompactionPatch> {
    match mode {
        "turns" => Some(CompactionPatch {
            compaction_trigger_mode: CompactionTriggerMode::Turns,
            compaction_trigger_turns: Some(settings.turns),
            compaction_trigger_ratio: None,
        }),
        "tokens" => Some(CompactionPatch {
            compaction_trigger_mode: CompactionTriggerMode::Tokens,
            compaction_trigger_turns: None,
            compaction_trigger_ratio: None,
        }),
        _ => None,
    }
}

pub fn commit_compaction_draft(draft: Option<&str>, settings: &CompactionSettings) -> Option<CompactionPatch> {
    let raw = draft?;
    if compaction_draft_invalid(Some(raw), settings.mode) {
        return None;
    }
    let value: f64 = raw.trim().parse().ok()?;
    if value == compaction_saved_value(settings) {
        return None;
    }
    match settings.mode {
        CompactionTriggerMode::Turns => Some(CompactionPatch {
            compaction_trigger_mode: CompactionTriggerMode::Turns,
            compaction_trigger_turns: Some(value as i64),
            compaction_trigger_ratio: None,
        }),
        CompactionTriggerMode::Tokens => Some(CompactionPatch {
            compaction_trigger_mode: CompactionTriggerMode::Tokens,
            compaction_trigger_turns: None,
            compaction_trigger_ratio: Some(value / 100.0),
        }),
    }
}

pub fn compaction_settings_el(
    loop_control: Option<&Value>,
    draft: Option<&str>,
    locale: Locale,
) -> gpui::AnyElement {
    use gpui::{div, prelude::*, px};
    let th = crate::packages::app_ui::src::theme::theme();
    let settings = compaction_settings(loop_control);
    let by_turns = settings.mode == CompactionTriggerMode::Turns;
    let invalid = compaction_draft_invalid(draft, settings.mode);
    let label = if by_turns {
        t(locale, "settings.compactionTurns")
    } else {
        t(locale, "settings.compactionRatio")
    };
    let hint = if invalid {
        if by_turns {
            t(locale, "settings.compactionTurnsError")
        } else {
            t(locale, "settings.compactionRatioError")
        }
    } else if by_turns {
        t(locale, "settings.compactionTurnsHint")
    } else {
        t(locale, "settings.compactionRatioHint")
    };
    let shown = draft
        .map(str::to_string)
        .unwrap_or_else(|| compaction_saved_value(&settings).to_string());
    let unit = if by_turns {
        t(locale, "settings.compactionTurnsUnit")
    } else {
        "%"
    };
    div()
        .flex()
        .flex_col()
        .gap(px(8.0))
        .child(
            div()
                .text_sm()
                .text_color(th.text_strong)
                .child(t(locale, "settings.compactionSection")),
        )
        .child(
            div()
                .p(px(12.0))
                .rounded(px(12.0))
                .border_1()
                .border_color(th.line)
                .bg(th.bg)
                .flex()
                .flex_col()
                .gap(px(10.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_xs()
                                .text_color(th.text)
                                .child(t(locale, "settings.compactionTrigger")),
                        )
                        .child(
                            div()
                                .flex()
                                .gap(px(4.0))
                                .child(
                                    div()
                                        .px(px(8.0))
                                        .py(px(4.0))
                                        .rounded(px(8.0))
                                        .bg(if !by_turns { th.accent_soft } else { th.bg })
                                        .text_xs()
                                        .text_color(th.text)
                                        .child(t(locale, "settings.compactionByTokens")),
                                )
                                .child(
                                    div()
                                        .px(px(8.0))
                                        .py(px(4.0))
                                        .rounded(px(8.0))
                                        .bg(if by_turns { th.accent_soft } else { th.bg })
                                        .text_xs()
                                        .text_color(th.text)
                                        .child(t(locale, "settings.compactionByTurns")),
                                ),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(12.0))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(2.0))
                                .child(div().text_xs().text_color(th.text).child(label))
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(if invalid { th.danger } else { th.muted })
                                        .child(hint),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.0))
                                .child(
                                    div()
                                        .w(px(72.0))
                                        .px(px(8.0))
                                        .py(px(4.0))
                                        .rounded(px(8.0))
                                        .border_1()
                                        .border_color(if invalid { th.danger } else { th.line })
                                        .bg(th.sidebar_bg)
                                        .text_xs()
                                        .text_color(th.text_strong)
                                        .child(shown),
                                )
                                .child(div().text_xs().text_color(th.muted).child(unit)),
                        ),
                ),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[core::prelude::v1::test]
    fn validates_drafts_and_emits_patches() {
        let tok = compaction_settings(None);
        assert!(!compaction_draft_invalid(None, tok.mode));
        assert!(!compaction_draft_invalid(Some("85"), tok.mode));
        assert!(!compaction_draft_invalid(Some("75.5"), tok.mode));
        assert!(compaction_draft_invalid(Some("49.9"), tok.mode));
        assert!(compaction_draft_invalid(Some("99.1"), tok.mode));
        assert!(compaction_draft_invalid(Some("85."), tok.mode));
        assert_eq!(commit_compaction_draft(Some("85"), &tok), None);
        let patch = commit_compaction_draft(Some("70"), &tok).unwrap();
        assert_eq!(patch.compaction_trigger_mode, CompactionTriggerMode::Tokens);
        assert_eq!(patch.compaction_trigger_ratio, Some(0.7));

        let turns = compaction_settings(Some(&json!({ "compaction_trigger_mode": "turns", "compaction_trigger_turns": 60 })));
        assert!(compaction_draft_invalid(Some("0"), turns.mode));
        assert!(compaction_draft_invalid(Some("12.5"), turns.mode));
        assert!(!compaction_draft_invalid(Some("120"), turns.mode));
        let tpatch = commit_compaction_draft(Some("120"), &turns).unwrap();
        assert_eq!(tpatch.compaction_trigger_turns, Some(120));
        assert_eq!(select_compaction_mode("turns", &tok).unwrap().compaction_trigger_turns, Some(80));
        assert_eq!(select_compaction_mode("invalid", &tok), None);
    }
}
