use super::updater;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::time::{Duration, Instant};

pub const APPLY_SWITCH: &str = "--native-update-apply";
#[derive(Clone, Debug, PartialEq)]
pub struct NativeUpdateInstall { pub path: PathBuf, pub version: String, pub sha512: String }

impl NativeUpdateInstall {
    pub fn from_arguments(args: &[String], current_version: &str) -> Result<Self, String> {
        if args.len() != 3 || args[0].len() > 32_768 || args[1].len() > 128 || args[2].len() != 88 || !args[2].bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'/' | b'=')) { return Err("Invalid native update installation request".into()); }
        if semver::Version::parse(&args[1]).is_err() || !updater::update_is_newer(current_version, &args[1]) { return Err("Native update version must be newer in the same channel".into()); }
        let path = PathBuf::from(&args[0]);
        let name = path.file_name().and_then(|name| name.to_str()).ok_or("Invalid native update artifact path")?;
        if !path.is_absolute() || !updater::update_file_matches_platform(name.strip_prefix(&format!("kimi-code-update-{}-", args[1])).unwrap_or("")) || name != format!("kimi-code-update-{}-KimiCodeNative-{}-{}.{}", args[1], args[1], target(), path.extension().and_then(|extension| extension.to_str()).unwrap_or("")) { return Err("Native update artifact identity differs from the current platform".into()); }
        let expected = std::env::temp_dir().join(name);
        if path != expected || std::fs::symlink_metadata(&path).map_err(|error| error.to_string())?.file_type().is_symlink() || !path.is_file() { return Err("Native update artifact must be an ordinary downloaded file".into()); }
        Ok(Self { path, version: args[1].clone(), sha512: args[2].clone() })
    }
    pub fn arguments(&self) -> Vec<String> { vec![self.path.to_string_lossy().into_owned(), self.version.clone(), self.sha512.clone()] }
    fn verify(&self) -> Result<(), String> {
        if !updater::update_verify_sha512(&self.path, &self.sha512) { return Err("Native update artifact changed after download".into()); }
        Ok(())
    }
    pub fn launch(&self, host: &Path, home: &Path) -> Result<(), String> {
        self.verify()?;
        #[cfg(windows)]
        {
            let mut verify = Command::new("powershell.exe");
            verify.args(["-NoProfile", "-NonInteractive", "-Command", "$ErrorActionPreference='Stop'; $hostSignature=Get-AuthenticodeSignature -LiteralPath $env:KIMI_NATIVE_UPDATE_HOST; $installerSignature=Get-AuthenticodeSignature -LiteralPath $env:KIMI_NATIVE_UPDATE_INSTALLER; if($hostSignature.Status -ne 'Valid' -or $installerSignature.Status -ne 'Valid' -or $hostSignature.SignerCertificate.Subject -ne $installerSignature.SignerCertificate.Subject) { throw 'Native updater publisher verification failed' }"])
                .env("KIMI_NATIVE_UPDATE_HOST", host).env("KIMI_NATIVE_UPDATE_INSTALLER", &self.path);
            capture(verify, Duration::from_secs(30))?;
            let mut installer = Command::new(&self.path);
            installer.arg("/S").arg(format!("/WAITPID={}", std::process::id())).arg("/RUNAFTER=1").arg(format!("/D={}", host.parent().ok_or("Native host has no installation directory")?.display()));
            clear_internal_environment(&mut installer);
            installer.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map_err(|error| error.to_string())?;
            return Ok(());
        }
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            let mut helper = Command::new(host);
            helper.arg(APPLY_SWITCH).arg(std::process::id().to_string()).arg(host).args(self.arguments()).process_group(0);
            clear_internal_environment(&mut helper);
            helper.env("KIMI_DESKTOP_UPDATE_HOME", home);
            let logs = home.join("logs");
            std::fs::create_dir_all(&logs).map_err(|error| error.to_string())?;
            let log = std::fs::OpenOptions::new().create(true).append(true).open(logs.join("native-update-install.log")).map_err(|error| error.to_string())?;
            helper.stdin(Stdio::null()).stdout(Stdio::from(log.try_clone().map_err(|error| error.to_string())?)).stderr(Stdio::from(log)).spawn().map_err(|error| error.to_string())?;
            Ok(())
        }
    }
}

