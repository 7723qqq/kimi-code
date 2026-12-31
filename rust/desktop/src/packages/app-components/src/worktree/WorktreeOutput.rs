//! Port of `packages/app-components/src/worktree/WorktreeOutput.vue` (35 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/worktree/WorktreeOutput.vue";
pub const TS_LINES: usize = 35;

pub const TS_FUNCTIONS: &[&str] = &["displayOutput"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Props {
    pub text: String,
}

pub fn display_output(props: &Props) -> &str {
    props.text.as_str()
}

pub fn worktree_output_el(text: &str, th: Theme) -> Div {
    div()
        .rounded(px(7.))
        .border(px(1.))
        .border_color(th.line)
        .bg(th.sunken)
        .px(px(8.))
        .py(px(6.))
        .text_size(px(11.))
        .text_color(th.muted)
        .child(crate::packages::app_markdown::src::markdown::native_code_text(text.to_string(), th, &TextStyle::default(), 11., 17., th.muted))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn returns_output_text_verbatim() {
        let p = Props { text: "Preparing worktree".into() };
        assert_eq!(display_output(&p), "Preparing worktree");
    }
}
