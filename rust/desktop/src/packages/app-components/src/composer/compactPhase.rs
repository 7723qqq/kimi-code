//! Port of packages/app-components/src/composer/compactPhase.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompactPhase {
    Idle,
    Queued,
    Compacting,
}

pub fn resolve_compact_phase(compaction_status: Option<&str>, queued_kinds: &[&str]) -> CompactPhase {
    if compaction_status == Some("running") {
        return CompactPhase::Compacting;
    }
    if queued_kinds.iter().any(|kind| *kind == "compact") {
        return CompactPhase::Queued;
    }
    CompactPhase::Idle
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn resolves_compaction_phase() {
        assert_eq!(resolve_compact_phase(Some("running"), &["compact"]), CompactPhase::Compacting);
        assert_eq!(resolve_compact_phase(Some("done"), &["prompt", "compact"]), CompactPhase::Queued);
        assert_eq!(resolve_compact_phase(None, &["prompt"]), CompactPhase::Idle);
    }
}