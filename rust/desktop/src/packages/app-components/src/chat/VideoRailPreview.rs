//! Port of `packages/app-components/src/chat/VideoRailPreview.vue` (26 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_components::src::chat::useVideoRailPreview::VideoRailPreviewState;
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/VideoRailPreview.vue";
pub const TS_LINES: usize = 26;

pub const TS_FUNCTIONS: &[&str] = &["initPreview"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub fileId: String,
    pub sessionId: String,
}

pub fn init_preview(props: &Props) -> VideoRailPreviewState {
    let session = (!props.sessionId.is_empty()).then_some(props.sessionId.as_str());
    VideoRailPreviewState::new(&props.fileId, session)
}

pub fn video_rail_preview_el(label: &str, th: Theme) -> Div {
    div()
        .rounded(px(8.))
        .border(px(1.))
        .border_color(th.line)
        .bg(th.sunken)
        .px(px(10.))
        .py(px(6.))
        .text_size(px(11.))
        .text_color(th.muted)
        .child(label.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn initializes_video_rail_preview_state_from_props() {
        let props = Props { fileId: "f1".into(), sessionId: "s1".into() };
        let state = init_preview(&props);
        assert_eq!(state.file_id, "f1");
        assert_eq!(state.session_id.as_deref(), Some("s1"));
    }
}
