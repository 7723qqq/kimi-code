//! Port of `packages/app-ui/src/components/ui/ContextRing.vue` (86 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-ui/src/components/ui/ContextRing.vue";
pub const TS_LINES: usize = 86;

pub const TS_FUNCTIONS: &[&str] = &["circumference", "dashArray", "dashOffset"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub const INDETERMINATE_SPAN: f64 = 0.25;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RingGeometry {
    pub r: f64,
    pub stroke: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Props {
    pub pct: f64,
    pub weight: String,
    pub indeterminate: bool,
    pub origin: bool,
}

impl Default for Props {
    fn default() -> Self {
        Self { pct: 0.0, weight: "regular".to_string(), indeterminate: false, origin: false }
    }
}

pub fn ring_geometry(weight: &str) -> RingGeometry {
    if weight == "thin" {
        RingGeometry { r: 9.25, stroke: 1.5 }
    } else {
        RingGeometry { r: 7.0, stroke: 2.5 }
    }
}

pub fn ring_circumference(weight: &str) -> f64 {
    2.0 * std::f64::consts::PI * ring_geometry(weight).r
}

pub fn ring_dash_array(weight: &str, indeterminate: bool) -> String {
    let circumference = ring_circumference(weight);
    if indeterminate {
        format!("{} {}", circumference * INDETERMINATE_SPAN, circumference)
    } else {
        format!("{circumference}")
    }
}

pub fn ring_dash_offset(weight: &str, pct: f64, indeterminate: bool) -> f64 {
    if indeterminate {
        return 0.0;
    }
    let clamped = pct.clamp(0.0, 100.0);
    ring_circumference(weight) * (1.0 - clamped / 100.0)
}

impl Props {
    pub fn geometry(&self) -> RingGeometry {
        ring_geometry(&self.weight)
    }

    pub fn circumference(&self) -> f64 {
        ring_circumference(&self.weight)
    }

    pub fn dash_array(&self) -> String {
        ring_dash_array(&self.weight, self.indeterminate)
    }

    pub fn dash_offset(&self) -> f64 {
        ring_dash_offset(&self.weight, self.pct, self.indeterminate)
    }

    pub fn context_ring_el(&self, content: impl IntoElement) -> AnyElement {
        div()
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .when(self.indeterminate, |el| el.child(gpui::div()))
            .child(content)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn computes_geometry_for_both_weights() {
        assert_eq!(ring_geometry("regular"), RingGeometry { r: 7.0, stroke: 2.5 });
        assert_eq!(ring_geometry("thin"), RingGeometry { r: 9.25, stroke: 1.5 });
        assert_eq!(ring_geometry("unknown"), RingGeometry { r: 7.0, stroke: 2.5 });
    }

    #[core::prelude::v1::test]
    fn computes_dash_array_and_clamped_offset() {
        let props = Props { pct: 150.0, ..Props::default() };
        assert_eq!(props.dash_offset(), 0.0);
        let props = Props { pct: -20.0, ..Props::default() };
        assert_eq!(props.dash_offset(), props.circumference());
        let props = Props { pct: 25.0, weight: "thin".into(), ..Props::default() };
        assert_eq!(props.dash_offset(), props.circumference() * 0.75);
    }

    #[core::prelude::v1::test]
    fn builds_indeterminate_dash_pair() {
        let props = Props { indeterminate: true, weight: "regular".into(), pct: 90.0, origin: false };
        assert_eq!(props.dash_offset(), 0.0);
        assert_eq!(props.dash_array(), format!("{0} {1}", props.circumference() * INDETERMINATE_SPAN, props.circumference()));
    }
}
