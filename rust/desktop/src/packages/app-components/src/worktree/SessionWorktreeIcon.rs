//! Port of `packages/app-components/src/worktree/SessionWorktreeIcon.vue` (37 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/worktree/SessionWorktreeIcon.vue";
pub const TS_LINES: usize = 37;

pub const TS_FUNCTIONS: &[&str] = &["iconName"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub fn icon_name(slashed: bool, remote: bool) -> &'static str {
    if slashed {
        "git-fork-off"
    } else if remote {
        "git-fork-cloud"
    } else {
        "git-fork"
    }
}

pub fn session_worktree_icon_el(slashed: bool, remote: bool, th: Theme) -> Div {
    let glyph = if slashed { "⊘" } else if remote { "☁" } else { "⑂" };
    div()
        .flex_none()
        .text_size(px(12.))
        .text_color(if slashed { th.danger } else if remote { th.accent } else { th.faint })
        .child(glyph)
}


#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionWorktreeIconProps {
    pub size: String,
    pub slashed: bool,
    pub remote: bool,
    pub label: Option<String>,
}

impl Default for SessionWorktreeIconProps {
    fn default() -> Self {
        Self { size: "md".into(), slashed: false, remote: false, label: None }
    }
}

impl SessionWorktreeIconProps {
    pub fn new(size: Option<&str>, slashed: bool, remote: bool, label: Option<&str>) -> Self {
        Self {
            size: match size {
                Some("sm") => "sm".into(),
                Some("lg") => "lg".into(),
                _ => "md".into(),
            },
            slashed,
            remote,
            label: label.map(str::to_string),
        }
    }

    pub fn name(&self) -> &'static str {
        icon_name(self.slashed, self.remote)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn picks_worktree_icon_variant() {
        assert_eq!(icon_name(true, true), "git-fork-off");
        assert_eq!(icon_name(false, true), "git-fork-cloud");
        assert_eq!(icon_name(false, false), "git-fork");
    }
}
