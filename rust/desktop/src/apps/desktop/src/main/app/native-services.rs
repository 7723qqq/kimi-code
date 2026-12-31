use crate::{app, diagnostics, shell, system};

pub struct NativeDesktopServices {
    stopped: bool,
    power_startup: Option<std::thread::JoinHandle<()>>,
}

impl NativeDesktopServices {
    pub fn start() -> Self {
        diagnostics::log::log_launch_banner();
        app::runtime_environment::log_runtime_environment_boot_issue(diagnostics::log::warn);
        let locale = app::ui_state::initial_locale();
        diagnostics::set_runtime_locale(Some(locale.as_str().to_string()));
        app::native_dialog::install_failure_feedback();
        crate::release::native_update_installer::consume_failure_notice();
        let (version, packaged) = crate::release::pr_preview_launcher::host_identity();
        if crate::release::pr_preview_launcher::channel(&version, packaged) != "stable" {
            diagnostics::log::set_uncaught_error_notice(Some(std::sync::Arc::new(|report| {
                app::native_dialog::warning(&report.title, &report.detail);
            })));
        }
        diagnostics::crash_reporter::start_crash_reporter(&diagnostics::crash_reporter::DesktopCrashReporterHost::default());
        if let Err(error) = app::native_protocol::set_app_user_model_id() { diagnostics::log::warn(&error); }
        diagnostics::track::init_telemetry_slice();
        if let Err(error) = diagnostics::native_diagnostics::start() { diagnostics::log::warn(&error); }
        system::prepare_prevent_sleep_startup();
        let power_startup = match std::thread::Builder::new().name("desktop-power-startup".into()).spawn(system::apply_prevent_sleep_on_launch) {
            Ok(thread) => Some(thread),
            Err(error) => { diagnostics::log::warn(&format!("Could not start native power restoration: {error}")); None },
        };
        Self { stopped: false, power_startup }
    }

    pub fn shutdown(&mut self) -> Result<(), String> {
        if self.stopped { return Ok(()); }
        self.stopped = true;
        app::launch_state::mark_quit_started();
        shell::native_actions::shutdown();
        system::shell_env::stop_shell_env_probe();
        system::cancel_prevent_sleep_startup();
        let power_startup = self.power_startup.take().map(|thread| thread.join().map_err(|_| "Native power restoration worker panicked".to_string())).unwrap_or(Ok(()));
        let results = [
            power_startup,
            app::native_lifecycle::shutdown(),
            crate::release::updater::shutdown_native_updater(),
            shell::shutdown_native_global_shortcuts(),
            shell::shutdown_native_tray(),
            system::try_restore_prevent_sleep_before_quit(),
            diagnostics::native_diagnostics::shutdown(),
            diagnostics::trace::shutdown_native_trace(),
            diagnostics::track::shutdown_telemetry_slice(),
        ];
        app::native_dialog::shutdown();
        diagnostics::log::set_uncaught_error_notice(None);
        diagnostics::log::flush_repeats();
        let failures = results.into_iter().filter_map(Result::err).collect::<Vec<_>>();
        if failures.is_empty() { Ok(()) } else { Err(failures.join("; ")) }
    }
}

impl Drop for NativeDesktopServices {
    fn drop(&mut self) {
        if let Err(error) = self.shutdown() { diagnostics::log::warn(&format!("Native desktop shutdown failed: {error}")); }
    }
}
