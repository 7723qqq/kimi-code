//! Port of `packages/app-composer/src/features/mention/selectionSync.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

pub const TS_SOURCE: &str = "packages/app-composer/src/features/mention/selectionSync.ts";
pub const TS_LINES: usize = 38;
pub const PILL_SELECTOR: &str = ".mention-pill, .attachment-pill, .quote-pill";
pub const PILL_IN_SELECTION_CLASS: &str = "pill-in-selection";

pub trait MentionSelectionDom {
    fn has_root(&self) -> bool;
    fn selection_intersects_root(&self) -> bool;
    fn pill_ids(&self) -> Vec<usize>;
    fn range_intersects_pill(&self, pill_id: usize) -> bool;
    fn add_class(&mut self, pill_id: usize, class_name: &str);
    fn remove_class(&mut self, pill_id: usize, class_name: &str);
}

#[derive(Default)]
pub struct EmptyMentionSelectionDom;

impl MentionSelectionDom for EmptyMentionSelectionDom {
    fn has_root(&self) -> bool { false }
    fn selection_intersects_root(&self) -> bool { false }
    fn pill_ids(&self) -> Vec<usize> { Vec::new() }
    fn range_intersects_pill(&self, _pill_id: usize) -> bool { false }
    fn add_class(&mut self, _pill_id: usize, _class_name: &str) {}
    fn remove_class(&mut self, _pill_id: usize, _class_name: &str) {}
}

pub fn sync_mention_selection(dom: &mut impl MentionSelectionDom, marked: &mut Vec<usize>) {
    if !dom.has_root() {
        return;
    }
    if !dom.selection_intersects_root() {
        for pill in marked.iter() {
            dom.remove_class(*pill, PILL_IN_SELECTION_CLASS);
        }
        marked.clear();
        return;
    }
    let mut covered: Vec<usize> = Vec::new();
    for pill in dom.pill_ids() {
        if dom.range_intersects_pill(pill) {
            covered.push(pill);
        }
    }
    for pill in &covered {
        if !marked.contains(pill) {
            dom.add_class(*pill, PILL_IN_SELECTION_CLASS);
        }
    }
    for pill in marked.iter() {
        if !covered.contains(pill) {
            dom.remove_class(*pill, PILL_IN_SELECTION_CLASS);
        }
    }
    *marked = covered;
}

pub fn start_mention_selection_sync<D: MentionSelectionDom + 'static>(
    subscribe: impl Fn(Box<dyn FnMut()>),
    dom: std::rc::Rc<std::cell::RefCell<D>>,
) -> Box<dyn Fn()> {
    let marked = std::rc::Rc::new(std::cell::RefCell::new(Vec::<usize>::new()));
    let dom_for_cb = dom.clone();
    subscribe(Box::new(move || {
        let mut dom = dom_for_cb.borrow_mut();
        let mut marked = marked.borrow_mut();
        sync_mention_selection(&mut *dom, &mut marked);
    }));
    Box::new(|| {})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Dom {
        root: bool,
        intersects_root: bool,
        pills: Vec<usize>,
        intersects_pills: Vec<usize>,
        marked: Vec<(usize, bool)>,
    }
    impl MentionSelectionDom for Dom {
        fn has_root(&self) -> bool { self.root }
        fn selection_intersects_root(&self) -> bool { self.intersects_root }
        fn pill_ids(&self) -> Vec<usize> { self.pills.clone() }
        fn range_intersects_pill(&self, id: usize) -> bool { self.intersects_pills.contains(&id) }
        fn add_class(&mut self, id: usize, _: &str) { self.marked.push((id, true)); }
        fn remove_class(&mut self, id: usize, _: &str) { self.marked.push((id, false)); }
    }

    #[core::prelude::v1::test]
    fn marks_and_unmarks_pills_in_range() {
        let mut dom = Dom { root: true, intersects_root: true, pills: vec![1, 2, 3], intersects_pills: vec![2, 3], ..Default::default() };
        let mut marked = Vec::new();
        sync_mention_selection(&mut dom, &mut marked);
        assert_eq!(marked, vec![2, 3]);
        assert_eq!(dom.marked, vec![(2, true), (3, true)]);
        dom.intersects_pills = vec![3];
        dom.marked.clear();
        sync_mention_selection(&mut dom, &mut marked);
        assert_eq!(marked, vec![3]);
        assert_eq!(dom.marked, vec![(2, false)]);
        dom.intersects_root = false;
        dom.marked.clear();
        sync_mention_selection(&mut dom, &mut marked);
        assert!(marked.is_empty());
        assert_eq!(dom.marked, vec![(3, false)]);
    }
}