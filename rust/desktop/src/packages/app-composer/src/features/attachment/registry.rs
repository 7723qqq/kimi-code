//! Port of `packages/app-composer/src/features/attachment/registry.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

pub const TS_SOURCE: &str = "packages/app-composer/src/features/attachment/registry.ts";
pub const TS_LINES: usize = 27;

pub use crate::packages::app_composer::src::features::attachment::entry::*;

pub trait AttachmentDoc {
    fn visit_attachment_nodes(&self, visit: &mut dyn FnMut(&str) -> bool);
}

pub fn ordered_doc_attachments(doc: &impl AttachmentDoc) -> Vec<String> {
    let mut seen: Vec<String> = Vec::new();
    let mut ordered: Vec<String> = Vec::new();
    doc.visit_attachment_nodes(&mut |att_id: &str| {
        if !seen.iter().any(|s| s == att_id) {
            seen.push(att_id.to_string());
            ordered.push(att_id.to_string());
        }
        false
    });
    ordered
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Doc(Vec<&'static str>);
    impl AttachmentDoc for Doc {
        fn visit_attachment_nodes(&self, visit: &mut dyn FnMut(&str) -> bool) {
            for id in &self.0 {
                visit(id);
            }
        }
    }

    #[core::prelude::v1::test]
    fn dedupes_in_document_order() {
        let doc = Doc(vec!["a", "b", "a", "c", "b"]);
        assert_eq!(ordered_doc_attachments(&doc), vec!["a", "b", "c"]);
    }
}