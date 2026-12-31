pub const COMPOSER_LINK_SCHEME: &str = "kimi-code-composer://";
pub const ATTACHMENT_LINK_BASE: &str = "kimi-code-composer://attachments/";

pub fn doc_text(text: &str) -> String {
    text.to_string()
}

pub fn normalized_doc_text(text: &str) -> String {
    text.trim_start().to_string()
}

pub fn may_start_with_slash_command(text: &str) -> bool {
    let trimmed = text.trim_start();
    trimmed.starts_with('/') || (trimmed.starts_with('[') && trimmed.contains(ATTACHMENT_LINK_BASE))
}

#[cfg(test)]
mod tests {
    use super::may_start_with_slash_command;

    #[core::prelude::v1::test]
    fn detects_slash_and_attachment_commands() {
        assert!(may_start_with_slash_command("  /help"));
        assert!(may_start_with_slash_command("[file](kimi-code-composer://attachments/1)"));
        assert!(!may_start_with_slash_command("hello /world"));
        assert!(!may_start_with_slash_command("[file](https://example.com)"));
    }
}