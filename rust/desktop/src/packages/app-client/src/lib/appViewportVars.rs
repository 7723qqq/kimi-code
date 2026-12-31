//! Port of packages/app-client/src/lib/appViewportVars.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

pub struct AppViewportVars {
    pub height: f64,
    pub top: f64,
}

pub trait AppViewportVarsTarget {
    fn set_property(&mut self, name: &str, value: &str);
}

pub struct AppViewportVarsWriter {
    last_height: Option<f64>,
    last_top: Option<f64>,
}

impl AppViewportVarsWriter {
    pub fn new() -> Self {
        Self { last_height: None, last_top: None }
    }

    pub fn write<T: AppViewportVarsTarget>(&mut self, vars: &AppViewportVars, target: &mut T) -> bool {
        let mut wrote = false;
        if self.last_height != Some(vars.height) {
            self.last_height = Some(vars.height);
            target.set_property("--app-height", &format!("{}px", vars.height));
            wrote = true;
        }
        if self.last_top != Some(vars.top) {
            self.last_top = Some(vars.top);
            target.set_property("--app-top", &format!("{}px", vars.top));
            wrote = true;
        }
        wrote
    }
}

impl Default for AppViewportVarsWriter {
    fn default() -> Self {
        Self::new()
    }
}

pub fn create_app_viewport_vars_writer() -> AppViewportVarsWriter {
    AppViewportVarsWriter::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Recorder(Vec<(String, String)>);

    impl AppViewportVarsTarget for Recorder {
        fn set_property(&mut self, name: &str, value: &str) {
            self.0.push((name.to_string(), value.to_string()));
        }
    }

    #[core::prelude::v1::test]
    fn writes_only_changed_viewport_vars() {
        let mut writer = AppViewportVarsWriter::new();
        let mut target = Recorder(Vec::new());
        assert!(writer.write(&AppViewportVars { height: 800.0, top: 0.0 }, &mut target));
        assert_eq!(target.0.len(), 2);
        assert!(!writer.write(&AppViewportVars { height: 800.0, top: 0.0 }, &mut target));
        assert!(writer.write(&AppViewportVars { height: 800.0, top: 12.5 }, &mut target));
        assert_eq!(target.0.last().unwrap().0, "--app-top");
        assert_eq!(target.0.last().unwrap().1, "12.5px");
    }
}