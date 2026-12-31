//! Port of `packages/app-components/src/composer/browserReferences.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

pub const TS_SOURCE: &str = "packages/app-components/src/composer/browserReferences.ts";
pub const TS_LINES: usize = 65;
pub const COMPOSER_BROWSER_REFERENCE_HOST_KEY: &str = "symbol:composer-browser-reference-host";

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BrowserCaptureRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrowserReference {
    pub id: String,
    pub capture_id: String,
    pub comment: Option<String>,
    pub include_screenshot: Option<bool>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrowserReferenceScreenshotState {
    Uploading,
    Failed,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserCaptureResource {
    pub capture: crate::packages::app_core::src::lib::browserReference::BrowserCapture,
    pub anchor: Option<BrowserCaptureRect>,
    pub asset_id: Option<String>,
    pub thumbnail: Option<String>,
    pub size: Option<f64>,
}

pub trait BrowserReferenceComposerTarget {
    fn accept(
        &mut self,
        resource: BrowserCaptureResource,
        comment: &str,
        bookmark: &str,
        aborted: &dyn Fn() -> bool,
        include_screenshot: Option<bool>,
    ) -> bool;
}

pub trait ComposerBrowserReferenceHost {
    fn begin_pick(&mut self, browser_id: &str, context_target_id: Option<&str>);
    fn is_picking(&self, browser_id: &str) -> bool;
    fn cancel_pick(&mut self, browser_id: &str);
    fn locate(&mut self, capture: &crate::packages::app_core::src::lib::browserReference::BrowserCapture) -> bool;
}

#[derive(Default)]
pub struct DesktopComposerBrowserReferenceHost {
    pub picking: std::collections::BTreeSet<String>,
}

impl ComposerBrowserReferenceHost for DesktopComposerBrowserReferenceHost {
    fn begin_pick(&mut self, browser_id: &str, _context_target_id: Option<&str>) {
        self.picking.insert(browser_id.to_string());
    }
    fn is_picking(&self, browser_id: &str) -> bool { self.picking.contains(browser_id) }
    fn cancel_pick(&mut self, browser_id: &str) { self.picking.remove(browser_id); }
    fn locate(&mut self, _capture: &crate::packages::app_core::src::lib::browserReference::BrowserCapture) -> bool { false }
}

pub fn use_composer_browser_reference_host(
    host: Option<&mut dyn ComposerBrowserReferenceHost>,
) -> Option<&mut dyn ComposerBrowserReferenceHost> {
    host
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrowserReferenceEditResult {
    pub comment: String,
    pub locate: bool,
    pub retry_screenshot: Option<bool>,
    pub include_screenshot: Option<bool>,
}

pub fn browser_reference_anchor(rect: Option<BrowserCaptureRect>) -> Option<BrowserCaptureRect> {
    rect.map(|r| BrowserCaptureRect { x: r.x.max(0.0), y: r.y.max(0.0), width: r.width, height: r.height })
}

pub fn browser_mention_reference(capture_id: &str, references: &[BrowserReference], id: &str) -> BrowserReference {
    let latest = references.iter().rev().find(|entry| entry.capture_id == capture_id);
    BrowserReference {
        id: id.to_string(),
        capture_id: capture_id.to_string(),
        comment: latest.and_then(|e| e.comment.clone()),
        include_screenshot: latest.and_then(|e| e.include_screenshot),
    }
}

pub trait ComposerSelectionEditor {
    fn dom_is_connected(&self) -> bool;
    fn restore_selection_bookmark(&mut self, bookmark: &str) -> bool;
    fn text_length(&self) -> usize;
    fn set_selection_range(&mut self, from: usize, to: usize);
}

pub fn restore_browser_capture_bookmark(editor: &mut dyn ComposerSelectionEditor, bookmark: &str, aborted: bool) -> bool {
    if aborted || !editor.dom_is_connected() {
        return false;
    }
    if !editor.restore_selection_bookmark(bookmark) {
        let end = editor.text_length();
        editor.set_selection_range(end, end);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn builds_mention_reference_from_latest() {
        let refs = vec![
            BrowserReference { id: "1".into(), capture_id: "c".into(), comment: Some("old".into()), include_screenshot: Some(true) },
            BrowserReference { id: "2".into(), capture_id: "c".into(), comment: Some("new".into()), include_screenshot: Some(false) },
            BrowserReference { id: "3".into(), capture_id: "x".into(), comment: None, include_screenshot: None },
        ];
        let r = browser_mention_reference("c", &refs, "4");
        assert_eq!(r.id, "4");
        assert_eq!(r.comment.as_deref(), Some("new"));
        assert_eq!(r.include_screenshot, Some(false));
        let missing = browser_mention_reference("none", &refs, "5");
        assert!(missing.comment.is_none());
    }

    #[core::prelude::v1::test]
    fn anchors_and_bookmarks() {
        let a = browser_reference_anchor(Some(BrowserCaptureRect { x: -5.0, y: 2.0, width: 10.0, height: 20.0 })).unwrap();
        assert_eq!(a.x, 0.0);
        assert_eq!(browser_reference_anchor(None), None);
        struct Editor { connected: bool, restored: bool, range: (usize, usize) }
        impl ComposerSelectionEditor for Editor {
            fn dom_is_connected(&self) -> bool { self.connected }
            fn restore_selection_bookmark(&mut self, _: &str) -> bool { self.restored }
            fn text_length(&self) -> usize { 12 }
            fn set_selection_range(&mut self, from: usize, to: usize) { self.range = (from, to); }
        }
        let mut ed = Editor { connected: true, restored: false, range: (0, 0) };
        assert!(restore_browser_capture_bookmark(&mut ed, "b", false));
        assert_eq!(ed.range, (12, 12));
        assert!(!restore_browser_capture_bookmark(&mut ed, "b", true));
        ed.connected = false;
        assert!(!restore_browser_capture_bookmark(&mut ed, "b", false));
    }
}