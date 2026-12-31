//! Port of `apps/desktop/src/renderer/components/chat/WorkspaceHome.vue` (162 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/components/chat/WorkspaceHome.vue";
pub const TS_LINES: usize = 162;

pub const TS_FUNCTIONS: &[&str] = &["isRemote", "resolvedDirs", "showPrimaryBadge", "showOpenInMenu"];
pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Props {
    pub workspaceName: Option<String>,
    pub workspaceRoot: Option<String>,
    pub workspaceDirs: Vec<String>,
    pub workspaceHostId: Option<String>,
}

pub fn is_remote(props: &Props) -> bool {
    props.workspaceHostId.is_some()
}

pub fn resolved_dirs(props: &Props) -> Vec<&str> {
    if !props.workspaceDirs.is_empty() {
        return props.workspaceDirs.iter().map(String::as_str).collect();
    }
    match props.workspaceRoot.as_deref() {
        Some(root) if !root.is_empty() => vec![root],
        _ => Vec::new(),
    }
}

pub fn show_primary_badge(index: usize, dir_count: usize) -> bool {
    index == 0 && dir_count > 1
}

pub fn show_open_in_menu(props: &Props) -> bool {
    props.workspaceRoot.as_deref().map(|s| !s.is_empty()).unwrap_or(false) && !is_remote(props)
}

pub fn workspace_home_el(props: &Props, th: Theme) -> Div {
    let mut root = div()
        .size_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(8.))
        .child(
            div()
                .text_size(px(18.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(th.text_strong)
                .child(props.workspaceName.clone().unwrap_or_default()),
        );
    for dir in resolved_dirs(props) {
        root = root.child(div().text_size(px(12.)).text_color(th.faint).child(dir.to_string()));
    }
    root
}

fn toggle_terminal_panel(workspace_root: &str, toggle: &mut dyn FnMut(&str)) {
    toggle(workspace_root);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn resolves_workspace_dirs_badges_and_open_in_visibility() {
        let mut p = Props {
            workspaceRoot: Some("/repo".into()),
            ..Default::default()
        };
        assert_eq!(resolved_dirs(&p), vec!["/repo"]);
        assert!(show_open_in_menu(&p));
        assert!(!show_primary_badge(0, 1));
        p.workspaceDirs = vec!["/a".into(), "/b".into()];
        assert_eq!(resolved_dirs(&p), vec!["/a", "/b"]);
        assert!(show_primary_badge(0, 2));
        assert!(!show_primary_badge(1, 2));
        p.workspaceHostId = Some("ssh-1".into());
        assert!(is_remote(&p));
        assert!(!show_open_in_menu(&p));
    }
}
