#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ComposerPlaceholderRect {
    pub left: f64,
    pub top: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ComposerPlaceholderBox {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaceholderLane {
    Inline,
    Block,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlaceholderPrefixStyle {
    pub lane: PlaceholderLane,
    pub margin_right: f64,
    pub margin_bottom: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ComposerPlaceholderLayout {
    pub left: f64,
    pub top: f64,
    pub max_width: f64,
}

pub fn composer_placeholder_anchor(
    paragraph: ComposerPlaceholderRect,
    prefix: Option<ComposerPlaceholderBox>,
    style: Option<PlaceholderPrefixStyle>,
) -> ComposerPlaceholderRect {
    let (Some(prefix), Some(style)) = (prefix, style) else {
        return ComposerPlaceholderRect { left: paragraph.left, top: paragraph.top };
    };
    match style.lane {
        PlaceholderLane::Inline => ComposerPlaceholderRect {
            left: prefix.right + style.margin_right,
            top: paragraph.top,
        },
        PlaceholderLane::Block => ComposerPlaceholderRect {
            left: paragraph.left,
            top: prefix.bottom + style.margin_bottom,
        },
    }
}

pub fn command_argument_placeholder_anchor(
    caret: ComposerPlaceholderBox,
    line_height: f64,
) -> ComposerPlaceholderRect {
    let caret_height = caret.bottom - caret.top;
    if !line_height.is_finite() || line_height <= caret_height {
        return ComposerPlaceholderRect { left: caret.left, top: caret.top };
    }
    ComposerPlaceholderRect {
        left: caret.left,
        top: caret.top - (line_height - caret_height) / 2.0,
    }
}

pub fn is_empty_composer_doc(child_count: usize, first_child_content_size: usize) -> bool {
    child_count == 1 && first_child_content_size == 0
}

pub fn build_composer_placeholder_overlay(
    anchor: ComposerPlaceholderRect,
    host: ComposerPlaceholderRect,
    scroll: ComposerPlaceholderRect,
    client_width: f64,
    text: &str,
) -> (ComposerPlaceholderLayout, String) {
    (
        composer_placeholder_layout(anchor, host, scroll, client_width),
        text.to_string(),
    )
}

pub fn set_composer_placeholder_overlay_text(overlay: &mut (ComposerPlaceholderLayout, String), text: &str) {
    overlay.1 = text.to_string();
}

pub fn composer_placeholder_layout(
    anchor: ComposerPlaceholderRect,
    host: ComposerPlaceholderRect,
    scroll: ComposerPlaceholderRect,
    client_width: f64,
) -> ComposerPlaceholderLayout {
    let left = anchor.left - host.left + scroll.left;
    let top = anchor.top - host.top + scroll.top;
    ComposerPlaceholderLayout {
        left,
        top,
        max_width: (scroll.left + client_width - left).max(0.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn anchors_inline_and_block_prefixes() {
        let paragraph = ComposerPlaceholderRect { left: 10.0, top: 20.0 };
        let prefix = ComposerPlaceholderBox { left: 4.0, top: 16.0, right: 30.0, bottom: 36.0 };
        let inline = PlaceholderPrefixStyle { lane: PlaceholderLane::Inline, margin_right: 6.0, margin_bottom: 2.0 };
        assert_eq!(composer_placeholder_anchor(paragraph, Some(prefix), Some(inline)), ComposerPlaceholderRect { left: 36.0, top: 20.0 });
        let block = PlaceholderPrefixStyle { lane: PlaceholderLane::Block, margin_right: 6.0, margin_bottom: 2.0 };
        assert_eq!(composer_placeholder_anchor(paragraph, Some(prefix), Some(block)), ComposerPlaceholderRect { left: 10.0, top: 38.0 });
        assert_eq!(composer_placeholder_anchor(paragraph, None, Some(inline)), paragraph);
    }

    #[core::prelude::v1::test]
    fn centers_command_placeholder_in_caret_line() {
        let caret = ComposerPlaceholderBox { left: 5.0, top: 10.0, right: 6.0, bottom: 30.0 };
        assert_eq!(command_argument_placeholder_anchor(caret, 24.0), ComposerPlaceholderRect { left: 5.0, top: 8.0 });
        assert_eq!(command_argument_placeholder_anchor(caret, 20.0), ComposerPlaceholderRect { left: 5.0, top: 10.0 });
        assert_eq!(command_argument_placeholder_anchor(caret, f64::NAN), ComposerPlaceholderRect { left: 5.0, top: 10.0 });
    }

    #[core::prelude::v1::test]
    fn computes_overlay_layout_and_empty_doc() {
        let layout = composer_placeholder_layout(
            ComposerPlaceholderRect { left: 120.0, top: 80.0 },
            ComposerPlaceholderRect { left: 100.0, top: 50.0 },
            ComposerPlaceholderRect { left: 30.0, top: 10.0 },
            200.0,
        );
        assert_eq!(layout, super::ComposerPlaceholderLayout { left: 50.0, top: 40.0, max_width: 180.0 });
        assert!(is_empty_composer_doc(1, 0));
        assert!(!is_empty_composer_doc(1, 3));
        assert!(!is_empty_composer_doc(2, 0));
    }
}