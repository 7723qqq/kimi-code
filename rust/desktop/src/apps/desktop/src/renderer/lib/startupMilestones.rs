//! Port of `apps/desktop/src/renderer/lib/startupMilestones.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/lib/startupMilestones.ts";
pub const TS_LINES: usize = 38;

pub type StartupMilestone = String;

pub struct StartupMilestoneReporter {
    pub report: Box<dyn Fn(&str, Option<&str>)>,
    pub mark_running: Box<dyn Fn()>,
    initialized: bool,
    boot_stage: String,
    ready: bool,
}

impl StartupMilestoneReporter {
    pub fn new(report: Box<dyn Fn(&str, Option<&str>)>, mark_running: Box<dyn Fn()>) -> Self {
        Self { report, mark_running, initialized: false, boot_stage: String::new(), ready: false }
    }

    pub fn on_boot_stage(&self, stage: &str) {
        if !self.ready && !self.initialized {
            (self.report)("boot-stage", Some(stage));
        }
    }

    pub fn set_boot_stage(&mut self, stage: &str) {
        self.boot_stage = stage.to_string();
        self.on_boot_stage(stage);
    }

    pub fn on_initialized_changed(&mut self, value: bool) {
        if self.ready || !value { return; }
        self.ready = true;
        (self.report)("ui-ready", None);
        (self.mark_running)();
    }

    pub fn boot_stage(&self) -> &str {
        &self.boot_stage
    }
}

pub fn report_startup_milestone(report: &dyn Fn(&str, Option<&str>), milestone: &str, stage: Option<&str>) {
    report(milestone, stage);
}

/// `watchStartupMilestones`: reports `boot-stage` while not ready/initialized,
/// then reports `ui-ready` and marks the renderer running once initialized.
pub fn watch_startup_milestones(
    initialized: bool,
    boot_stage: &str,
    ready: &mut bool,
    report: &dyn Fn(&str, Option<&str>),
    mark_running: &dyn Fn(),
) {
    if !*ready && !initialized {
        report_startup_milestone(report, "boot-stage", Some(boot_stage));
    }
    if !*ready && initialized {
        *ready = true;
        report_startup_milestone(report, "ui-ready", None);
        mark_running();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    #[core::prelude::v1::test]
    fn reports_stages_then_ready_once() {
        let events: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
        let e1 = events.clone();
        let e2 = events.clone();
        let mut r = StartupMilestoneReporter::new(
            Box::new(move |m, s| e1.borrow_mut().push(format!("{m}:{}", s.unwrap_or("")))),
            Box::new(move || e2.borrow_mut().push("running".into())),
        );
        r.set_boot_stage("boot-1");
        r.set_boot_stage("boot-2");
        r.on_initialized_changed(false);
        r.on_initialized_changed(true);
        r.set_boot_stage("late");
        r.on_initialized_changed(true);
        assert_eq!(&*events.borrow(), &["boot-stage:boot-1", "boot-stage:boot-2", "ui-ready:", "running"]);
    }
}