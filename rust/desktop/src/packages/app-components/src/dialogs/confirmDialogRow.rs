//! Port of packages/app-components/src/dialogs/confirmDialogRow.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConfirmDialogRowTone {
    Muted,
    Warning,
    Danger,
    Success,
}

impl ConfirmDialogRowTone {
    pub fn as_str(self) -> &'static str {
        match self {
            ConfirmDialogRowTone::Muted => "muted",
            ConfirmDialogRowTone::Warning => "warning",
            ConfirmDialogRowTone::Danger => "danger",
            ConfirmDialogRowTone::Success => "success",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ConfirmDialogRow {
    pub key: Option<String>,
    pub icon: String,
    pub text: String,
    pub tone: Option<ConfirmDialogRowTone>,
    pub trailing: Option<String>,
    pub spinning: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConfirmDialogCancelSource {
    Button,
    Dismiss,
}

impl ConfirmDialogCancelSource {
    pub fn as_str(self) -> &'static str {
        match self {
            ConfirmDialogCancelSource::Button => "button",
            ConfirmDialogCancelSource::Dismiss => "dismiss",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn exposes_dialog_row_defaults_and_tone_names() {
        let row = ConfirmDialogRow::default();
        assert_eq!(row.key, None);
        assert!(!row.spinning);
        assert_eq!(ConfirmDialogRowTone::Danger.as_str(), "danger");
        assert_eq!(ConfirmDialogRowTone::Success.as_str(), "success");
        assert_eq!(ConfirmDialogCancelSource::Button.as_str(), "button");
        assert_eq!(ConfirmDialogCancelSource::Dismiss.as_str(), "dismiss");
    }
}