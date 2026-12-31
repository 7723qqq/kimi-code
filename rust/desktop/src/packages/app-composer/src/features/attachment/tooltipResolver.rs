//! Port of packages/app-composer/src/features/attachment/tooltipResolver.ts.

#[derive(Clone, Debug, PartialEq)]
pub struct AttachmentTooltipInfo {
    pub name: String,
    pub path: Option<String>,
    pub size: Option<f64>,
    pub error: Option<String>,
    pub uploading: Option<bool>,
    pub upload_progress: Option<f64>,
    pub file_id: Option<String>,
    pub session_id: Option<String>,
    pub preview_url: Option<String>,
}

pub type AttachmentTooltipResolver = Box<dyn Fn(&str) -> Option<AttachmentTooltipInfo>>;

#[derive(Default)]
pub struct AttachmentTooltipResolverRegistry {
    resolver: Option<AttachmentTooltipResolver>,
    token: u64,
}

pub fn get_attachment_tooltip_resolver<'a>(
    registry: &'a AttachmentTooltipResolverRegistry,
    att_id: &str,
) -> Option<AttachmentTooltipInfo> {
    registry.get(att_id)
}

pub fn set_attachment_tooltip_resolver(
    registry: &mut AttachmentTooltipResolverRegistry,
    resolver: AttachmentTooltipResolver,
) -> u64 {
    registry.set(resolver)
}

impl AttachmentTooltipResolverRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn get(&self, att_id: &str) -> Option<AttachmentTooltipInfo> {
        self.resolver.as_ref().and_then(|resolver| resolver(att_id))
    }

    pub fn set(&mut self, resolver: AttachmentTooltipResolver) -> u64 {
        self.token += 1;
        self.resolver = Some(resolver);
        self.token
    }

    pub fn undo(&mut self, token: u64) -> bool {
        if self.token == token {
            self.resolver = None;
            true
        } else {
            false
        }
    }

    pub fn has_resolver(&self) -> bool {
        self.resolver.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(name: &str) -> AttachmentTooltipInfo {
        AttachmentTooltipInfo {
            name: name.to_string(),
            path: None,
            size: Some(10.0),
            error: None,
            uploading: None,
            upload_progress: None,
            file_id: None,
            session_id: None,
            preview_url: None,
        }
    }

    #[core::prelude::v1::test]
    fn stale_undo_token_does_not_clear_newer_resolver() {
        let mut registry = AttachmentTooltipResolverRegistry::new();
        assert!(registry.get("a1").is_none());
        let first = registry.set(Box::new(|id| (id == "a1").then(|| info("one"))));
        assert_eq!(registry.get("a1").unwrap().name, "one");
        assert!(registry.get("a2").is_none());
        let second = registry.set(Box::new(|id| (id == "a1").then(|| info("two"))));
        assert!(!registry.undo(first));
        assert_eq!(registry.get("a1").unwrap().name, "two");
        assert!(registry.undo(second));
        assert!(!registry.has_resolver());
        assert!(registry.get("a1").is_none());
    }
}