//! Port of `packages/app-client/src/lib/workspaceModeActions.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-client/src/lib/workspaceModeActions.ts";
pub const TS_LINES: usize = 22;

pub const TS_FUNCTIONS: &[&str] = &["workspaceModeActions"];

pub trait ModeStore {
    fn set_plan_mode(&mut self, on: bool);
    fn toggle_plan_mode(&mut self);
    fn set_swarm_mode(&mut self, on: bool);
    fn toggle_swarm_mode(&mut self);
    fn set_tower_mode(&mut self, on: bool);
    fn toggle_tower_mode(&mut self);
    fn enable_swarm_mode(&mut self);
    fn set_goal_mode(&mut self, on: bool);
    fn toggle_goal_mode(&mut self);
}

#[derive(Clone, Debug, Default)]
pub struct DesktopModeStore {
    pub plan: bool,
    pub swarm: bool,
    pub tower: bool,
    pub goal: bool,
}

impl ModeStore for DesktopModeStore {
    fn set_plan_mode(&mut self, on: bool) { self.plan = on; }
    fn toggle_plan_mode(&mut self) { self.plan = !self.plan; }
    fn set_swarm_mode(&mut self, on: bool) { self.swarm = on; }
    fn toggle_swarm_mode(&mut self) { self.swarm = !self.swarm; }
    fn set_tower_mode(&mut self, on: bool) { self.tower = on; }
    fn toggle_tower_mode(&mut self) { self.tower = !self.tower; }
    fn enable_swarm_mode(&mut self) { self.swarm = true; }
    fn set_goal_mode(&mut self, on: bool) { self.goal = on; }
    fn toggle_goal_mode(&mut self) { self.goal = !self.goal; }
}

pub trait GoalStore {
    fn create_goal(&mut self, objective: &str);
    fn control_goal(&mut self, action: &str);
    fn edit_goal_objective(&mut self, objective: &str);
}

#[derive(Clone, Debug, Default)]
pub struct DesktopGoalStore {
    pub last_objective: Option<String>,
    pub last_action: Option<String>,
}

impl GoalStore for DesktopGoalStore {
    fn create_goal(&mut self, objective: &str) {
        self.last_objective = Some(objective.to_string());
    }
    fn control_goal(&mut self, action: &str) {
        self.last_action = Some(action.to_string());
    }
    fn edit_goal_objective(&mut self, objective: &str) {
        self.last_objective = Some(objective.to_string());
    }
}

pub struct WorkspaceModeActions<'a> {
    pub mode: &'a mut dyn ModeStore,
    pub goal: &'a mut dyn GoalStore,
}

impl<'a> WorkspaceModeActions<'a> {
    pub fn new(mode: &'a mut dyn ModeStore, goal: &'a mut dyn GoalStore) -> Self {
        Self { mode, goal }
    }

    pub fn set_plan_mode(&mut self, on: bool) {
        self.mode.set_plan_mode(on);
    }
    pub fn toggle_plan_mode(&mut self) {
        self.mode.toggle_plan_mode();
    }
    pub fn set_swarm_mode(&mut self, on: bool) {
        self.mode.set_swarm_mode(on);
    }
    pub fn toggle_swarm_mode(&mut self) {
        self.mode.toggle_swarm_mode();
    }
    pub fn set_tower_mode(&mut self, on: bool) {
        self.mode.set_tower_mode(on);
    }
    pub fn toggle_tower_mode(&mut self) {
        self.mode.toggle_tower_mode();
    }
    pub fn enable_swarm_mode(&mut self) {
        self.mode.enable_swarm_mode();
    }
    pub fn set_goal_mode(&mut self, on: bool) {
        self.mode.set_goal_mode(on);
    }
    pub fn toggle_goal_mode(&mut self) {
        self.mode.toggle_goal_mode();
    }
    pub fn create_goal(&mut self, objective: &str) {
        self.goal.create_goal(objective);
    }
    pub fn control_goal(&mut self, action: &str) {
        self.goal.control_goal(action);
    }
    pub fn edit_goal_objective(&mut self, objective: &str) {
        self.goal.edit_goal_objective(objective);
    }
}

#[cfg(test)]
mod tests {
    use super::{GoalStore, ModeStore, WorkspaceModeActions};

    #[derive(Default)]
    struct Modes(Vec<String>);
    impl ModeStore for Modes {
        fn set_plan_mode(&mut self, _on: bool) { self.0.push("setPlan".into()); }
        fn toggle_plan_mode(&mut self) { self.0.push("togglePlan".into()); }
        fn set_swarm_mode(&mut self, _on: bool) { self.0.push("setSwarm".into()); }
        fn toggle_swarm_mode(&mut self) { self.0.push("toggleSwarm".into()); }
        fn set_tower_mode(&mut self, _on: bool) { self.0.push("setTower".into()); }
        fn toggle_tower_mode(&mut self) { self.0.push("toggleTower".into()); }
        fn enable_swarm_mode(&mut self) { self.0.push("enableSwarm".into()); }
        fn set_goal_mode(&mut self, _on: bool) { self.0.push("setGoal".into()); }
        fn toggle_goal_mode(&mut self) { self.0.push("toggleGoal".into()); }
    }
    #[derive(Default)]
    struct Goals(Vec<String>);
    impl GoalStore for Goals {
        fn create_goal(&mut self, o: &str) { self.0.push(format!("create:{o}")); }
        fn control_goal(&mut self, a: &str) { self.0.push(format!("control:{a}")); }
        fn edit_goal_objective(&mut self, o: &str) { self.0.push(format!("edit:{o}")); }
    }

    #[test]
    fn forwards_all_mode_and_goal_actions() {
        let mut modes = Modes::default();
        let mut goals = Goals::default();
        {
            let mut a = WorkspaceModeActions::new(&mut modes, &mut goals);
            a.toggle_plan_mode();
            a.enable_swarm_mode();
            a.create_goal("ship it");
        }
        assert_eq!(modes.0, vec!["togglePlan", "enableSwarm"]);
        assert_eq!(goals.0, vec!["create:ship it"]);
    }
}