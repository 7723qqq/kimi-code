//! Port of `apps/desktop/src/renderer/components/mobile/MobileSessionGroup.vue` (125 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/components/mobile/MobileSessionGroup.vue";
pub const TS_LINES: usize = 125;

pub const TS_FUNCTIONS: &[&str] = &["visibleItems", "canExpand", "canCollapse"];
pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub group: Value,
    pub items: Vec<Value>,
    pub displayLimit: usize,
    pub activeId: String,
    pub collapsed: bool,
}

pub fn visible_items(items: &[Value], display_limit: usize, active_id: &str) -> Vec<Value> {
    let mut head: Vec<Value> = items.iter().take(display_limit).cloned().collect();
    if !active_id.is_empty()
        && !head
            .iter()
            .any(|s| s.get("id").and_then(Value::as_str) == Some(active_id))
    {
        if let Some(active) = items
            .iter()
            .find(|s| s.get("id").and_then(Value::as_str) == Some(active_id))
        {
            head.push(active.clone());
        }
    }
    head
}

pub fn can_expand(item_count: usize, display_limit: usize, has_more: bool, loading_more: bool) -> bool {
    item_count > display_limit || has_more || loading_more
}

pub fn can_collapse(display_limit: usize, initial_count: usize) -> bool {
    display_limit > initial_count
}

pub fn mobile_session_group_el(title: &str, rows: Vec<AnyElement>, collapsed: bool, th: Theme) -> Div {
    let mut group = div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(div().px(px(12.)).py(px(4.)).text_size(px(11.)).font_weight(FontWeight::MEDIUM).text_color(th.faint).child(title.to_string()));
    if !collapsed {
        for r in rows {
            group = group.child(r);
        }
    }
    group
}


#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MobileSessionGroupEvent {
    Toggle,
    CreateInWorkspace(String),
    MenuProject(String),
    Select(String),
    SessionMenu(String),
    Expand,
    Collapse,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MobileSessionGroupState {
    pub props: Props,
    pub events: Vec<MobileSessionGroupEvent>,
}

impl MobileSessionGroupState {
    pub fn workspace_id(&self) -> String {
        self.props
            .group
            .get("workspace")
            .and_then(|workspace| workspace.get("id"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string()
    }

    pub fn visible_items(&self) -> Vec<Value> {
        visible_items(&self.props.items, self.props.displayLimit, &self.props.activeId)
    }

    pub fn can_expand(&self) -> bool {
        let has_more = self
            .props
            .group
            .get("hasMore")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let loading_more = self
            .props
            .group
            .get("loadingMore")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        can_expand(self.props.items.len(), self.props.displayLimit, has_more, loading_more)
    }

    pub fn can_collapse(&self) -> bool {
        let initial = self
            .props
            .group
            .get("initialCount")
            .and_then(Value::as_u64)
            .unwrap_or(0) as usize;
        can_collapse(self.props.displayLimit, initial)
    }

    pub fn on_toggle(&mut self) {
        self.events.push(MobileSessionGroupEvent::Toggle);
    }

    pub fn on_create_in_workspace(&mut self) {
        self.events
            .push(MobileSessionGroupEvent::CreateInWorkspace(self.workspace_id()));
    }

    pub fn on_menu_project(&mut self) {
        self.events
            .push(MobileSessionGroupEvent::MenuProject(self.workspace_id()));
    }

    pub fn on_select(&mut self, session_id: &str) {
        self.events
            .push(MobileSessionGroupEvent::Select(session_id.to_string()));
    }

    pub fn on_session_menu(&mut self, session_id: &str) {
        self.events
            .push(MobileSessionGroupEvent::SessionMenu(session_id.to_string()));
    }

    pub fn on_expand(&mut self) {
        self.events.push(MobileSessionGroupEvent::Expand);
    }

    pub fn on_collapse(&mut self) {
        self.events.push(MobileSessionGroupEvent::Collapse);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn pins_active_session_and_computes_expand_collapse() {
        let items = vec![
            json!({ "id": "1" }),
            json!({ "id": "2" }),
            json!({ "id": "3" }),
        ];
        let vis = visible_items(&items, 1, "3");
        assert_eq!(vis.len(), 2);
        assert_eq!(vis[1]["id"], "3");
        assert!(can_expand(3, 1, false, false));
        assert!(can_expand(1, 1, true, false));
        assert!(!can_expand(1, 1, false, false));
        assert!(can_collapse(5, 3));
        assert!(!can_collapse(3, 3));
    }
}
