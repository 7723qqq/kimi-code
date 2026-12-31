//! Port of `packages/app-components/src/worktree/CreatePicker.vue` (168 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/worktree/CreatePicker.vue";
pub const TS_LINES: usize = 168;

pub const TS_FUNCTIONS: &[&str] = &["place"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub const VIEWPORT_MARGIN: f64 = 8.0;
pub const ANCHOR_GAP: f64 = 4.0;
pub const ALIGN_MARGIN: f64 = 16.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PickerPlacement {
    pub up: bool,
    pub align_right: bool,
    pub max_height: Option<f64>,
}

pub fn place(
    rect_left: f64,
    rect_right: f64,
    rect_top: f64,
    rect_bottom: f64,
    port_top: f64,
    port_bottom: f64,
    inner_width: f64,
    panel_width: Option<f64>,
) -> PickerPlacement {
    let below = port_bottom - rect_bottom - ANCHOR_GAP - VIEWPORT_MARGIN;
    let above = rect_top - port_top - ANCHOR_GAP - VIEWPORT_MARGIN;
    let up = below < 200.0 && above > below;
    let available = (if up { above } else { below }).floor();
    let max_height = (available > 0.0).then_some(available);
    let align_right = panel_width
        .is_some_and(|w| rect_left + w > inner_width - ALIGN_MARGIN && rect_right >= w);
    PickerPlacement { up, align_right, max_height }
}

pub fn create_picker_el(
    label: &str,
    open: bool,
    th: Theme,
    panel: Option<AnyElement>,
) -> Div {
    let mut root = div().flex().flex_col().gap(px(4.)).child(
        div()
            .rounded(px(8.))
            .border(px(1.))
            .border_color(if open { th.accent } else { th.line })
            .bg(th.surface)
            .px(px(8.))
            .py(px(4.))
            .text_size(px(12.))
            .text_color(th.text)
            .child(label.to_string()),
    );
    if open {
        if let Some(p) = panel {
            root = root.child(p);
        }
    }
    root
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CreatePickerProps {
    pub label: String,
    pub popup: String,
    pub panel_label: String,
    pub chip_class: String,
    pub panel_class: String,
    pub panel_width: Option<f64>,
    pub active_descendant: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CreatePickerEvent {
    PanelKeydown {
        key: String,
        shift_key: bool,
        default_prevented: bool,
    },
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CreatePickerRect {
    pub left: f64,
    pub right: f64,
    pub top: f64,
    pub bottom: f64,
}

#[derive(Clone, Debug)]
pub struct CreatePickerState {
    pub props: CreatePickerProps,
    pub open: bool,
    pub anchor_present: bool,
    pub panel_present: bool,
    pub trigger_present: bool,
    pub up: bool,
    pub align_right: bool,
    pub max_height: Option<f64>,
    pub listeners_attached: bool,
    pub pending_focus_trigger: bool,
    pub pending_focus_panel: bool,
    pub events: Vec<CreatePickerEvent>,
}

impl Default for CreatePickerState {
    fn default() -> Self {
        Self::new(CreatePickerProps::default())
    }
}

impl CreatePickerState {
    pub fn new(props: CreatePickerProps) -> Self {
        Self {
            props,
            open: false,
            anchor_present: true,
            panel_present: true,
            trigger_present: true,
            up: false,
            align_right: false,
            max_height: None,
            listeners_attached: false,
            pending_focus_trigger: false,
            pending_focus_panel: false,
            events: Vec::new(),
        }
    }

    pub fn sync_props(&mut self, props: CreatePickerProps) {
        self.props = props;
    }

    pub fn panel_style(&self) -> Vec<(String, String)> {
        let mut style = Vec::new();
        if let Some(max_height) = self.max_height {
            style.push(("maxHeight".into(), format!("{max_height}px")));
        }
        style.push((
            "transformOrigin".into(),
            format!(
                "{} {}",
                if self.up { "bottom" } else { "top" },
                if self.align_right { "right" } else { "left" }
            ),
        ));
        if self.up {
            style.push(("--menu-pop-shift".into(), "var(--space-05)".into()));
        }
        style
    }

    pub fn place(&mut self, anchor: CreatePickerRect, port_top: f64, port_bottom: f64, inner_width: f64) -> bool {
        if !self.anchor_present {
            return false;
        }
        let placement = place(
            anchor.left,
            anchor.right,
            anchor.top,
            anchor.bottom,
            port_top,
            port_bottom,
            inner_width,
            self.props.panel_width,
        );
        self.up = placement.up;
        self.align_right = placement.align_right;
        self.max_height = placement.max_height;
        true
    }

    pub fn listen(&mut self, active: bool) -> bool {
        if self.listeners_attached == active {
            return false;
        }
        self.listeners_attached = active;
        true
    }

    pub fn on_pointer_down(&mut self, inside_anchor: bool) -> bool {
        if inside_anchor || !self.anchor_present {
            return false;
        }
        self.close(false);
        true
    }

    pub fn on_keydown(&mut self, key: &str, default_prevented: bool) -> bool {
        if key != "Escape" || default_prevented {
            return false;
        }
        self.close(true);
        true
    }

    pub fn toggle(&mut self, anchor: CreatePickerRect, port_top: f64, port_bottom: f64, inner_width: f64) -> bool {
        if self.open {
            self.close(false);
            return false;
        }
        self.place(anchor, port_top, port_bottom, inner_width);
        self.open = true;
        self.listen(true);
        true
    }

    pub fn close(&mut self, focus_trigger: bool) -> bool {
        if !self.open {
            return false;
        }
        self.open = false;
        self.listen(false);
        if focus_trigger && self.trigger_present {
            self.pending_focus_trigger = true;
        }
        true
    }

    pub fn focus_panel(&mut self) -> bool {
        if !self.panel_present {
            return false;
        }
        self.pending_focus_panel = true;
        true
    }

    pub fn on_scope_dispose(&mut self) {
        self.listen(false);
    }

    pub fn emit_panel_keydown(&mut self, key: &str, shift_key: bool, default_prevented: bool) {
        self.events.push(CreatePickerEvent::PanelKeydown {
            key: key.to_string(),
            shift_key,
            default_prevented,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn flips_upward_and_right_aligns_near_viewport_edges() {
        let p = place(700.0, 780.0, 500.0, 530.0, 0.0, 600.0, 800.0, Some(320.0));
        assert!(p.up);
        assert!(p.align_right);
        assert_eq!(p.max_height, Some(488.0));
    }
}