fn target() -> String { format!("{}-{}", super::pr_preview_runtime::native_preview_platform(), updater::update_arch_token()) }
fn clear_internal_environment(command: &mut Command) {
    for key in ["KIMI_DESKTOP_NATIVE_SESSION", super::pr_preview_processes::OWNER_ENV, "KIMI_DESKTOP_WEB_ASSETS", "KIMI_DESKTOP_PARENT_READY_PORT", "KIMI_DESKTOP_SESSION_FILE", "KIMI_DESKTOP_UPDATE_HOME"] { command.env_remove(key); }
}
fn capture(command: Command, timeout: Duration) -> Result<Vec<u8>, String> {
    let result = crate::system::command::capture(command, timeout, 4 * 1024 * 1024)?;
    if result.status.success() { Ok(result.stdout) } else { Err(format!("Native update command failed ({}): {}", result.status, String::from_utf8_lossy(&result.stderr).trim())) }
}

pub fn run_entry(args: &[std::ffi::OsString]) -> Option<ExitCode> {
    if args.get(1).is_none_or(|argument| argument != APPLY_SWITCH) { return None; }
    let mut approved_host = None;
    let result = (|| {
        if args.len() != 7 { return Err("Invalid native update helper arguments".to_string()); }
        let parent: u32 = args[2].to_str().and_then(|value| value.parse().ok()).filter(|pid| *pid > 1).ok_or("Invalid native update parent")?;
        let host = PathBuf::from(&args[3]);
        if !host.is_absolute() || host.canonicalize().map_err(|error| error.to_string())? != std::env::current_exe().and_then(|path| path.canonicalize()).map_err(|error| error.to_string())? { return Err("Native update helper must use its original executable".into()); }
        approved_host = Some(host.clone());
        let arguments = args[4..].iter().map(|value| value.to_str().map(str::to_string).ok_or_else(|| "Invalid native update argument encoding".to_string())).collect::<Result<Vec<_>, _>>()?;
        let request = NativeUpdateInstall::from_arguments(&arguments, crate::app::identity::native_desktop_version())?;
        #[cfg(unix)]
        {
            extern "C" { fn getppid() -> i32; fn kill(pid: i32, signal: i32) -> i32; }
            let actual_parent = unsafe { getppid() };
            if actual_parent != parent as i32 && actual_parent != 1 { return Err("Native update helper parent identity differs".into()); }
            let deadline = Instant::now() + Duration::from_secs(60);
            while unsafe { kill(parent as i32, 0) } == 0 {
                if Instant::now() >= deadline { return Err("Native update parent did not finish shutdown".into()); }
                std::thread::sleep(Duration::from_millis(50));
            }
            request.verify()?;
            #[cfg(target_os = "macos")]
            return install_mac(&request, &host);
            #[cfg(target_os = "linux")]
            return install_linux(&request, &host);
        }
        #[cfg(not(unix))]
        Err("Native update helpers are Unix-only".into())
    })();
    Some(match result { Ok(()) => ExitCode::SUCCESS, Err(error) => {
        record_failure(&error);
        eprintln!("Native update installation failed: {error}");
        if let Some(host) = approved_host.filter(|host| host.is_file()) {
            let mut relaunch = Command::new(host); clear_internal_environment(&mut relaunch);
            if let Err(error) = relaunch.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() { updater::update_log(&format!("Could not reopen native host after update failure: {error}")); }
        }
        ExitCode::FAILURE
    } })
}

#[cfg(target_os = "linux")]
fn install_linux(request: &NativeUpdateInstall, host: &Path) -> Result<(), String> {
    let (tool, operation) = match request.path.extension().and_then(|extension| extension.to_str()) {
        Some("deb") => ("/usr/bin/dpkg", "--install"), Some("rpm") => ("/usr/bin/rpm", "--upgrade"), _ => return Err("Unsupported native Linux package".into()),
    };
    let mut install = Command::new("pkexec");
    install.arg(tool).arg(operation).arg(&request.path);
    capture(install, Duration::from_secs(15 * 60))?;
    let mut relaunch = Command::new(host);
    clear_internal_environment(&mut relaunch);
    relaunch.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map_err(|error| error.to_string())?;
    Ok(())
}

