//! Port of `packages/app-client/src/composables/useTerminalFonts.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useTerminalFonts.ts";
pub const TS_LINES: usize = 56;

#[derive(Clone, Debug, PartialEq)]
pub struct TerminalFontOptions {
    pub font_family: String,
    pub font_size: f64,
}

pub trait TerminalFontDom {
    fn read_computed_font_family(&self) -> String;
    fn read_terminal_font_size(&mut self) -> f64;
    fn observe_document_attributes(&mut self, callback: Box<dyn FnMut()>);
    fn disconnect_observer(&mut self);
    fn add_fonts_loading_done(&mut self, callback: Box<dyn FnMut()>);
    fn remove_fonts_loading_done(&mut self);
}

#[derive(Clone, Debug)]
pub struct DesktopTerminalFontDom {
    pub family: String,
    pub size: f64,
}

impl Default for DesktopTerminalFontDom {
    fn default() -> Self {
        Self { family: "monospace".to_string(), size: 13.0 }
    }
}

impl TerminalFontDom for DesktopTerminalFontDom {
    fn read_computed_font_family(&self) -> String { self.family.clone() }
    fn read_terminal_font_size(&mut self) -> f64 { self.size }
    fn observe_document_attributes(&mut self, _callback: Box<dyn FnMut()>) {}
    fn disconnect_observer(&mut self) {}
    fn add_fonts_loading_done(&mut self, _callback: Box<dyn FnMut()>) {}
    fn remove_fonts_loading_done(&mut self) {}
}

fn read_options(dom: &mut impl TerminalFontDom) -> TerminalFontOptions {
    read_terminal_font_options(dom)
}

pub fn use_terminal_fonts() -> TerminalFontsController {
    TerminalFontsController::new()
}

pub fn read_terminal_font_options(dom: &mut impl TerminalFontDom) -> TerminalFontOptions {
    let font_family = dom.read_computed_font_family().trim().to_string();
    let font_size = dom.read_terminal_font_size();
    TerminalFontOptions { font_family, font_size }
}

pub struct TerminalFontsController {
    previous: String,
    mounted: bool,
}

impl TerminalFontsController {
    pub fn new() -> Self {
        Self { previous: String::new(), mounted: false }
    }

    pub fn key(options: &TerminalFontOptions) -> String {
        format!("{}:{}", options.font_family, options.font_size)
    }

    pub fn sync(&mut self, dom: &mut impl TerminalFontDom, apply: &mut impl FnMut(&TerminalFontOptions)) {
        let options = read_terminal_font_options(dom);
        let key = Self::key(&options);
        if key == self.previous {
            return;
        }
        self.previous = key;
        apply(&options);
    }

    pub fn on_fonts_loaded(&mut self, dom: &mut impl TerminalFontDom, apply: &mut impl FnMut(&TerminalFontOptions)) {
        let options = read_terminal_font_options(dom);
        apply(&options);
    }

    pub fn on_mounted(&mut self, dom: &mut impl TerminalFontDom, apply: RcApply) {
        self.mounted = true;
        let _ = dom;
        let _ = apply;
    }
}

pub type RcApply = std::rc::Rc<std::cell::RefCell<Box<dyn FnMut(&TerminalFontOptions)>>>;

#[cfg(test)]
mod tests {
    use super::*;

    struct Dom {
        family: String,
        size: f64,
        observed: bool,
        fonts: bool,
    }
    impl TerminalFontDom for Dom {
        fn read_computed_font_family(&self) -> String { self.family.clone() }
        fn read_terminal_font_size(&mut self) -> f64 { self.size }
        fn observe_document_attributes(&mut self, _: Box<dyn FnMut()>) { self.observed = true; }
        fn disconnect_observer(&mut self) { self.observed = false; }
        fn add_fonts_loading_done(&mut self, _: Box<dyn FnMut()>) { self.fonts = true; }
        fn remove_fonts_loading_done(&mut self) { self.fonts = false; }
    }

    #[core::prelude::v1::test]
    fn reads_options_and_applies_only_on_change() {
        let mut dom = Dom { family: " Menlo ".into(), size: 13.0, observed: false, fonts: false };
        let mut ctrl = TerminalFontsController::new();
        let applied = std::cell::RefCell::new(Vec::<TerminalFontOptions>::new());
        let mut apply = |o: &TerminalFontOptions| applied.borrow_mut().push(o.clone());
        ctrl.sync(&mut dom, &mut apply);
        assert_eq!(applied.borrow()[0], TerminalFontOptions { font_family: "Menlo".into(), font_size: 13.0 });
        ctrl.sync(&mut dom, &mut apply);
        assert_eq!(applied.borrow().len(), 1);
        dom.size = 15.0;
        ctrl.sync(&mut dom, &mut apply);
        assert_eq!(applied.borrow().len(), 2);
        ctrl.on_fonts_loaded(&mut dom, &mut apply);
        assert_eq!(applied.borrow().len(), 3);
    }
}