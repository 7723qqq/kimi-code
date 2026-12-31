//! Port of `apps/desktop/src/renderer/components/mobile/MobileProjectsView.vue` (212 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/components/mobile/MobileProjectsView.vue";
pub const TS_LINES: usize = 212;

pub const TS_FUNCTIONS: &[&str] = &["filterProjectGroups", "sessionCountOf"];
pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub fn mobile_projects_view_el(names: &[String], th: Theme) -> Div {
    let mut list = div().flex().flex_col().gap(px(6.)).p(px(12.));
    for name in names {
        list = list.child(
            div()
                .rounded(px(8.))
                .bg(th.surface)
                .px(px(10.))
                .py(px(8.))
                .text_size(px(12.))
                .text_color(th.text)
                .child(name.clone()),
        );
    }
    list
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub groups: Vec<Value>,
}

pub fn filter_project_groups(groups: &[Value], query: &str) -> Vec<Value> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return groups.to_vec();
    }
    groups
        .iter()
        .filter(|g| {
            let ws = g.get("workspace");
            let name = ws.and_then(|w| w.get("name")).and_then(Value::as_str).unwrap_or("");
            let root = ws.and_then(|w| w.get("root")).and_then(Value::as_str).unwrap_or("");
            name.to_lowercase().contains(&q) || root.to_lowercase().contains(&q)
        })
        .cloned()
        .collect()
}

pub fn session_count_of(group: &Value) -> u64 {
    group
        .get("workspace")
        .and_then(|w| w.get("sessionCount"))
        .and_then(Value::as_u64)
        .unwrap_or_else(|| {
            group
                .get("sessions")
                .and_then(Value::as_array)
                .map(|arr| arr.len() as u64)
                .unwrap_or(0)
        })
}


#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MobileProjectsViewEvent {
    OpenProject(String),
    Menu(String),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MobileProjectsViewState {
    pub props: Props,
    pub query: String,
    pub events: Vec<MobileProjectsViewEvent>,
}

impl MobileProjectsViewState {
    pub fn set_query(&mut self, query: &str) {
        self.query = query.to_string();
    }

    pub fn visible_groups(&self) -> Vec<Value> {
        filter_project_groups(&self.props.groups, &self.query)
    }

    pub fn session_count(&self, group: &Value) -> u64 {
        session_count_of(group)
    }

    pub fn on_open_project(&mut self, workspace_id: &str) {
        self.events
            .push(MobileProjectsViewEvent::OpenProject(workspace_id.to_string()));
    }

    pub fn on_menu(&mut self, workspace_id: &str) {
        self.events.push(MobileProjectsViewEvent::Menu(workspace_id.to_string()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn filters_projects_by_name_or_root_and_counts_sessions() {
        let g1 = json!({ "workspace": { "name": "Kimi", "root": "/work/kimi", "sessionCount": 9 }, "sessions": [{}] });
        let g2 = json!({ "workspace": { "name": "Docs", "root": "/work/docs" }, "sessions": [{}, {}] });
        let groups = vec![g1.clone(), g2.clone()];
        assert_eq!(filter_project_groups(&groups, "  ").len(), 2);
        assert_eq!(filter_project_groups(&groups, "DOCS").len(), 1);
        assert_eq!(filter_project_groups(&groups, "/work/kimi").len(), 1);
        assert_eq!(session_count_of(&g1), 9);
        assert_eq!(session_count_of(&g2), 2);
    }
}
