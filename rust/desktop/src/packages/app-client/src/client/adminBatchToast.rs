#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionAdminBatchDirection {
    Archive,
    Restore,
}

impl SessionAdminBatchDirection {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Archive => "archive",
            Self::Restore => "restore",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionAdminBatchOutcome {
    pub ok_ids: Vec<String>,
    pub succeeded: usize,
    pub failed: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdminBatchToastPlan {
    pub direction: SessionAdminBatchDirection,
    pub ids: Vec<String>,
    pub succeeded: usize,
    pub failed: usize,
}

pub fn plan_admin_batch_toast(
    direction: SessionAdminBatchDirection,
    outcome: &SessionAdminBatchOutcome,
) -> Option<AdminBatchToastPlan> {
    if outcome.succeeded == 0 {
        return None;
    }
    Some(AdminBatchToastPlan {
        direction,
        ids: outcome.ok_ids.clone(),
        succeeded: outcome.succeeded,
        failed: outcome.failed,
    })
}

pub fn undo_batch_direction_of(direction: SessionAdminBatchDirection) -> SessionAdminBatchDirection {
    match direction {
        SessionAdminBatchDirection::Archive => SessionAdminBatchDirection::Restore,
        SessionAdminBatchDirection::Restore => SessionAdminBatchDirection::Archive,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn plans_toast_only_when_something_succeeded() {
        let none = SessionAdminBatchOutcome { ok_ids: vec![], succeeded: 0, failed: 2 };
        assert!(plan_admin_batch_toast(SessionAdminBatchDirection::Archive, &none).is_none());
        let some = SessionAdminBatchOutcome {
            ok_ids: vec!["a".to_string(), "b".to_string()],
            succeeded: 2,
            failed: 1,
        };
        let plan = plan_admin_batch_toast(SessionAdminBatchDirection::Archive, &some).unwrap();
        assert_eq!(plan.direction, SessionAdminBatchDirection::Archive);
        assert_eq!(plan.ids, vec!["a", "b"]);
        assert_eq!(plan.failed, 1);
    }

    #[core::prelude::v1::test]
    fn toggles_undo_direction() {
        assert_eq!(undo_batch_direction_of(SessionAdminBatchDirection::Archive), SessionAdminBatchDirection::Restore);
        assert_eq!(undo_batch_direction_of(SessionAdminBatchDirection::Restore), SessionAdminBatchDirection::Archive);
    }
}