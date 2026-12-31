//! Port of packages/app-client/src/lib/draftRestore.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::Value;

pub const TS_SOURCE: &str = "packages/app-client/src/lib/draftRestore.ts";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RecoveredSendDraft {
    pub text: String,
    pub attachments: Option<Vec<Value>>,
    pub restore_entries: Option<Vec<Value>>,
    pub snapshot: Option<Value>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DraftRestoreOutcome {
    InPlace,
    Persisted,
    KeptInHistory,
}

impl DraftRestoreOutcome {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::InPlace => "in-place",
            Self::Persisted => "persisted",
            Self::KeptInHistory => "kept-in-history",
        }
    }
}

/// Abstract view of the TS `DraftRestoreComposer` + deps.
pub trait DraftRestoreDeps {
    fn active_session_id(&self) -> Option<&str>;
    /// `None` when no composer is mounted.
    fn composer(&mut self) -> Option<&mut dyn DraftRestoreComposer>;
    fn persist_draft(
        &mut self,
        sid: Option<&str>,
        value: &str,
        entries: &[Value],
        snapshot: Option<&Value>,
    );
    fn has_persisted_draft(&self, sid: Option<&str>) -> bool;
}

#[derive(Clone, Debug, Default)]
pub struct DesktopDraftRestoreDeps {
    pub active_session: Option<String>,
    pub drafts: std::collections::BTreeMap<Option<String>, String>,
}

impl DraftRestoreDeps for DesktopDraftRestoreDeps {
    fn active_session_id(&self) -> Option<&str> { self.active_session.as_deref() }
    fn composer(&mut self) -> Option<&mut dyn DraftRestoreComposer> { None }
    fn persist_draft(&mut self, sid: Option<&str>, value: &str, _entries: &[Value], _snapshot: Option<&Value>) {
        self.drafts.insert(sid.map(str::to_string), value.to_string());
    }
    fn has_persisted_draft(&self, sid: Option<&str>) -> bool {
        self.drafts.contains_key(&sid.map(str::to_string))
    }
}

pub trait DraftRestoreComposer {
    fn is_composer_empty(&self) -> bool;
    fn load_recovered_draft(&mut self, draft: &RecoveredSendDraft) -> bool;
}

pub fn restore_send_draft_at_origin(
    origin_sid: Option<&str>,
    draft: &RecoveredSendDraft,
    deps: &mut dyn DraftRestoreDeps,
) -> DraftRestoreOutcome {
    let is_active = deps.active_session_id() == origin_sid;
    if is_active {
        let load_result = match deps.composer() {
            None => None,
            Some(composer) => {
                if !composer.is_composer_empty() {
                    return DraftRestoreOutcome::KeptInHistory;
                }
                Some(composer.load_recovered_draft(draft))
            }
        };
        if let Some(loaded) = load_result {
            if loaded {
                return DraftRestoreOutcome::InPlace;
            }
        }
    }
    if deps.has_persisted_draft(origin_sid) {
        return DraftRestoreOutcome::KeptInHistory;
    }
    deps.persist_draft(
        origin_sid,
        &draft.text,
        draft.restore_entries.as_deref().unwrap_or(&[]),
        draft.snapshot.as_ref(),
    );
    DraftRestoreOutcome::Persisted
}

fn persisted_draft_present(draft_text: Option<&str>, has_attachments: bool, has_snapshot: bool) -> bool {
    draft_text.map(|s| !s.is_empty()).unwrap_or(false) || has_attachments || has_snapshot
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Composer {
        empty: bool,
        loaded: bool,
    }
    impl DraftRestoreComposer for Composer {
        fn is_composer_empty(&self) -> bool {
            self.empty
        }
        fn load_recovered_draft(&mut self, _draft: &RecoveredSendDraft) -> bool {
            self.loaded
        }
    }

    struct Deps {
        active: Option<String>,
        composer: Option<Composer>,
        persisted: bool,
        persist_calls: usize,
    }
    impl DraftRestoreDeps for Deps {
        fn active_session_id(&self) -> Option<&str> {
            self.active.as_deref()
        }
        fn composer(&mut self) -> Option<&mut dyn DraftRestoreComposer> {
            self.composer.as_mut().map(|c| c as &mut dyn DraftRestoreComposer)
        }
        fn persist_draft(&mut self, _sid: Option<&str>, _value: &str, _entries: &[Value], _s: Option<&Value>) {
            self.persist_calls += 1;
        }
        fn has_persisted_draft(&self, _sid: Option<&str>) -> bool {
            self.persisted
        }
    }

    #[core::prelude::v1::test]
    fn outcomes_follow_ts_branch_order() {
        let draft = RecoveredSendDraft {
            text: "hi".into(),
            ..Default::default()
        };
        let mut deps = Deps {
            active: Some("s1".into()),
            composer: Some(Composer { empty: true, loaded: true }),
            persisted: false,
            persist_calls: 0,
        };
        assert_eq!(
            restore_send_draft_at_origin(Some("s1"), &draft, &mut deps),
            DraftRestoreOutcome::InPlace
        );
        let mut deps = Deps {
            active: Some("s1".into()),
            composer: Some(Composer { empty: false, loaded: true }),
            persisted: false,
            persist_calls: 0,
        };
        assert_eq!(
            restore_send_draft_at_origin(Some("s1"), &draft, &mut deps),
            DraftRestoreOutcome::KeptInHistory
        );
        let mut deps = Deps {
            active: Some("s2".into()),
            composer: None,
            persisted: false,
            persist_calls: 0,
        };
        assert_eq!(
            restore_send_draft_at_origin(Some("s1"), &draft, &mut deps),
            DraftRestoreOutcome::Persisted
        );
        assert_eq!(deps.persist_calls, 1);
        deps.persisted = true;
        assert_eq!(
            restore_send_draft_at_origin(Some("s1"), &draft, &mut deps),
            DraftRestoreOutcome::KeptInHistory
        );
    }
}