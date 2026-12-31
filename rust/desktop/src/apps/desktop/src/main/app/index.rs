//! Port of `apps/desktop/src/main/app/index.ts` (71 lines).
//!
//! The TS module is the Electron main-process entry point: top-level side
//! effects only. In the Rust port the Electron surface (`app`,
//! `process.argv`, dynamic imports) is expressed by [`AppEntryHost`], and the
//! branch decisions are plain logic in [`run_app_entry`].
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/main/app/index.ts";
pub const TS_LINES: usize = 71;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

/// `const DEV_RELAUNCH_EXIT_CODE = 75`.
pub const DEV_RELAUNCH_EXIT_CODE: i32 = 75;
/// The env var the dev-supervisor relaunch shim keys on.
pub const DEV_SUPERVISOR_ENV: &str = "KIMI_DESKTOP_DEV_SUPERVISOR";
/// `--restore-lid-sleep-on-uninstall`.
pub const RESTORE_LID_SLEEP_ON_UNINSTALL_FLAG: &str = "--restore-lid-sleep-on-uninstall";
/// `--screenshot-diagnostics`.
pub const SCREENSHOT_DIAGNOSTICS_FLAG: &str = "--screenshot-diagnostics";
/// `app.setName` for a canary build.
pub const CANARY_APP_NAME: &str = "Kimi Code Canary";
/// `app.setName` for a preview build.
pub const PREVIEW_APP_NAME: &str = "Kimi Code Preview";
/// `app.setActivationPolicy('prohibited')`.
pub const PROHIBITED_ACTIVATION_POLICY: &str = "prohibited";
/// `app.commandLine.appendSwitch` name for the feature list.
pub const ENABLE_FEATURES_SWITCH: &str = "enable-features";
/// The crash-report stack flag always enabled.
pub const CRASH_REPORT_STACK_FEATURE: &str = "DocumentPolicyIncludeJSCallStacksInCrashReports";
/// The Linux-only global-shortcuts portal feature.
pub const GLOBAL_SHORTCUTS_PORTAL_FEATURE: &str = "GlobalShortcutsPortal";

pub const DARWIN_PLATFORM: &str = "darwin";
pub const WIN32_PLATFORM: &str = "win32";
pub const LINUX_PLATFORM: &str = "linux";

/// The `app.*` / `process.*` surface of the entry point plus its side effects.
/// Every decision stays in [`run_app_entry`] and the helpers above it.
pub trait AppEntryHost {
    /// `app.getVersion()`
    fn get_version(&self) -> String;
    /// `app.isPackaged`
    fn is_packaged(&self) -> bool;
    /// `process.platform`
    fn platform(&self) -> String;
    /// `process.env[key]`
    fn get_env(&self, key: &str) -> Option<String>;
    /// `process.argv`
    fn get_argv(&self) -> Vec<String>;
    /// `process.env['KIMI_DESKTOP_E2E']` as `e2eWindowMode()` reads it.
    fn e2e_env(&self) -> Option<String>;
    /// `app.setName(name)`
    fn set_app_name(&mut self, name: &str);
    /// `app.setActivationPolicy(policy)`
    fn set_activation_policy(&mut self, policy: &str);
    /// `app.exit(exitCode)`
    fn exit(&mut self, exit_code: Option<i32>);
    /// The dev-supervisor shim: `app.relaunch` only records the request and
    /// the patched `app.exit` forwards [`DevRelaunchShim::exit`].
    fn install_dev_relaunch_shim(&mut self);
    /// `import('../system/uninstall-power-settings').then(...)`: the exit code
    /// the TS helper passes to `app.exit` (0 on success, 1 on any failure), or
    /// Err when the import/helper rejected (the TS `.catch` then exits 1).
    fn restore_power_settings_for_uninstall(&mut self) -> Result<i32, String>;
    /// `bootActivePrPreview()`; Err is a TS throw escaping the module body.
    fn boot_active_pr_preview(&mut self) -> Result<bool, String>;
    /// `applyRuntimeEnvironmentOverrides()`
    fn apply_runtime_environment_overrides(&mut self);
    /// `initMainLogging()`
    fn init_main_logging(&mut self);
    /// `logRuntimeEnvironmentBootIssue(log)`
    fn log_runtime_environment_boot_issue(&mut self);
    /// `logLaunchBanner()`
    fn log_launch_banner(&mut self);
    /// `startCrashReporter()`
    fn start_crash_reporter(&mut self);
    /// `app.getPath('userData')`
    fn user_data_dir(&self) -> String;
    /// `log.warn(message)`
    fn log_warn(&mut self, message: &str);
    /// `consumePendingStableImport(app.getPath('userData'), log)`; Err is the
    /// error the TS catches.
    fn consume_pending_stable_import(&mut self, user_data_dir: &str) -> Result<(), String>;
    /// `registerAppSchemes()`
    fn register_app_schemes(&mut self);
    /// `void startShellEnvProbe()`
    fn start_shell_env_probe(&mut self);
    /// `app.commandLine.appendSwitch(name, value)`
    fn append_command_line_switch(&mut self, name: &str, value: &str);
    /// `void import('../screenshot/screenshot-diagnostics').then(...)`
    fn run_screenshot_diagnostics(&mut self);
    /// `void import('./lifecycle').then(({ main }) => main())`
    fn run_lifecycle_main(&mut self);
}

