//! Port of `packages/app-components/src/composer/modelMenuDraft.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

pub const TS_SOURCE: &str = "packages/app-components/src/composer/modelMenuDraft.ts";
pub const TS_LINES: usize = 32;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModelMenuDraft {
    pub model_id: String,
    pub effort: Option<String>,
    pub picked: Option<bool>,
}

pub struct ApplyModelMenuDraftOptions<'a> {
    pub current_model_id: Option<&'a str>,
    pub current_session_id: Option<&'a str>,
    pub get_current_model_id: Box<dyn Fn() -> Option<String>>,
    pub get_current_session_id: Box<dyn Fn() -> Option<String>>,
    pub select_model: Box<dyn Fn(&str) -> bool>,
    pub set_thinking: Box<dyn Fn(&str) -> bool>,
    pub save_selection: Box<dyn Fn(&str) -> bool>,
}

pub fn apply_model_menu_draft(draft: &ModelMenuDraft, options: &ApplyModelMenuDraftOptions<'_>) {
    let still_on_draft = || {
        (options.get_current_session_id)().as_deref() == options.current_session_id
            && (options.get_current_model_id)().as_deref() == Some(draft.model_id.as_str())
    };
    if Some(draft.model_id.as_str()) != options.current_model_id {
        let switched = (options.select_model)(&draft.model_id);
        if !switched || !still_on_draft() {
            return;
        }
    }
    if let Some(effort) = &draft.effort {
        if !(options.set_thinking)(effort) {
            return;
        }
    }
    if draft.picked == Some(true) && still_on_draft() {
        let _ = (options.save_selection)(&draft.model_id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    #[core::prelude::v1::test]
    fn switches_and_saves_when_still_on_draft() {
        let log = Rc::new(RefCell::new(Vec::<String>::new()));
        let l1 = log.clone();
        let current_model = Rc::new(RefCell::new("old".to_string()));
        let current_session = "s1".to_string();
        let draft = ModelMenuDraft { model_id: "new".into(), effort: Some("high".into()), picked: Some(true) };
        {
            let cm = current_model.clone();
            let cs = current_session.clone();
            let cm_get = current_model.clone();
            let opts = ApplyModelMenuDraftOptions {
                current_model_id: Some("old"),
                current_session_id: Some("s1"),
                get_current_model_id: Box::new(move || Some(cm_get.borrow().clone())),
                get_current_session_id: Box::new(move || Some(cs.clone())),
                select_model: Box::new({ let l = l1.clone(); move |id| { l.borrow_mut().push(format!("select:{id}")); *cm.borrow_mut() = id.to_string(); true } }),
                set_thinking: Box::new({ let l = log.clone(); move |e| { l.borrow_mut().push(format!("think:{e}")); true } }),
                save_selection: Box::new({ let l = log.clone(); move |id| { l.borrow_mut().push(format!("save:{id}")); true } }),
            };
            apply_model_menu_draft(&draft, &opts);
        }
        assert_eq!(&*log.borrow(), &["select:new", "think:high", "save:new"]);
    }
}