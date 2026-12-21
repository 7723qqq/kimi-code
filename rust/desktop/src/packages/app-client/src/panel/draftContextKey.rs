pub const DRAFT_CONTEXT_KEY_PREFIX: &str = "__draft__:";

#[cfg(test)]
mod tests {
    use super::DRAFT_CONTEXT_KEY_PREFIX;

    #[core::prelude::v1::test]
    fn exposes_draft_context_prefix() {
        assert_eq!(DRAFT_CONTEXT_KEY_PREFIX, "__draft__:");
    }
}