#[derive(Default)]
pub struct DesktopAppEntryHost {
    pub app_name: Option<String>,
    pub activation_policy: Option<String>,
    pub exit_code: Option<i32>,
    pub switches: Vec<(String, String)>,
}

impl AppEntryHost for DesktopAppEntryHost {
    fn get_version(&self) -> String { crate::release::pr_preview_launcher::host_identity().0 }
    fn is_packaged(&self) -> bool { crate::release::pr_preview_launcher::host_identity().1 }
    fn platform(&self) -> String { crate::release::pr_preview_runtime::native_preview_platform().to_string() }
    fn get_env(&self, key: &str) -> Option<String> { std::env::var(key).ok() }
    fn get_argv(&self) -> Vec<String> { std::env::args().collect() }
    fn e2e_env(&self) -> Option<String> { std::env::var("KIMI_DESKTOP_E2E").ok() }
    fn set_app_name(&mut self, name: &str) { self.app_name = Some(name.to_string()); }
    fn set_activation_policy(&mut self, policy: &str) { self.activation_policy = Some(policy.to_string()); }
    fn exit(&mut self, exit_code: Option<i32>) { self.exit_code = exit_code; }
    fn install_dev_relaunch_shim(&mut self) {}
    fn restore_power_settings_for_uninstall(&mut self) -> Result<i32, String> { Ok(crate::system::uninstall_power_settings::restore_power_settings_for_uninstall()) }
    fn boot_active_pr_preview(&mut self) -> Result<bool, String> { Ok(false) }
    fn apply_runtime_environment_overrides(&mut self) { super::runtime_environment::apply_runtime_environment_overrides(); }
    fn init_main_logging(&mut self) { crate::diagnostics::log::init_main_logging(&crate::diagnostics::log::default_main_log_path()); }
    fn log_runtime_environment_boot_issue(&mut self) { super::runtime_environment::log_runtime_environment_boot_issue(crate::diagnostics::log::warn); }
    fn log_launch_banner(&mut self) { crate::diagnostics::log::log_launch_banner(); }
    fn start_crash_reporter(&mut self) { crate::diagnostics::crash_reporter::start_crash_reporter(&crate::diagnostics::crash_reporter::DesktopCrashReporterHost::default()); }
    fn user_data_dir(&self) -> String {
        crate::apps::desktop::src::main::app::ui_state::default_ui_state_file()
            .parent()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default()
    }
    fn log_warn(&mut self, message: &str) {
        crate::apps::desktop::src::main::diagnostics::log::warn(message);
    }
    fn consume_pending_stable_import(&mut self, _user_data_dir: &str) -> Result<(), String> { Ok(()) }
    fn register_app_schemes(&mut self) { if let Err(error) = super::native_protocol::register() { crate::diagnostics::log::warn(&error); } }
    fn start_shell_env_probe(&mut self) { if let Err(error) = crate::system::shell_env::resolve_shell_env() { crate::diagnostics::log::warn(&error); } }
    fn append_command_line_switch(&mut self, name: &str, value: &str) {
        self.switches.push((name.to_string(), value.to_string()));
    }
    fn run_screenshot_diagnostics(&mut self) {}
    fn run_lifecycle_main(&mut self) {}
}

