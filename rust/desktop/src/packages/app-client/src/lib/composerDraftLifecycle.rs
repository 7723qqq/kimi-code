//! Port of packages/app-client/src/lib/composerDraftLifecycle.ts (dispatch reset policy).

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttachmentsResetPolicy {
    Clear,
    Preserve,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MentionMenuResetPolicy {
    Close,
    Preserve,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ComposerDispatchResetPolicy {
    pub attachments: AttachmentsResetPolicy,
    pub mention_menu: MentionMenuResetPolicy,
}

pub trait ComposerDispatchResetEffects {
    fn set_text(&mut self, value: &str);
    fn clear_draft(&mut self);
    fn clear_draft_attachments(&mut self);
    fn close_slash_menu(&mut self);
    fn close_mention_menu(&mut self);
    fn collapse(&mut self);
}

pub fn reset_composer_after_dispatch(
    effects: &mut dyn ComposerDispatchResetEffects,
    policy: ComposerDispatchResetPolicy,
) {
    effects.set_text("");
    effects.clear_draft();
    if policy.attachments == AttachmentsResetPolicy::Clear {
        effects.clear_draft_attachments();
    }
    effects.close_slash_menu();
    if policy.mention_menu == MentionMenuResetPolicy::Close {
        effects.close_mention_menu();
    }
    effects.collapse();
}

pub fn persist_composer_draft_snapshot(deleted_tombstone: bool, value: &str) -> String {
    if deleted_tombstone { String::new() } else { value.to_string() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Recorder {
        events: Vec<String>,
        text: String,
    }

    impl ComposerDispatchResetEffects for Recorder {
        fn set_text(&mut self, value: &str) {
            self.text = value.to_string();
            self.events.push(format!("text:{value}"));
        }
        fn clear_draft(&mut self) {
            self.events.push("clearDraft".to_string());
        }
        fn clear_draft_attachments(&mut self) {
            self.events.push("clearAttachments".to_string());
        }
        fn close_slash_menu(&mut self) {
            self.events.push("closeSlash".to_string());
        }
        fn close_mention_menu(&mut self) {
            self.events.push("closeMention".to_string());
        }
        fn collapse(&mut self) {
            self.events.push("collapse".to_string());
        }
    }

    #[core::prelude::v1::test]
    fn applies_attachment_and_mention_policies_in_order() {
        let mut all_clear = Recorder { events: Vec::new(), text: "old".to_string() };
        reset_composer_after_dispatch(
            &mut all_clear,
            ComposerDispatchResetPolicy {
                attachments: AttachmentsResetPolicy::Clear,
                mention_menu: MentionMenuResetPolicy::Close,
            },
        );
        assert_eq!(all_clear.text, "");
        assert_eq!(
            all_clear.events,
            vec![
                "text:",
                "clearDraft",
                "clearAttachments",
                "closeSlash",
                "closeMention",
                "collapse",
            ]
        );
        let mut preserve = Recorder::default();
        reset_composer_after_dispatch(
            &mut preserve,
            ComposerDispatchResetPolicy {
                attachments: AttachmentsResetPolicy::Preserve,
                mention_menu: MentionMenuResetPolicy::Preserve,
            },
        );
        assert_eq!(
            preserve.events,
            vec!["text:", "clearDraft", "closeSlash", "collapse"]
        );
    }
}