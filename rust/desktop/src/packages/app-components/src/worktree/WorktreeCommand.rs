//! Port of `packages/app-components/src/worktree/WorktreeCommand.vue` (22 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/worktree/WorktreeCommand.vue";
pub const TS_LINES: usize = 22;

pub const TS_FUNCTIONS: &[&str] = &["displayCommand"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Props {
    pub text: String,
}

pub fn display_command(props: &Props) -> &str {
    props.text.as_str()
}

pub fn worktree_command_el(text: &str, th: Theme) -> Div {
    div()
        .rounded(px(7.))
        .bg(th.well)
        .px(px(8.))
        .py(px(4.))
        .text_size(px(11.))
        .text_color(th.text)
        .child(crate::packages::app_markdown::src::markdown::native_code_text(text.to_string(), th, &TextStyle::default(), 11., 17., th.text))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn returns_command_text_verbatim() {
        let p = Props { text: "git worktree add".into() };
        assert_eq!(display_command(&p), "git worktree add");
    }
}