/// `!app.isPackaged && process.env['KIMI_DESKTOP_DEV_SUPERVISOR'] === '1'`:
/// whether the dev-supervisor relaunch shim is installed.
pub fn installs_dev_relaunch_shim(is_packaged: bool, dev_supervisor_env: Option<&str>) -> bool {
    !is_packaged && dev_supervisor_env == Some("1")
}

/// The code the patched `app.exit` forwards: a requested relaunch turns an
/// omitted or zero exit code into `DEV_RELAUNCH_EXIT_CODE`, anything else is
/// passed through unchanged.
pub fn dev_relaunch_exit_code(dev_relaunch_requested: bool, exit_code: Option<i32>) -> Option<i32> {
    if dev_relaunch_requested && (exit_code.is_none() || exit_code == Some(0)) {
        Some(DEV_RELAUNCH_EXIT_CODE)
    } else {
        exit_code
    }
}

/// The dev-supervisor `app.relaunch` / `app.exit` shim state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DevRelaunchShim {
    pub dev_relaunch_requested: bool,
}

impl DevRelaunchShim {
    pub fn new() -> Self {
        Self { dev_relaunch_requested: false }
    }

    /// The patched `app.relaunch`.
    pub fn relaunch(&mut self) {
        self.dev_relaunch_requested = true;
    }

    /// The patched `app.exit`: the code the original `app.exit` receives.
    pub fn exit(&self, exit_code: Option<i32>) -> Option<i32> {
        dev_relaunch_exit_code(self.dev_relaunch_requested, exit_code)
    }
}

/// `app.setName` for canary/preview builds; `None` keeps the default name.
/// Canary wins when a version carries both suffixes, as in the TS.
pub fn app_name_override(version: &str) -> Option<&'static str> {
    if is_canary_version(version) {
        Some(CANARY_APP_NAME)
    } else if is_preview_version(version) {
        Some(PREVIEW_APP_NAME)
    } else {
        None
    }
}

/// `if (e2eWindowMode() === 'quiet' && process.platform === 'darwin') app.setActivationPolicy('prohibited')`.
pub fn should_prohibit_activation(is_packaged: bool, e2e_env: Option<&str>, platform: &str) -> bool {
    e2e_window_mode(is_packaged, e2e_env) == Some(E2eWindowMode::Quiet) && platform == DARWIN_PLATFORM
}

/// `process.platform === 'win32' && process.argv.includes('--restore-lid-sleep-on-uninstall')`
pub fn wants_uninstall_power_restore(platform: &str, argv: &[String]) -> bool {
    platform == WIN32_PLATFORM && argv.iter().any(|arg| arg == RESTORE_LID_SLEEP_ON_UNINSTALL_FLAG)
}

/// `app.commandLine.appendSwitch('enable-features', [...].join(','))`.
pub fn enable_features_value(platform: &str) -> String {
    let mut features = vec![CRASH_REPORT_STACK_FEATURE];
    if platform == LINUX_PLATFORM {
        features.push(GLOBAL_SHORTCUTS_PORTAL_FEATURE);
    }
    features.join(",")
}

/// The module imported after the bootstrap: `--screenshot-diagnostics` swaps
/// the lifecycle for the screenshot diagnostics.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BootstrapEntryModule {
    ScreenshotDiagnostics,
    Lifecycle,
}