#[cfg(target_os = "macos")]
fn install_mac(request: &NativeUpdateInstall, host: &Path) -> Result<(), String> {
    let macos = host.parent().filter(|path| path.file_name().is_some_and(|name| name == "MacOS")).ok_or("Native macOS updater requires an installed application bundle")?;
    let bundle = macos.parent().filter(|path| path.file_name().is_some_and(|name| name == "Contents")).and_then(Path::parent).ok_or("Native macOS application bundle is invalid")?;
    if bundle.extension().is_none_or(|extension| extension != "app") { return Err("Native macOS host is not an application bundle".into()); }
    let parent = bundle.parent().ok_or("Native application has no installation directory")?;
    let token = crate::prelude::uuid_v4_string();
    let workspace = std::env::temp_dir().join(format!("kimi-native-update-{token}"));
    std::fs::create_dir(&workspace).map_err(|error| error.to_string())?;
    let mount = workspace.join("mounted");
    std::fs::create_dir(&mount).map_err(|error| error.to_string())?;
    let staged = parent.join(format!(".kimi-native-update-{token}.app"));
    let backup = parent.join(format!(".kimi-native-backup-{token}.app"));
    let mut mounted = false;
    let result = (|| {
        let mut attach = Command::new("/usr/bin/hdiutil");
        attach.args(["attach", "-readonly", "-nobrowse", "-mountpoint"]).arg(&mount).arg(&request.path);
        capture(attach, Duration::from_secs(60))?;
        mounted = true;
        let (id, team) = mac_bundle_identity(bundle)?;
        let candidates = std::fs::read_dir(&mount).map_err(|error| error.to_string())?.collect::<Result<Vec<_>, _>>().map_err(|error| error.to_string())?;
        let mut source = None;
        for candidate in candidates {
            let path = candidate.path();
            if path.extension().is_none_or(|extension| extension != "app") || candidate.file_type().map_err(|error| error.to_string())?.is_symlink() { continue; }
            if mac_bundle_identity(&path)? == (id.clone(), team.clone()) {
                if source.replace(path).is_some() { return Err("Native update contains multiple matching application bundles".into()); }
            }
        }
        let source = source.ok_or("Native update application publisher differs from the installed host")?;
        let manifest: Value = serde_json::from_slice(&std::fs::read(source.join("Contents/Resources/native-host.json")).map_err(|error| error.to_string())?).map_err(|error| error.to_string())?;
        if manifest["runtime"] != "gpui" || manifest["version"].as_str() != Some(request.version.as_str()) || manifest["target"].as_str() != Some(target().as_str()) { return Err("Native macOS update bundle identity differs from its feed".into()); }
        let mut copy = Command::new("/usr/bin/ditto"); copy.arg(&source).arg(&staged); capture(copy, Duration::from_secs(120))?;
        if mac_bundle_identity(&staged)? != (id, team) { return Err("Native update staging signature changed".into()); }
        std::fs::rename(bundle, &backup).map_err(|error| format!("Cannot move installed native application to backup: {error}"))?;
        if let Err(error) = std::fs::rename(&staged, bundle) { std::fs::rename(&backup, bundle).map_err(|rollback| format!("Native update installation failed: {error}; rollback failed: {rollback}"))?; return Err(error.to_string()); }
        let mut open = Command::new("/usr/bin/open"); open.arg("-n").arg(bundle);
        if let Err(error) = capture(open, Duration::from_secs(30)) {
            std::fs::rename(bundle, &staged).map_err(|rollback| format!("Native update launch failed: {error}; cannot move failed application: {rollback}"))?;
            std::fs::rename(&backup, bundle).map_err(|rollback| format!("Native update launch failed: {error}; rollback failed: {rollback}"))?;
            return Err(error);
        }
        std::fs::remove_dir_all(&backup).map_err(|error| format!("Native update succeeded but old application cleanup failed: {error}"))?;
        Ok(())
    })();
    if mounted { let mut detach = Command::new("/usr/bin/hdiutil"); detach.arg("detach").arg(&mount); if let Err(error) = capture(detach, Duration::from_secs(30)) { eprintln!("Native update disk image cleanup failed: {error}"); return result.and(Err(error)); } }
    if staged.exists() { if let Err(error) = std::fs::remove_dir_all(&staged) { eprintln!("Native update staging cleanup failed: {error}"); } }
    if let Err(error) = std::fs::remove_dir_all(&workspace) { eprintln!("Native update temporary directory cleanup failed: {error}"); }
    result
}

