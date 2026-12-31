//! Port of packages/app-client/src/composables/useConfirmDialog.ts.
//! Mirrors message-block text assembly and the single-request dialog state
//! machine (superseding, busy guard, checkbox mutation) without Vue refs.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConfirmVariant {
    Primary,
    Danger,
}

impl ConfirmVariant {
    pub fn as_str(self) -> &'static str {
        match self {
            ConfirmVariant::Primary => "primary",
            ConfirmVariant::Danger => "danger",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConfirmCloseReason {
    Confirm,
    Dismiss,
    Superseded,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConfirmResult {
    pub confirmed: bool,
    pub reason: ConfirmCloseReason,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConfirmMessageBlock {
    Text { text: String },
    List { items: Vec<String>, more: Option<String> },
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ConfirmOptions {
    pub title: String,
    pub message: Option<String>,
    pub blocks: Option<Vec<ConfirmMessageBlock>>,
    pub confirm_label: Option<String>,
    pub cancel_label: Option<String>,
    pub variant: Option<ConfirmVariant>,
    pub initial_focus: Option<String>,
    pub hide_cancel: bool,
    pub has_action: bool,
}

pub fn confirm_message_text(
    message: Option<&str>,
    blocks: Option<&[ConfirmMessageBlock]>,
) -> Option<String> {
    if let Some(message) = message {
        return Some(message.to_string());
    }
    let blocks = blocks?;
    let mut text = String::new();
    for block in blocks {
        let part = match block {
            ConfirmMessageBlock::Text { text } => text.clone(),
            ConfirmMessageBlock::List { items, more } => {
                let mut lines: Vec<String> = items.iter().map(|item| format!("• {item}")).collect();
                if let Some(more) = more {
                    lines.push(more.clone());
                }
                lines.join("\n")
            }
        };
        if part.is_empty() {
            continue;
        }
        if !text.is_empty() {
            text.push_str(match block {
                ConfirmMessageBlock::List { .. } => "\n",
                ConfirmMessageBlock::Text { .. } => "\n\n",
            });
        }
        text.push_str(&part);
    }
    Some(text)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfirmCheckbox {
    pub label: String,
    pub checked: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfirmCheckboxResult {
    pub confirmed: bool,
    pub checked: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingConfirm {
    pub seq: u64,
    pub options: ConfirmOptions,
    pub checkbox: Option<ConfirmCheckbox>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OpenConfirmOutcome {
    RejectedBusy,
    Opened {
        seq: u64,
        superseded_seq: Option<u64>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BeginActionOutcome {
    NoRequest,
    Busy,
    NoAction(ConfirmResult),
    RunAction { seq: u64 },
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ConfirmDialogState {
    current: Option<PendingConfirm>,
    busy: bool,
    seq: u64,
}

impl ConfirmDialogState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn current(&self) -> Option<&PendingConfirm> {
        self.current.as_ref()
    }

    pub fn busy(&self) -> bool {
        self.busy
    }

    pub fn open(
        &mut self,
        options: ConfirmOptions,
        checkbox: Option<ConfirmCheckbox>,
    ) -> OpenConfirmOutcome {
        if self.busy {
            return OpenConfirmOutcome::RejectedBusy;
        }
        let superseded_seq = self.current.take().map(|request| request.seq);
        self.seq += 1;
        let seq = self.seq;
        self.current = Some(PendingConfirm {
            seq,
            options,
            checkbox,
        });
        OpenConfirmOutcome::Opened {
            seq,
            superseded_seq,
        }
    }

    pub fn settle(&mut self, ok: bool) -> Option<ConfirmResult> {
        self.settle_with_reason(ok, None)
    }

    pub fn settle_with_reason(
        &mut self,
        ok: bool,
        reason: Option<ConfirmCloseReason>,
    ) -> Option<ConfirmResult> {
        if self.busy {
            return None;
        }
        let _request = self.current.take()?;
        let reason = reason.unwrap_or(if ok {
            ConfirmCloseReason::Confirm
        } else {
            ConfirmCloseReason::Dismiss
        });
        Some(ConfirmResult {
            confirmed: ok,
            reason,
        })
    }

    pub fn begin_action(&mut self) -> BeginActionOutcome {
        let Some(request) = self.current.as_ref() else {
            return BeginActionOutcome::NoRequest;
        };
        if self.busy {
            return BeginActionOutcome::Busy;
        }
        if !request.options.has_action {
            let result = ConfirmResult {
                confirmed: true,
                reason: ConfirmCloseReason::Confirm,
            };
            self.current = None;
            return BeginActionOutcome::NoAction(result);
        }
        let seq = request.seq;
        self.busy = true;
        BeginActionOutcome::RunAction { seq }
    }

    pub fn complete_action_success(&mut self) -> ConfirmResult {
        if self
            .current
            .as_ref()
            .is_some_and(|request| request.seq == self.seq)
        {
            self.current = None;
        }
        self.busy = false;
        ConfirmResult {
            confirmed: true,
            reason: ConfirmCloseReason::Confirm,
        }
    }

    pub fn complete_action_error(&mut self) {
        self.current = None;
        self.busy = false;
    }

    pub fn set_checkbox_checked(&mut self, checked: bool) -> bool {
        if self.busy {
            return false;
        }
        let Some(request) = self.current.as_mut() else {
            return false;
        };
        let Some(checkbox) = request.checkbox.as_mut() else {
            return false;
        };
        checkbox.checked = checked;
        true
    }

    pub fn confirm_with_checkbox_result(&mut self, confirmed: bool) -> ConfirmCheckboxResult {
        let checked = self
            .current
            .as_ref()
            .and_then(|request| request.checkbox.as_ref())
            .map(|checkbox| checkbox.checked)
            .unwrap_or(false);
        ConfirmCheckboxResult { confirmed, checked }
    }

    pub fn confirm(&mut self, options: ConfirmOptions) -> Option<bool> {
        match self.open(options, None) {
            OpenConfirmOutcome::RejectedBusy => Some(false),
            OpenConfirmOutcome::Opened { .. } => None,
        }
    }

    pub fn confirm_with_reason(&mut self, options: ConfirmOptions) -> OpenConfirmOutcome {
        self.open(options, None)
    }

    pub fn confirm_with_checkbox(
        &mut self,
        options: ConfirmOptions,
        checkbox: ConfirmCheckbox,
    ) -> (OpenConfirmOutcome, ConfirmCheckbox) {
        let stored = checkbox.clone();
        let outcome = self.open(options, Some(stored));
        (outcome, checkbox)
    }

    pub fn run_action(
        &mut self,
        action: impl FnOnce() -> Result<(), String>,
    ) -> Result<Option<ConfirmResult>, String> {
        match self.begin_action() {
            BeginActionOutcome::NoRequest | BeginActionOutcome::Busy => Ok(None),
            BeginActionOutcome::NoAction(result) => Ok(Some(result)),
            BeginActionOutcome::RunAction { .. } => match action() {
                Ok(()) => Ok(Some(self.complete_action_success())),
                Err(err) => {
                    self.complete_action_error();
                    Err(err)
                }
            },
        }
    }
}

pub fn register_confirm_surface(
    surfaces: &mut Vec<Box<dyn Fn() -> bool>>,
    is_open: impl Fn() -> bool + 'static,
) {
    surfaces.push(Box::new(is_open));
}

pub fn use_confirm_dialog() -> ConfirmDialogState {
    ConfirmDialogState::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn builds_confirm_message_text() {
        assert_eq!(confirm_message_text(Some("Hi"), None).as_deref(), Some("Hi"));
        assert_eq!(confirm_message_text(None, None), None);
        let blocks = vec![
            ConfirmMessageBlock::Text { text: "Title".into() },
            ConfirmMessageBlock::Text { text: "".into() },
            ConfirmMessageBlock::List {
                items: vec!["a".into(), "b".into()],
                more: Some("+2".into()),
            },
            ConfirmMessageBlock::Text { text: "Tail".into() },
        ];
        assert_eq!(
            confirm_message_text(None, Some(&blocks)).as_deref(),
            Some("Title\n• a\n• b\n+2\n\nTail")
        );
    }

    #[core::prelude::v1::test]
    fn supersedes_existing_request_and_rejects_when_busy() {
        let mut state = ConfirmDialogState::new();
        let options = ConfirmOptions {
            title: "Delete".into(),
            has_action: true,
            ..Default::default()
        };
        let OpenConfirmOutcome::Opened { seq, superseded_seq } = state.open(options.clone(), None) else {
            panic!("expected open");
        };
        assert_eq!(seq, 1);
        assert_eq!(superseded_seq, None);
        let OpenConfirmOutcome::Opened { seq: next, superseded_seq } = state.open(options.clone(), None) else {
            panic!("expected open");
        };
        assert_eq!(next, 2);
        assert_eq!(superseded_seq, Some(1));
        assert_eq!(state.begin_action(), BeginActionOutcome::RunAction { seq: 2 });
        assert_eq!(state.open(options, None), OpenConfirmOutcome::RejectedBusy);
        assert_eq!(state.complete_action_success().reason, ConfirmCloseReason::Confirm);
        assert!(!state.busy());
        assert!(state.current().is_none());
    }

    #[core::prelude::v1::test]
    fn handles_plain_confirm_checkbox_and_cancel_reasons() {
        let mut state = ConfirmDialogState::new();
        let mut options = ConfirmOptions {
            title: "T".into(),
            ..Default::default()
        };
        state.open(options.clone(), Some(ConfirmCheckbox { label: "Remember".into(), checked: false }));
        assert!(state.set_checkbox_checked(true));
        assert_eq!(
            state.confirm_with_checkbox_result(true),
            super::ConfirmCheckboxResult { confirmed: true, checked: true }
        );
        assert_eq!(state.settle(true).unwrap().reason, ConfirmCloseReason::Confirm);
        assert_eq!(state.settle(false), None);

        options.has_action = false;
        state.open(options, None);
        assert!(matches!(state.begin_action(), BeginActionOutcome::NoAction(_)));

        state.open(ConfirmOptions::default(), None);
        let result = state.settle(false).unwrap();
        assert_eq!(result.reason, ConfirmCloseReason::Dismiss);
        assert!(!result.confirmed);
    }
}