//! Port of `packages/app-client/src/lib/commandPrompt.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use crate::packages::app_composer::src::features::attachment::entry::AttachmentEntry;
use crate::packages::app_composer::src::model::snapshot::{
    ComposerBrowserInput, ComposerDocumentSnapshot,
};
use crate::packages::app_core::src::browserReference::{BrowserCapture, BrowserReference};
use serde_json::Value;

pub const TS_SOURCE: &str = "packages/app-client/src/lib/commandPrompt.ts";
pub const TS_LINES: usize = 25;

pub trait CommandPromptModel {
    type Doc: Clone;
    type Pos: Clone;
    fn composer_snapshot_document(&self, snapshot: &ComposerDocumentSnapshot) -> Self::Doc;
    fn doc_to_text(&self, doc: &Self::Doc) -> String;
    fn text_offset_to_pos(&self, doc: &Self::Doc, offset: usize) -> Self::Pos;
    fn cut(&self, doc: &Self::Doc, pos: Self::Pos) -> Self::Doc;
    fn create_composer_snapshot(
        &self,
        doc: Self::Doc,
        attachments: &[AttachmentEntry],
        attachment_order: &[String],
        references: &[BrowserReference],
        captures: &[BrowserCapture],
    ) -> ComposerDocumentSnapshot;
    fn composer_display_text(&self, snapshot: &ComposerDocumentSnapshot) -> String;
}

#[derive(Clone, Debug, PartialEq)]
pub struct CommandPromptContent {
    pub text: String,
    pub attachments: Vec<AttachmentEntry>,
    pub snapshot: Option<ComposerDocumentSnapshot>,
}

pub fn command_prefix(cmd: &str) -> &str {
    let bytes = cmd.as_bytes();
    if !cmd.starts_with('/') || bytes.len() < 2 {
        return "";
    }
    let end = cmd[1..].find(char::is_whitespace).map(|i| i + 1).unwrap_or(cmd.len());
    if end <= 1 { "" } else { &cmd[..end] }
}

pub fn command_prompt_content<M: CommandPromptModel>(
    model: &M,
    cmd: &str,
    attachments: &[AttachmentEntry],
    snapshot: Option<&ComposerDocumentSnapshot>,
) -> Result<CommandPromptContent, String> {
    let command = command_prefix(cmd);
    let text = cmd[command.len()..].trim().to_string();
    let Some(snapshot) = snapshot else {
        return Ok(CommandPromptContent { text, attachments: attachments.to_vec(), snapshot: None });
    };
    let doc = model.composer_snapshot_document(snapshot);
    let original = model.doc_to_text(&doc);
    let leading = original.chars().count() - original.trim_start().chars().count();
    let cmd_chars: Vec<char> = command.chars().collect();
    let original_chars: Vec<char> = original.chars().collect();
    let prefix_matches = leading + cmd_chars.len() <= original_chars.len()
        && original_chars[leading..leading + cmd_chars.len()] == cmd_chars[..];
    if !prefix_matches {
        return Err("Command snapshot prefix does not match".to_string());
    }
    let argument: String = original_chars[leading + cmd_chars.len()..].iter().collect();
    let argument_trim = argument.chars().count() - argument.trim_start().chars().count();
    let offset = leading + cmd_chars.len() + argument_trim;
    let pos = model.text_offset_to_pos(&doc, offset);
    let argument_doc = model.cut(&doc, pos);
    let browser = ComposerBrowserInput {
        references: snapshot.browserReferences.clone(),
        captures: snapshot.browserCaptures.clone(),
    };
    let saved = model.create_composer_snapshot(
        argument_doc,
        &snapshot.attachments,
        &snapshot.attachmentOrder,
        &browser.references,
        &browser.captures,
    );
    Ok(CommandPromptContent { text, attachments: attachments.to_vec(), snapshot: Some(saved) })
}

pub fn command_argument_text<M: CommandPromptModel>(
    model: &M,
    cmd: &str,
    snapshot: Option<&ComposerDocumentSnapshot>,
) -> Result<String, String> {
    let with_refs = snapshot.filter(|s| !s.browserReferences.is_empty());
    let content = command_prompt_content(model, cmd, &[], with_refs)?;
    match content.snapshot {
        None => Ok(content.text),
        Some(saved) => Ok(model.composer_display_text(&saved).trim().to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct MockModel;
    impl CommandPromptModel for MockModel {
        type Doc = String;
        type Pos = usize;
        fn composer_snapshot_document(&self, snapshot: &ComposerDocumentSnapshot) -> String {
            snapshot.doc.text.clone()
        }
        fn doc_to_text(&self, doc: &String) -> String { doc.clone() }
        fn text_offset_to_pos(&self, _: &String, offset: usize) -> usize { offset }
        fn cut(&self, doc: &String, pos: usize) -> String { doc.chars().skip(pos).collect() }
        fn create_composer_snapshot(&self, doc: String, attachments: &[AttachmentEntry], _: &[String], references: &[BrowserReference], captures: &[BrowserCapture]) -> ComposerDocumentSnapshot {
            ComposerDocumentSnapshot {
                doc: crate::packages::app_composer::src::model::snapshot::ComposerNodeJson { r#type: "doc".into(), attrs: Value::Null, content: Value::Null, text: doc },
                attachments: attachments.to_vec(),
                browserReferences: references.to_vec(),
                browserCaptures: captures.to_vec(),
                ..Default::default()
            }
        }
        fn composer_display_text(&self, snapshot: &ComposerDocumentSnapshot) -> String { snapshot.doc.text.clone() }
    }

    #[core::prelude::v1::test]
    fn extracts_command_text_and_slices_snapshot_prefix() {
        let model = MockModel;
        assert_eq!(command_prefix("/compact now"), "/compact");
        assert_eq!(command_prefix("/"), "");
        let plain = command_prompt_content(&model, "/compact   arg  ", &[], None).unwrap();
        assert_eq!(plain.text, "arg");
        assert!(plain.snapshot.is_none());
        let snap = ComposerDocumentSnapshot {
            doc: crate::packages::app_composer::src::model::snapshot::ComposerNodeJson { r#type: "doc".into(), attrs: Value::Null, content: Value::Null, text: "  /compact   arg  ".into() },
            ..Default::default()
        };
        let content = command_prompt_content(&model, "/compact arg", &[], Some(&snap)).unwrap();
        assert_eq!(content.text, "arg");
        assert_eq!(content.snapshot.unwrap().doc.text, "arg  ");
        assert_eq!(command_argument_text(&model, "/compact arg", Some(&snap)).unwrap(), "arg");
        let bad = ComposerDocumentSnapshot {
            doc: crate::packages::app_composer::src::model::snapshot::ComposerNodeJson { text: "hello".into(), ..Default::default() },
            ..Default::default()
        };
        assert_eq!(command_prompt_content(&model, "/compact arg", &[], Some(&bad)).unwrap_err(), "Command snapshot prefix does not match");
    }
}