impl BootstrapEntryModule {
    pub fn from_argv(argv: &[String]) -> Self {
        if argv.iter().any(|arg| arg == SCREENSHOT_DIAGNOSTICS_FLAG) {
            Self::ScreenshotDiagnostics
        } else {
            Self::Lifecycle
        }
    }
}

/// The warning the canary consumer logs when the stable import throws.
/// `error_message` is `error instanceof Error ? error.message : String(error)`.
pub fn stable_import_error_warning(error_message: &str) -> String {
    format!("[kimi-desktop] stable UI-settings import errored: {error_message}")
}

/// `index.ts`: the whole module body in order. Err is a TS throw escaping the
/// module (only `bootActivePrPreview` can throw here); the other failures are
/// handled inside their helpers exactly like the TS.
pub fn run_app_entry(host: &mut dyn AppEntryHost) -> Result<(), String> {
    if installs_dev_relaunch_shim(host.is_packaged(), host.get_env(DEV_SUPERVISOR_ENV).as_deref()) {
        host.install_dev_relaunch_shim();
    }

    let version = host.get_version();
    if let Some(name) = app_name_override(&version) {
        host.set_app_name(name);
    }

    if should_prohibit_activation(host.is_packaged(), host.e2e_env().as_deref(), &host.platform()) {
        host.set_activation_policy(PROHIBITED_ACTIVATION_POLICY);
    }

    let platform = host.platform();
    let argv = host.get_argv();
    if wants_uninstall_power_restore(&platform, &argv) {
        match host.restore_power_settings_for_uninstall() {
            Ok(code) => host.exit(Some(code)),
            Err(_) => host.exit(Some(1)),
        }
        return Ok(());
    }
    if host.boot_active_pr_preview()? {
        return Ok(());
    }

    host.apply_runtime_environment_overrides();
    host.init_main_logging();
    host.log_runtime_environment_boot_issue();
    host.log_launch_banner();
    host.start_crash_reporter();
    if is_canary_version(&version) {
        let user_data_dir = host.user_data_dir();
        if let Err(error) = host.consume_pending_stable_import(&user_data_dir) {
            host.log_warn(&stable_import_error_warning(&error));
        }
    }
    host.register_app_schemes();

    host.start_shell_env_probe();

    let value = enable_features_value(&platform);
    host.append_command_line_switch(ENABLE_FEATURES_SWITCH, &value);

    match BootstrapEntryModule::from_argv(&argv) {
        BootstrapEntryModule::ScreenshotDiagnostics => host.run_screenshot_diagnostics(),
        BootstrapEntryModule::Lifecycle => host.run_lifecycle_main(),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::collections::BTreeMap;
    use std::rc::Rc;

    struct RecordingHost {
        packaged: bool,
        version: String,
        platform: String,
        env: BTreeMap<String, String>,
        argv: Vec<String>,
        e2e_env: Option<String>,
        pr_preview_booted: Result<bool, String>,
        uninstall: Result<i32, String>,
        stable_import: Result<(), String>,
        calls: Rc<RefCell<Vec<String>>>,
    }

    impl RecordingHost {
        fn new(platform: &str, argv: &[&str]) -> Self {
            Self {
                packaged: true,
                version: "1.2.3".to_string(),
                platform: platform.to_string(),
                env: BTreeMap::new(),
                argv: argv.iter().map(|arg| arg.to_string()).collect(),
                e2e_env: None,
                pr_preview_booted: Ok(false),
                uninstall: Ok(0),
                stable_import: Ok(()),
                calls: Rc::new(RefCell::new(Vec::new())),
            }
        }

        fn record(&self, call: String) {
            self.calls.borrow_mut().push(call);
        }
    }

    impl AppEntryHost for RecordingHost {
        fn get_version(&self) -> String {
            self.version.clone()
        }
        fn is_packaged(&self) -> bool {
            self.packaged
        }
        fn platform(&self) -> String {
            self.platform.clone()
        }
        fn get_env(&self, key: &str) -> Option<String> {
            self.env.get(key).cloned()
        }
        fn get_argv(&self) -> Vec<String> {
            self.argv.clone()
        }
        fn e2e_env(&self) -> Option<String> {
            self.e2e_env.clone()
        }
        fn set_app_name(&mut self, name: &str) {
            self.record(format!("setName:{name}"));
        }
        fn set_activation_policy(&mut self, policy: &str) {
            self.record(format!("setActivationPolicy:{policy}"));
        }
        fn exit(&mut self, exit_code: Option<i32>) {
            self.record(format!("exit:{exit_code:?}"));
        }
        fn install_dev_relaunch_shim(&mut self) {
            self.record("installDevRelaunchShim".to_string());
        }
        fn restore_power_settings_for_uninstall(&mut self) -> Result<i32, String> {
            self.record("restorePowerSettings".to_string());
            self.uninstall.clone()
        }
        fn boot_active_pr_preview(&mut self) -> Result<bool, String> {
            self.record("bootActivePrPreview".to_string());
            self.pr_preview_booted.clone()
        }
        fn apply_runtime_environment_overrides(&mut self) {
            self.record("applyRuntimeEnvironmentOverrides".to_string());
        }
        fn init_main_logging(&mut self) {
            self.record("initMainLogging".to_string());
        }
        fn log_runtime_environment_boot_issue(&mut self) {
            self.record("logRuntimeEnvironmentBootIssue".to_string());
        }
        fn log_launch_banner(&mut self) {
            self.record("logLaunchBanner".to_string());
        }
        fn start_crash_reporter(&mut self) {
            self.record("startCrashReporter".to_string());
        }
        fn user_data_dir(&self) -> String {
            "/user-data".to_string()
        }
        fn log_warn(&mut self, message: &str) {
            self.record(format!("warn:{message}"));
        }
        fn consume_pending_stable_import(&mut self, user_data_dir: &str) -> Result<(), String> {
            self.record(format!("consumePendingStableImport:{user_data_dir}"));
            self.stable_import.clone()
        }
        fn register_app_schemes(&mut self) {
            self.record("registerAppSchemes".to_string());
        }
        fn start_shell_env_probe(&mut self) {
            self.record("startShellEnvProbe".to_string());
        }
        fn append_command_line_switch(&mut self, name: &str, value: &str) {
            self.record(format!("appendSwitch:{name}={value}"));
        }
        fn run_screenshot_diagnostics(&mut self) {
            self.record("runScreenshotDiagnostics".to_string());
        }
        fn run_lifecycle_main(&mut self) {
            self.record("lifecycleMain".to_string());
        }
    }

    fn calls(host: &RecordingHost) -> Vec<String> {
        host.calls.borrow().clone()
    }

    #[core::prelude::v1::test]
    fn dev_relaunch_shim_only_for_an_unpackaged_supervisor() {
        assert!(installs_dev_relaunch_shim(false, Some("1")));
        assert!(!installs_dev_relaunch_shim(true, Some("1")));
        for other in [None, Some(""), Some("0"), Some("true"), Some("2")] {
            assert!(!installs_dev_relaunch_shim(false, other), "{other:?}");
        }
    }

    #[core::prelude::v1::test]
    fn dev_relaunch_forwards_75_only_for_a_clean_exit() {
        let mut shim = DevRelaunchShim::new();
        assert_eq!(shim.exit(None), None);
        assert_eq!(shim.exit(Some(0)), Some(0));
        assert_eq!(shim.exit(Some(3)), Some(3));
        shim.relaunch();
        assert_eq!(shim.exit(None), Some(75));
        assert_eq!(shim.exit(Some(0)), Some(75));
        assert_eq!(shim.exit(Some(3)), Some(3));
        assert_eq!(dev_relaunch_exit_code(true, Some(0)), Some(DEV_RELAUNCH_EXIT_CODE));
        assert_eq!(dev_relaunch_exit_code(false, Some(0)), Some(0));
    }

    #[core::prelude::v1::test]
    fn installs_the_shim_only_under_the_dev_supervisor() {
        let mut host = RecordingHost::new("linux", &["app"]);
        host.packaged = false;
        host.env.insert(DEV_SUPERVISOR_ENV.to_string(), "1".to_string());
        run_app_entry(&mut host).unwrap();
        assert_eq!(calls(&host)[0], "installDevRelaunchShim");

        let mut host = RecordingHost::new("linux", &["app"]);
        run_app_entry(&mut host).unwrap();
        assert!(!calls(&host).contains(&"installDevRelaunchShim".to_string()));
    }

    #[core::prelude::v1::test]
    fn names_canary_and_preview_builds() {
        assert_eq!(app_name_override("1.2.3"), None);
        assert_eq!(app_name_override("1.2.3-canary.4"), Some("Kimi Code Canary"));
        assert_eq!(app_name_override("1.2.3-preview.1"), Some("Kimi Code Preview"));
        assert_eq!(app_name_override("1.2.3-canary.4-preview.1"), Some("Kimi Code Canary"));

        let mut host = RecordingHost::new("linux", &["app"]);
        host.version = "1.2.3-preview.1".to_string();
        run_app_entry(&mut host).unwrap();
        assert_eq!(calls(&host)[0], "setName:Kimi Code Preview");
    }

    #[core::prelude::v1::test]
    fn prohibits_activation_only_for_quiet_darwin_e2e() {
        assert!(should_prohibit_activation(false, Some("quiet"), "darwin"));
        assert!(!should_prohibit_activation(true, Some("quiet"), "darwin"));
        assert!(!should_prohibit_activation(false, Some("1"), "darwin"));
        assert!(!should_prohibit_activation(false, Some("quiet"), "linux"));
        assert!(!should_prohibit_activation(false, Some("quiet"), "win32"));
        assert!(!should_prohibit_activation(false, None, "darwin"));

        let mut host = RecordingHost::new("darwin", &["app"]);
        host.packaged = false;
        host.e2e_env = Some("quiet".to_string());
        run_app_entry(&mut host).unwrap();
        assert!(calls(&host).contains(&"setActivationPolicy:prohibited".to_string()));

        let mut host = RecordingHost::new("darwin", &["app"]);
        host.e2e_env = Some("quiet".to_string());
        run_app_entry(&mut host).unwrap();
        assert!(!calls(&host).iter().any(|call| call.starts_with("setActivationPolicy")));
    }

    #[core::prelude::v1::test]
    fn enables_features_per_platform() {
        assert_eq!(
            enable_features_value("darwin"),
            "DocumentPolicyIncludeJSCallStacksInCrashReports"
        );
        assert_eq!(
            enable_features_value("win32"),
            "DocumentPolicyIncludeJSCallStacksInCrashReports"
        );
        assert_eq!(
            enable_features_value("linux"),
            "DocumentPolicyIncludeJSCallStacksInCrashReports,GlobalShortcutsPortal"
        );
    }

    #[core::prelude::v1::test]
    fn detects_the_windows_uninstall_restore() {
        let argv = ["app".to_string(), RESTORE_LID_SLEEP_ON_UNINSTALL_FLAG.to_string()];
        assert!(wants_uninstall_power_restore("win32", &argv));
        assert!(!wants_uninstall_power_restore("darwin", &argv));
        assert!(!wants_uninstall_power_restore("win32", &["app".to_string()]));
    }

    #[core::prelude::v1::test]
    fn picks_the_entry_module_from_argv() {
        assert_eq!(
            BootstrapEntryModule::from_argv(&["app".to_string()]),
            BootstrapEntryModule::Lifecycle
        );
        assert_eq!(
            BootstrapEntryModule::from_argv(&["app".to_string(), SCREENSHOT_DIAGNOSTICS_FLAG.to_string()]),
            BootstrapEntryModule::ScreenshotDiagnostics
        );
    }

    #[core::prelude::v1::test]
    fn stable_import_errors_are_logged_as_warnings() {
        assert_eq!(
            stable_import_error_warning("boom"),
            "[kimi-desktop] stable UI-settings import errored: boom"
        );
    }

    #[core::prelude::v1::test]
    fn bootstrap_runs_the_whole_sequence() {
        let mut host = RecordingHost::new("linux", &["app"]);
        run_app_entry(&mut host).unwrap();
        assert_eq!(
            calls(&host),
            vec![
                "bootActivePrPreview",
                "applyRuntimeEnvironmentOverrides",
                "initMainLogging",
                "logRuntimeEnvironmentBootIssue",
                "logLaunchBanner",
                "startCrashReporter",
                "registerAppSchemes",
                "startShellEnvProbe",
                "appendSwitch:enable-features=DocumentPolicyIncludeJSCallStacksInCrashReports,GlobalShortcutsPortal",
                "lifecycleMain",
            ]
        );
    }

    #[core::prelude::v1::test]
    fn bootstrap_imports_the_canary_settings_and_warns_on_failure() {
        let mut host = RecordingHost::new("darwin", &["app"]);
        host.version = "1.2.3-canary.2".to_string();
        host.stable_import = Err("disk full".to_string());
        run_app_entry(&mut host).unwrap();
        let recorded = calls(&host);
        assert_eq!(recorded[0], "setName:Kimi Code Canary");
        assert!(recorded.contains(&"consumePendingStableImport:/user-data".to_string()));
        assert!(recorded
            .contains(&"warn:[kimi-desktop] stable UI-settings import errored: disk full".to_string()));

        let mut host = RecordingHost::new("darwin", &["app"]);
        run_app_entry(&mut host).unwrap();
        assert!(!calls(&host)
            .iter()
            .any(|call| call.starts_with("consumePendingStableImport")));
    }

    #[core::prelude::v1::test]
    fn uninstall_restores_and_exits_without_booting_the_preview() {
        let mut host = RecordingHost::new("win32", &["app", RESTORE_LID_SLEEP_ON_UNINSTALL_FLAG]);
        run_app_entry(&mut host).unwrap();
        // The TS `if` comes before `bootActivePrPreview()`, so it never runs.
        assert_eq!(calls(&host), vec!["restorePowerSettings", "exit:Some(0)"]);

        let mut host = RecordingHost::new("win32", &["app", RESTORE_LID_SLEEP_ON_UNINSTALL_FLAG]);
        host.uninstall = Ok(1);
        run_app_entry(&mut host).unwrap();
        assert_eq!(calls(&host), vec!["restorePowerSettings", "exit:Some(1)"]);

        let mut host = RecordingHost::new("win32", &["app", RESTORE_LID_SLEEP_ON_UNINSTALL_FLAG]);
        host.uninstall = Err("import failed".to_string());
        run_app_entry(&mut host).unwrap();
        assert_eq!(calls(&host), vec!["restorePowerSettings", "exit:Some(1)"]);
    }

    #[core::prelude::v1::test]
    fn a_booted_preview_skips_the_bootstrap() {
        let mut host = RecordingHost::new("linux", &["app"]);
        host.pr_preview_booted = Ok(true);
        run_app_entry(&mut host).unwrap();
        assert_eq!(calls(&host), vec!["bootActivePrPreview"]);
    }

    #[core::prelude::v1::test]
    fn a_throwing_preview_boot_escapes_the_entry() {
        let mut host = RecordingHost::new("linux", &["app"]);
        host.pr_preview_booted = Err("state write failed".to_string());
        assert_eq!(run_app_entry(&mut host), Err("state write failed".to_string()));
        assert_eq!(calls(&host), vec!["bootActivePrPreview"]);
    }

    #[core::prelude::v1::test]
    fn screenshot_diagnostics_replaces_the_lifecycle_import() {
        let mut host = RecordingHost::new("linux", &["app", SCREENSHOT_DIAGNOSTICS_FLAG]);
        run_app_entry(&mut host).unwrap();
        let recorded = calls(&host);
        assert_eq!(recorded.last().map(String::as_str), Some("runScreenshotDiagnostics"));
        assert!(!recorded.iter().any(|call| call == "lifecycleMain"));
    }
}
