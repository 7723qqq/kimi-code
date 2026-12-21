#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DraftPromotion {
    pub workspace_id: String,
    pub session_id: String,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct DraftPromotionState {
    current: Option<DraftPromotion>,
}

impl DraftPromotionState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn mark_draft_promotion(&mut self, promotion: DraftPromotion) {
        self.current = Some(promotion);
    }

    pub fn consume_draft_promotion_on_session_change(&mut self, id: Option<&str>) {
        if let Some(current) = &self.current {
            if Some(current.session_id.as_str()) != id {
                self.current = None;
            }
        }
    }

    pub fn get_draft_promotion(&self) -> Option<&DraftPromotion> {
        self.current.as_ref()
    }

    pub fn reset_draft_promotion(&mut self) {
        self.current = None;
    }
}

thread_local! {
    static GLOBAL_DRAFT_PROMOTION: std::cell::RefCell<DraftPromotionState> =
        std::cell::RefCell::new(DraftPromotionState::new());
}

pub fn mark_draft_promotion_global(promotion: DraftPromotion) {
    GLOBAL_DRAFT_PROMOTION.with(|state| state.borrow_mut().mark_draft_promotion(promotion));
}

pub fn consume_draft_promotion_on_session_change_global(id: Option<&str>) {
    GLOBAL_DRAFT_PROMOTION.with(|state| state.borrow_mut().consume_draft_promotion_on_session_change(id));
}

pub fn get_draft_promotion_global() -> Option<DraftPromotion> {
    GLOBAL_DRAFT_PROMOTION.with(|state| state.borrow().get_draft_promotion().cloned())
}

pub fn reset_draft_promotion_global() {
    GLOBAL_DRAFT_PROMOTION.with(|state| state.borrow_mut().reset_draft_promotion());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn keeps_promotion_only_while_session_id_matches() {
        let mut state = DraftPromotionState::new();
        let promotion = DraftPromotion { workspace_id: "w1".to_string(), session_id: "s1".to_string() };
        state.mark_draft_promotion(promotion.clone());
        state.consume_draft_promotion_on_session_change(Some("s1"));
        assert_eq!(state.get_draft_promotion(), Some(&promotion));
        state.consume_draft_promotion_on_session_change(Some("s2"));
        assert_eq!(state.get_draft_promotion(), None);
        state.mark_draft_promotion(promotion);
        state.consume_draft_promotion_on_session_change(None);
        assert_eq!(state.get_draft_promotion(), None);
    }
}