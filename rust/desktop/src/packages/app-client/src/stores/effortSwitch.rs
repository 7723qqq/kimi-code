//! Port of packages/app-client/src/stores/effortSwitch.ts (pure pending state).

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EffortSwitchAction {
    Continue,
    Cancel,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EffortSwitchSessionType {
    Old,
    New,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EffortSwitchConfirmRequest {
    pub from_effort: String,
    pub to_effort: String,
    pub session_type: EffortSwitchSessionType,
    pub hint: Option<String>,
    pub warning: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingEffortSwitch {
    pub request: EffortSwitchConfirmRequest,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EffortSwitchState {
    pending: Option<PendingEffortSwitch>,
}

impl EffortSwitchState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn pending(&self) -> Option<&PendingEffortSwitch> {
        self.pending.as_ref()
    }

    pub fn request_confirm(&mut self, request: EffortSwitchConfirmRequest) -> Option<EffortSwitchAction> {
        let previous = self.pending.replace(PendingEffortSwitch { request });
        previous.map(|_| EffortSwitchAction::Cancel)
    }

    pub fn settle(&mut self, _action: EffortSwitchAction) -> Option<EffortSwitchConfirmRequest> {
        self.pending.take().map(|pending| pending.request)
    }

    pub fn reset_for_test(&mut self) {
        self.pending = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(to: &str) -> EffortSwitchConfirmRequest {
        EffortSwitchConfirmRequest {
            from_effort: "low".to_string(),
            to_effort: to.to_string(),
            session_type: EffortSwitchSessionType::New,
            hint: None,
            warning: None,
        }
    }

    #[core::prelude::v1::test]
    fn replaces_pending_with_cancel_and_settles_once() {
        let mut state = EffortSwitchState::new();
        assert_eq!(state.request_confirm(request("high")), None);
        assert_eq!(state.pending().unwrap().request.to_effort, "high");
        assert_eq!(state.request_confirm(request("max")), Some(EffortSwitchAction::Cancel));
        assert_eq!(state.pending().unwrap().request.to_effort, "max");
        let settled = state.settle(EffortSwitchAction::Continue).unwrap();
        assert_eq!(settled.to_effort, "max");
        assert!(state.settle(EffortSwitchAction::Cancel).is_none());
        state.request_confirm(request("low"));
        state.reset_for_test();
        assert!(state.pending().is_none());
    }
}