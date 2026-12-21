//! Port of apps/desktop/src/shared/feedback-diagnostics.ts.

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FeedbackDiagnosticsArchive {
    pub file_name: String,
    pub bytes: Vec<u8>,
}

#[cfg(test)]
mod tests {
    use super::FeedbackDiagnosticsArchive;

    #[core::prelude::v1::test]
    fn holds_archive_bytes() {
        let archive = FeedbackDiagnosticsArchive {
            file_name: "diagnostics.zip".to_string(),
            bytes: vec![1, 2, 3],
        };
        assert_eq!(archive.bytes.len(), 3);
    }
}