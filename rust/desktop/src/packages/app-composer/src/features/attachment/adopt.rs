//! Port of packages/app-composer/src/features/attachment/adopt.ts.

use super::entry::{
    attachment_key_for, ensure_attachment_media_ordinal, new_att_id, AttachmentEntry,
    AttachmentKind,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AttachmentAdoptionAttrs {
    pub att_id: String,
    pub name: String,
    pub kind: AttachmentKind,
}

pub trait AttachmentAdoptionEditor {
    fn get_text(&self) -> String;
    fn get_attachment_entries(&self) -> Vec<AttachmentEntry>;
    fn insert_text_at(&mut self, offset: usize, text: &str);
    fn insert_attachment(&mut self, attrs: AttachmentAdoptionAttrs, pos: Option<usize>);
    fn upsert_attachment_entry(&mut self, entry: AttachmentEntry);
}

pub struct AdoptAttachmentInput {
    pub kind: AttachmentKind,
    pub name: String,
    pub size: Option<f64>,
    pub media_type: Option<String>,
    pub uploading: bool,
    pub file_id: Option<String>,
    pub session_id: Option<String>,
    pub error: Option<String>,
    pub media_name: Option<Box<dyn Fn(i64) -> String>>,
}

pub fn adopt_attachment(
    editor: &mut dyn AttachmentAdoptionEditor,
    input: &AdoptAttachmentInput,
    at: Option<usize>,
) -> String {
    let position = if let Some(at) = at {
        editor.insert_text_at(at, " ");
        at
    } else {
        let text = editor.get_text();
        let mut position = text.encode_utf16().count();
        let last = text.chars().last();
        if position > 0 && !last.map(|ch| ch.is_whitespace()).unwrap_or(false) {
            editor.insert_text_at(position, " ");
            position += 1;
        }
        position
    };

    let att_id = new_att_id();
    let mut entry = AttachmentEntry::new(
        &att_id,
        &attachment_key_for(input.kind, None, &att_id),
        input.kind,
        &input.name,
    );
    entry.size = input.size;
    entry.media_type = input.media_type.clone();
    entry.ref_count = 0.0;
    entry.uploading = input.uploading;
    let existing = editor.get_attachment_entries();
    let mut entry = ensure_attachment_media_ordinal(&entry, &existing);
    let reference_name = match (entry.media_ordinal, input.media_name.as_deref()) {
        (Some(ordinal), Some(media_name)) => media_name(ordinal),
        _ => input.name.clone(),
    };
    editor.insert_attachment(
        AttachmentAdoptionAttrs { att_id: att_id.clone(), name: reference_name, kind: input.kind },
        Some(position),
    );
    if let Some(file_id) = input.file_id.as_ref() {
        entry.file_id = Some(file_id.clone());
    }
    if let Some(session_id) = input.session_id.as_ref() {
        entry.session_id = Some(session_id.clone());
    }
    if let Some(error) = input.error.as_ref() {
        entry.error = Some(error.clone());
    }
    editor.upsert_attachment_entry(entry);
    att_id
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::app_composer::src::features::attachment::entry::{
        AttachmentEntry, AttachmentKind,
    };

    struct FakeEditor {
        text: String,
        inserted_text: Vec<(usize, String)>,
        attachments: Vec<(AttachmentAdoptionAttrs, Option<usize>)>,
        entries: Vec<AttachmentEntry>,
    }

    impl FakeEditor {
        fn new(text: &str) -> Self {
            Self {
                text: text.to_string(),
                inserted_text: Vec::new(),
                attachments: Vec::new(),
                entries: Vec::new(),
            }
        }
    }

    impl AttachmentAdoptionEditor for FakeEditor {
        fn get_text(&self) -> String {
            self.text.clone()
        }
        fn get_attachment_entries(&self) -> Vec<AttachmentEntry> {
            self.entries.clone()
        }
        fn insert_text_at(&mut self, offset: usize, text: &str) {
            self.inserted_text.push((offset, text.to_string()));
        }
        fn insert_attachment(&mut self, attrs: AttachmentAdoptionAttrs, pos: Option<usize>) {
            self.attachments.push((attrs, pos));
        }
        fn upsert_attachment_entry(&mut self, entry: AttachmentEntry) {
            if let Some(existing) = self.entries.iter_mut().find(|e| e.att_id == entry.att_id) {
                *existing = entry;
            } else {
                self.entries.push(entry);
            }
        }
    }

    fn input(kind: AttachmentKind, name: &str) -> AdoptAttachmentInput {
        AdoptAttachmentInput {
            kind,
            name: name.to_string(),
            size: Some(12.0),
            media_type: Some("image/png".to_string()),
            uploading: false,
            file_id: Some("file-1".to_string()),
            session_id: None,
            error: None,
            media_name: None,
        }
    }

    #[core::prelude::v1::test]
    fn inserts_space_at_end_and_assigns_media_ordinal() {
        let mut editor = FakeEditor::new("hello");
        let att_id = adopt_attachment(&mut editor, &input(AttachmentKind::Image, "pic.png"), None);
        assert_eq!(editor.inserted_text, vec![(5, " ".to_string())]);
        assert_eq!(editor.attachments.len(), 1);
        assert_eq!(editor.attachments[0].0.att_id, att_id);
        assert_eq!(editor.attachments[0].0.name, "pic.png");
        assert_eq!(editor.attachments[0].1, Some(6));
        let entry = &editor.entries[0];
        assert_eq!(entry.media_ordinal, Some(1));
        assert_eq!(entry.file_id.as_deref(), Some("file-1"));
    }

    #[core::prelude::v1::test]
    fn uses_media_name_callback_and_explicit_position() {
        fn media_input(kind: AttachmentKind, name: &str) -> AdoptAttachmentInput {
            let mut value = input(kind, name);
            value.media_name = Some(Box::new(|ordinal| format!("[Image #{ordinal}]")));
            value
        }
        let mut editor = FakeEditor::new("x");
        let first_input = media_input(AttachmentKind::Image, "pic.png");
        let second_input = media_input(AttachmentKind::Video, "v.mp4");
        let first_id = adopt_attachment(&mut editor, &first_input, Some(0));
        let second_id = adopt_attachment(&mut editor, &second_input, None);
        assert_ne!(first_id, second_id);
        assert_eq!(editor.inserted_text, vec![(0, " ".to_string()), (1, " ".to_string())]);
        assert_eq!(editor.attachments[0].0.name, "[Image #1]");
        assert_eq!(editor.attachments[1].0.name, "[Image #2]");
        assert_eq!(editor.entries[1].media_ordinal, Some(2));
    }
}