#[cfg(target_os = "macos")]
fn mac_bundle_identity(bundle: &Path) -> Result<(String, String), String> {
    let mut verify = Command::new("/usr/bin/codesign"); verify.args(["--verify", "--deep", "--strict"]).arg(bundle); capture(verify, Duration::from_secs(30))?;
    let mut gatekeeper = Command::new("/usr/sbin/spctl"); gatekeeper.args(["--assess", "--type", "execute"]).arg(bundle); capture(gatekeeper, Duration::from_secs(30))?;
    let mut display = Command::new("/usr/bin/codesign"); display.args(["-dv", "--verbose=4"]).arg(bundle);
    let result = crate::system::command::capture(display, Duration::from_secs(30), 256 * 1024)?;
    if !result.status.success() { return Err("Cannot inspect native application signing identity".into()); }
    let details = String::from_utf8_lossy(&result.stderr);
    let team = details.lines().find_map(|line| line.strip_prefix("TeamIdentifier=")).filter(|team| !team.is_empty() && *team != "not set").ok_or("Native application has no signing team")?;
    let id = details.lines().find_map(|line| line.strip_prefix("Identifier=")).filter(|id| !id.is_empty()).ok_or("Native application has no signing identifier")?;
    Ok((id.to_string(), team.to_string()))
}


pub fn record_failure(error: &str) {
    let home = std::env::var_os("KIMI_DESKTOP_UPDATE_HOME").map(PathBuf::from).filter(|path| path.is_absolute()).unwrap_or_else(crate::home::kimi_home);
    record_failure_at(&home, error);
}

pub fn record_failure_at(home: &Path, error: &str) {
    updater::update_log(&format!("Native update installation failed: {error}"));
    let detail: String = error.chars().take(32_768).collect();
    if let Err(error) = crate::app::atomic_json::write_atomic_json_sync(&home.join("native-update-failure.json"), &serde_json::json!({"detail":detail})) { updater::update_log(&format!("Could not persist native update failure: {error}")); }
}

pub fn consume_failure_notice() {
    let path = crate::home::kimi_home().join("native-update-failure.json");
    let value = std::fs::metadata(&path).ok().filter(|metadata| metadata.is_file() && metadata.len() <= 128 * 1024)
        .and_then(|_| std::fs::read(&path).ok()).and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok());
    let Some(detail) = value.as_ref().and_then(|value| value["detail"].as_str()) else { return; };
    let locale = crate::app::quit_confirm::QuitLocale::from_tag(crate::app::ui_state::initial_locale().as_str());
    if crate::app::native_dialog::warning(crate::app::quit_confirm::quit_confirm_strings(locale).update_title, detail) {
        if let Err(error) = std::fs::remove_file(&path) { updater::update_log(&format!("Could not clear native update failure notice: {error}")); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[core::prelude::v1::test]
    fn native_update_request_binds_the_verified_artifact_version_and_digest() {
        struct Artifact(PathBuf);
        impl Drop for Artifact { fn drop(&mut self) { std::fs::remove_file(&self.0).unwrap(); } }
        let version = format!("99.0.0-canary.fixture.{}", crate::prelude::uuid_v4_string());
        let extension = if cfg!(windows) { "exe" } else if cfg!(target_os = "macos") { "dmg" } else { "deb" };
        let path = updater::update_installer_path(&version, &format!("KimiCodeNative-{version}-{}.{extension}", target()));
        std::fs::write(&path, b"final native installer bytes").unwrap();
        let fixture = Artifact(path.clone());
        let digest = updater::update_sha512_b64_file(&path).unwrap();
        let request = NativeUpdateInstall::from_arguments(&[path.to_string_lossy().into_owned(), version.clone(), digest.clone()], "1.8.1-canary.1").unwrap();
        assert_eq!(request.path, fixture.0);
        assert_eq!(request.version, version);
        assert_eq!(request.sha512, digest);
        request.verify().unwrap();
        std::fs::write(&path, b"changed installer bytes").unwrap();
        assert!(request.verify().is_err());
    }

    #[core::prelude::v1::test]
    fn native_update_request_rejects_untrusted_names_channels_and_architectures() {
        let digest = "A".repeat(86) + "==";
        assert!(NativeUpdateInstall::from_arguments(&[], "1.8.1").is_err());
        assert!(NativeUpdateInstall::from_arguments(&["relative.exe".into(), "1.8.2".into(), digest.clone()], "1.8.1").is_err());
        assert!(NativeUpdateInstall::from_arguments(&["anything".into(), "1.8.1-canary.1".into(), digest.clone()], "1.8.1").is_err());
        assert!(NativeUpdateInstall::from_arguments(&["anything".into(), "1.8.1".into(), digest], "1.8.1").is_err());
        assert!(NativeUpdateInstall::from_arguments(&["anything".into(), "../../invalid".into(), "invalid".into()], "1.8.1").is_err());
    }
}
