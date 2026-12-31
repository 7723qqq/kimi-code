//! Port of `packages/app-components/src/composer/ContextSummaryBody.vue` (173 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_core::src::api::types::SessionContextSummary;
use crate::packages::app_i18n::src::i18n::{self, Locale};
use crate::prelude::*;

fn tr_en(key: &str) -> String {
    i18n::t(i18n::Locale::En, key).to_string()
}

pub const TS_SOURCE: &str = "packages/app-components/src/composer/ContextSummaryBody.vue";
pub const TS_LINES: usize = 173;

pub const TS_FUNCTIONS: &[&str] = &["compactLabel", "compactDisabled", "hasContent"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub const SKELETON_ROWS: &[(&str, &str)] = &[
    ("48%", "44px"),
    ("36%", "40px"),
    ("42%", "46px"),
    ("32%", "38px"),
];

pub fn compact_label(compact_phase: &str) -> String {
    match compact_phase {
        "compacting" => tr_en("inspector.compactingContext"),
        "queued" => tr_en("inspector.compactQueued"),
        _ => tr_en("inspector.compactContext"),
    }
}

pub fn compact_disabled(
    compact_phase: &str,
    can_compact: bool,
    loading: bool,
    has_snapshot: bool,
) -> bool {
    compact_phase != "idle" || !can_compact || (loading && !has_snapshot)
}

pub fn context_summary_body_el(
    compact_phase: &str,
    error: &str,
    disabled: bool,
    th: Theme,
) -> Div {
    let mut root = div().flex().flex_col().gap(px(8.));
    if !error.is_empty() {
        root = root.child(div().text_size(px(11.)).text_color(th.danger).child(error.to_string()));
    }
    root.child(
        div()
            .rounded(px(6.))
            .bg(if disabled { th.hover } else { th.accent_soft })
            .px(px(10.))
            .py(px(5.))
            .text_size(px(12.))
            .text_color(if disabled { th.faint } else { th.accent })
            .child(compact_label(compact_phase)),
    )
}


#[derive(Clone, Debug, Default, PartialEq)]
pub struct ContextSummaryBodyProps {
    pub snapshot: Option<SessionContextSummary>,
    pub ctx_used: Option<f64>,
    pub ctx_max: Option<f64>,
    pub loop_control: Option<Value>,
    pub loading: bool,
    pub error: String,
    pub can_compact: bool,
    pub compact_phase: String,
    pub show_divider: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ContextSummaryBodyEvent {
    Compact,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ContextSummaryBodyState {
    pub props: ContextSummaryBodyProps,
    pub locale: Locale,
    pub events: Vec<ContextSummaryBodyEvent>,
}

impl Default for ContextSummaryBodyState {
    fn default() -> Self {
        Self {
            props: ContextSummaryBodyProps {
                compact_phase: "idle".into(),
                ..Default::default()
            },
            locale: Locale::En,
            events: Vec::new(),
        }
    }
}

impl ContextSummaryBodyState {
    pub fn new(props: ContextSummaryBodyProps, locale: Locale) -> Self {
        let mut props = props;
        if props.compact_phase.is_empty() {
            props.compact_phase = "idle".into();
        }
        Self { props, locale, events: Vec::new() }
    }

    pub fn has_content(&self) -> bool {
        self.props
            .snapshot
            .as_ref()
            .is_some_and(|snapshot| snapshot.groups.iter().any(|group| group.tokens > 0.0))
    }

    pub fn compact_label(&self) -> String {
        let key = match self.props.compact_phase.as_str() {
            "compacting" => "inspector.compactingContext",
            "queued" => "inspector.compactQueued",
            _ => "inspector.compactContext",
        };
        i18n::t(self.locale, key).to_string()
    }

    pub fn compact_disabled(&self) -> bool {
        compact_disabled(
            &self.props.compact_phase,
            self.props.can_compact,
            self.props.loading,
            self.props.snapshot.is_some(),
        )
    }

    pub fn compact(&mut self) -> bool {
        if self.compact_disabled() {
            return false;
        }
        self.events.push(ContextSummaryBodyEvent::Compact);
        true
    }

    /// Resolves and updates `props.compact_phase` via `compact_phase::resolve_compact_phase`.
    pub fn resolve_phase(
        &mut self,
        compaction_status: Option<&str>,
        queued_kinds: &[&str],
    ) -> crate::packages::app_components::src::composer::compact_phase::CompactPhase {
        let phase = crate::packages::app_components::src::composer::compact_phase::resolve_compact_phase(
            compaction_status,
            queued_kinds,
        );
        self.props.compact_phase = match phase {
            crate::packages::app_components::src::composer::compact_phase::CompactPhase::Compacting => "compacting",
            crate::packages::app_components::src::composer::compact_phase::CompactPhase::Queued => "queued",
            crate::packages::app_components::src::composer::compact_phase::CompactPhase::Idle => "idle",
        }
        .to_string();
        phase
    }
}

fn open_detail(can_open_detail: bool, role: Option<&str>, emit: &mut dyn FnMut(Option<&str>)) {
    if !can_open_detail {
        return;
    }
    emit(role);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn gates_compact_button_and_label_by_phase() {
        assert!(!compact_disabled("idle", true, false, false));
        assert!(compact_disabled("compacting", true, false, true));
        assert!(compact_disabled("idle", false, false, true));
        assert!(compact_disabled("idle", true, true, false));
        assert!(!compact_disabled("idle", true, true, true));
    }
}
