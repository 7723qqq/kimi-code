//! Port of `apps/desktop/src/renderer/composables/useStartupPopup.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/composables/useStartupPopup.ts";
pub const TS_LINES: usize = 40;

pub const TS_FUNCTIONS: &[&str] = &["useStartupPopup"];

pub struct StartupPopupCandidate {
    pub kind: String,
    pub show_during_onboarding: bool,
    pub evaluate: Box<dyn FnMut() -> Result<bool, String>>,
    pub show: Box<dyn FnMut()>,
}

impl StartupPopupCandidate {
    pub fn new(
        kind: impl Into<String>,
        show_during_onboarding: bool,
        evaluate: impl FnMut() -> Result<bool, String> + 'static,
        show: impl FnMut() + 'static,
    ) -> Self {
        Self {
            kind: kind.into(),
            show_during_onboarding,
            evaluate: Box::new(evaluate),
            show: Box::new(show),
        }
    }
}

pub struct StartupPopupController {
    candidates: Vec<StartupPopupCandidate>,
    decided: bool,
}

impl StartupPopupController {
    pub fn new(candidates: Vec<StartupPopupCandidate>) -> Self {
        Self { candidates, decided: false }
    }

    pub fn decided(&self) -> bool {
        self.decided
    }

    pub fn decide(&mut self, ready: bool, onboarding: bool) -> Option<String> {
        self.on_ready(ready, onboarding)
    }

    /// Mirrors the immediate `watch(deps.ready, ...)`: once ready for the first
    /// time, evaluate all eligible candidates, show the first truthy one, and
    /// never decide again.
    pub fn on_ready(&mut self, ready: bool, onboarding: bool) -> Option<String> {
        if !ready || self.decided {
            return None;
        }
        self.decided = true;
        let eligible: Vec<usize> = self
            .candidates
            .iter()
            .enumerate()
            .filter(|(_, candidate)| !onboarding || candidate.show_during_onboarding)
            .map(|(index, _)| index)
            .collect();
        let mut results: Vec<bool> = Vec::with_capacity(eligible.len());
        for index in &eligible {
            let result = (self.candidates[*index].evaluate)().unwrap_or(false);
            results.push(result);
        }
        for (slot, index) in eligible.iter().enumerate() {
            if results[slot] {
                let candidate = &mut self.candidates[*index];
                (candidate.show)();
                return Some(candidate.kind.clone());
            }
        }
        None
    }
}

pub fn use_startup_popup(candidates: Vec<StartupPopupCandidate>) -> StartupPopupController {
    StartupPopupController::new(candidates)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    #[core::prelude::v1::test]
    fn decides_once_when_ready_and_shows_first_truthy_candidate() {
        let log = Rc::new(RefCell::new(Vec::<String>::new()));
        let eval_log = log.clone();
        let show_log = log.clone();
        let mut controller = StartupPopupController::new(vec![
            StartupPopupCandidate::new("announcement", false, {
                let log = eval_log.clone();
                move || {
                    log.borrow_mut().push("eval:announcement".into());
                    Ok(false)
                }
            }, {
                let log = show_log.clone();
                move || log.borrow_mut().push("show:announcement".into())
            }),
            StartupPopupCandidate::new("quota", true, {
                let log = eval_log.clone();
                move || {
                    log.borrow_mut().push("eval:quota".into());
                    Err("fail".into())
                }
            }, {
                let log = show_log.clone();
                move || log.borrow_mut().push("show:quota".into())
            }),
            StartupPopupCandidate::new("survey", false, {
                let log = eval_log.clone();
                move || {
                    log.borrow_mut().push("eval:survey".into());
                    Ok(true)
                }
            }, {
                let log = show_log.clone();
                move || log.borrow_mut().push("show:survey".into())
            }),
        ]);
        assert_eq!(controller.on_ready(false, false), None);
        assert!(!controller.decided());
        assert_eq!(controller.on_ready(true, false), Some("survey".into()));
        assert!(controller.decided());
        assert_eq!(controller.on_ready(true, false), None);
        assert_eq!(
            *log.borrow(),
            vec!["eval:announcement", "eval:quota", "eval:survey", "show:survey"]
        );
    }

    #[core::prelude::v1::test]
    fn onboarding_only_considers_candidates_opted_in() {
        let shown = Rc::new(RefCell::new(Vec::<String>::new()));
        let s1 = shown.clone();
        let s2 = shown.clone();
        let mut controller = StartupPopupController::new(vec![
            StartupPopupCandidate::new("announcement", false, || Ok(true), move || s1.borrow_mut().push("announcement".into())),
            StartupPopupCandidate::new("welcome", true, || Ok(true), move || s2.borrow_mut().push("welcome".into())),
        ]);
        assert_eq!(controller.on_ready(true, true), Some("welcome".into()));
        assert_eq!(*shown.borrow(), vec!["welcome"]);
    }
}
