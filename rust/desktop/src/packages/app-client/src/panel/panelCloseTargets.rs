#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PanelCloseAction {
    Close,
    Others,
    Right,
    All,
}

pub trait PanelTabLike {
    fn id(&self) -> &str;
}

pub fn panel_close_targets<'a, T: PanelTabLike>(
    tabs: &'a [T],
    action: PanelCloseAction,
    id: Option<&str>,
) -> Vec<&'a T> {
    if action == PanelCloseAction::All {
        return tabs.iter().collect();
    }
    let Some(index) = id.and_then(|id| tabs.iter().position(|tab| tab.id() == id)) else {
        return Vec::new();
    };
    match action {
        PanelCloseAction::Close => vec![&tabs[index]],
        PanelCloseAction::Right => tabs[index + 1..].iter().collect(),
        PanelCloseAction::Others => tabs
            .iter()
            .enumerate()
            .filter(|(i, tab)| *i != index && tab.id() != tabs[index].id())
            .map(|(_, tab)| tab)
            .collect(),
        PanelCloseAction::All => tabs.iter().collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Tab(&'static str);
    impl PanelTabLike for Tab {
        fn id(&self) -> &str {
            self.0
        }
    }

    #[core::prelude::v1::test]
    fn selects_tabs_for_each_close_action() {
        let tabs = vec![Tab("a"), Tab("b"), Tab("c"), Tab("d")];
        let ids = |action, id| -> Vec<&str> {
            panel_close_targets(&tabs, action, id).into_iter().map(|t| t.id()).collect()
        };
        assert_eq!(ids(PanelCloseAction::Close, Some("b")), vec!["b"]);
        assert_eq!(ids(PanelCloseAction::Right, Some("b")), vec!["c", "d"]);
        assert_eq!(ids(PanelCloseAction::Others, Some("b")), vec!["a", "c", "d"]);
        assert_eq!(ids(PanelCloseAction::All, Some("b")), vec!["a", "b", "c", "d"]);
        assert!(ids(PanelCloseAction::Close, Some("missing")).is_empty());
        assert!(ids(PanelCloseAction::Close, None).is_empty());
    }
}