//! Port of `apps/desktop/src/main/ipc/register.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

pub const TS_SOURCE: &str = "apps/desktop/src/main/ipc/register.ts";
pub const TS_LINES: usize = 13;

pub trait DesktopIpcRegistrar {
    fn register_window_shell_ipc(&mut self);
    fn register_release_ipc(&mut self);
    fn register_system_terminal_ipc(&mut self);
    fn register_msys2_ipc(&mut self);
    fn register_browser_ipc(&mut self);
}

pub fn registerIpcHandlers(registrar: &mut impl DesktopIpcRegistrar) {
    registrar.register_window_shell_ipc();
    registrar.register_release_ipc();
    registrar.register_system_terminal_ipc();
    registrar.register_msys2_ipc();
    registrar.register_browser_ipc();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn registers_in_exact_source_order() {
        #[derive(Default)]
        struct Rec(Vec<&'static str>);
        impl DesktopIpcRegistrar for Rec {
            fn register_window_shell_ipc(&mut self) { self.0.push("windowShell"); }
            fn register_release_ipc(&mut self) { self.0.push("release"); }
            fn register_system_terminal_ipc(&mut self) { self.0.push("systemTerminal"); }
            fn register_msys2_ipc(&mut self) { self.0.push("msys2"); }
            fn register_browser_ipc(&mut self) { self.0.push("browser"); }
        }
        let mut rec = Rec::default();
        registerIpcHandlers(&mut rec);
        assert_eq!(rec.0, vec!["windowShell", "release", "systemTerminal", "msys2", "browser"]);
    }
}