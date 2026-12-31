//! Port of `packages/app-components/src/chat/AuthMedia.vue` (130 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_components::src::chat::useResolvedMedia::{
    ResolvedMediaSource, ResolvedMediaStatus,
};
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/AuthMedia.vue";
pub const TS_LINES: usize = 130;

pub const TS_FUNCTIONS: &[&str] = &["fallbackIcon", "isResolving", "shouldShowFallback"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub url: String,
    pub kind: String,
    pub alt: String,
    pub fileId: String,
    pub sessionId: String,
    pub mediaClass: String,
    pub controls: bool,
    pub muted: bool,
}

pub fn media_source(props: &Props) -> ResolvedMediaSource {
    ResolvedMediaSource {
        url: props.url.clone(),
        file_id: (!props.fileId.is_empty()).then(|| props.fileId.clone()),
        session_id: (!props.sessionId.is_empty()).then(|| props.sessionId.clone()),
    }
}

pub fn fallback_icon(kind: &str) -> &'static str {
    if kind == "audio" {
        "volume-off"
    } else {
        "image-off"
    }
}

pub fn should_show_fallback(status: ResolvedMediaStatus) -> bool {
    status == ResolvedMediaStatus::Error
}

pub fn is_resolving(kind: &str, status: ResolvedMediaStatus) -> bool {
    kind != "audio" && status != ResolvedMediaStatus::Ready
}

pub fn auth_media_el(kind: &str, alt: &str, status: ResolvedMediaStatus, th: Theme) -> Div {
    let text = if should_show_fallback(status) {
        fallback_icon(kind).to_string()
    } else if !alt.is_empty() {
        alt.to_string()
    } else {
        kind.to_string()
    };
    div()
        .rounded(px(8.))
        .border(px(1.))
        .border_color(th.line)
        .bg(th.sunken)
        .px(px(10.))
        .py(px(8.))
        .text_size(px(11.))
        .text_color(if should_show_fallback(status) { th.faint } else { th.muted })
        .child(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn maps_media_kind_and_status_to_fallback_and_shimmer() {
        assert_eq!(fallback_icon("audio"), "volume-off");
        assert_eq!(fallback_icon("video"), "image-off");
        assert_eq!(fallback_icon("image"), "image-off");
        assert!(should_show_fallback(ResolvedMediaStatus::Error));
        assert!(!should_show_fallback(ResolvedMediaStatus::Ready));
        assert!(is_resolving("image", ResolvedMediaStatus::Loading));
        assert!(!is_resolving("image", ResolvedMediaStatus::Ready));
        assert!(!is_resolving("audio", ResolvedMediaStatus::Loading));
    }
}
