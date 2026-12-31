use std::path::{Path, PathBuf};

pub fn register() -> Result<(), String> {
    let (version, packaged) = crate::release::pr_preview_launcher::host_identity();
    let platform = crate::release::pr_preview_runtime::native_preview_platform();
    let e2e = super::e2e_mode::e2e_window_mode(packaged, std::env::var("KIMI_DESKTOP_E2E").ok().as_deref()).is_some();
    let Some(scheme) = super::deep_link::register_deep_link_scheme(&version, packaged, platform, e2e) else { return Ok(()); };
    let executable = crate::release::pr_preview_launcher::child_session().and_then(|session| session["hostExecutable"].as_str()).map(PathBuf::from)
        .map(Ok).unwrap_or_else(std::env::current_exe).map_err(|error| error.to_string())?;
    if !executable.is_absolute() || !executable.is_file() { return Err("Protocol handler executable is missing".into()); }
    #[cfg(windows)]
    return windows::register(scheme, &executable);
    #[cfg(target_os = "linux")]
    return linux_register(scheme, &executable);
    #[cfg(target_os = "macos")]
    Ok(())
}

pub fn set_app_user_model_id() -> Result<(), String> {
    #[cfg(windows)]
    {
        #[link(name = "shell32")]
        extern "system" { fn SetCurrentProcessExplicitAppUserModelID(id: *const u16) -> i32; }
        let (version, packaged) = crate::release::pr_preview_launcher::host_identity();
        let id = crate::release::release_channel::windows_app_id(packaged, &version);
        let id: Vec<u16> = id.encode_utf16().chain(Some(0)).collect();
        let status = unsafe { SetCurrentProcessExplicitAppUserModelID(id.as_ptr()) };
        if status < 0 { return Err(format!("Could not set Windows application identity: {status:#x}")); }
    }
    Ok(())
}

#[cfg(windows)]
mod windows {
    use super::*;
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    type Key = *mut c_void;
    #[link(name = "advapi32")]
    extern "system" {
        fn RegCreateKeyExW(key: Key, name: *const u16, reserved: u32, class: *const u16, options: u32, access: u32, security: *const c_void, result: *mut Key, disposition: *mut u32) -> i32;
        fn RegSetValueExW(key: Key, name: *const u16, reserved: u32, kind: u32, data: *const u8, bytes: u32) -> i32;
        fn RegCloseKey(key: Key) -> i32;
    }
    struct OwnedKey(Key);
    impl Drop for OwnedKey { fn drop(&mut self) { unsafe { RegCloseKey(self.0); } } }
    fn value(key: &str, name: &str, value: &[u16]) -> Result<(), String> {
        let key: Vec<u16> = key.encode_utf16().chain(Some(0)).collect();
        let mut handle = std::ptr::null_mut();
        let status = unsafe { RegCreateKeyExW(0x8000_0001_u32 as i32 as isize as Key, key.as_ptr(), 0, std::ptr::null(), 0, 2, std::ptr::null(), &mut handle, std::ptr::null_mut()) };
        if status != 0 { return Err(format!("Protocol registration could not open registry key: {status}")); }
        let handle = OwnedKey(handle);
        let name: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
        let status = unsafe { RegSetValueExW(handle.0, name.as_ptr(), 0, 1, value.as_ptr().cast(), (value.len() * 2) as u32) };
        if status != 0 { return Err(format!("Protocol registration could not write registry value: {status}")); }
        Ok(())
    }
    pub fn register(scheme: &str, executable: &Path) -> Result<(), String> {
        let base = format!("Software\\Classes\\{scheme}");
        let label: Vec<u16> = format!("URL:Kimi Code {scheme}").encode_utf16().chain(Some(0)).collect();
        let command: Vec<u16> = "\"".encode_utf16().chain(executable.as_os_str().encode_wide()).chain("\" \"%1\"\0".encode_utf16()).collect();
        let icon: Vec<u16> = "\"".encode_utf16().chain(executable.as_os_str().encode_wide()).chain("\",0\0".encode_utf16()).collect();
        value(&format!("{base}\\shell\\open\\command"), "", &command)?;
        value(&format!("{base}\\DefaultIcon"), "", &icon)?;
        value(&base, "", &label)?;
        value(&base, "URL Protocol", &[0])
    }
}

#[cfg(target_os = "linux")]
fn linux_register(scheme: &str, executable: &Path) -> Result<(), String> {
    let data_home = std::env::var_os("XDG_DATA_HOME").filter(|value| !value.is_empty()).map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share"))).ok_or("No user application data directory")?;
    if !data_home.is_absolute() { return Err("XDG_DATA_HOME must be absolute".into()); }
    let path = executable.to_str().ok_or("Protocol executable path must be UTF-8")?;
    if path.chars().any(char::is_control) { return Err("Protocol executable path contains a control character".into()); }
    let quoted = path.replace('\\', "\\\\").replace('"', "\\\"").replace('$', "\\$").replace('`', "\\`").replace('%', "%%");
    let name = format!("{scheme}-native-dev.desktop");
    let directory = data_home.join("applications");
    std::fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
    let contents = format!("[Desktop Entry]\nType=Application\nName=Kimi Code Development\nExec=\"{quoted}\" %u\nTerminal=false\nNoDisplay=true\nMimeType=x-scheme-handler/{scheme};\n");
    std::fs::write(directory.join(&name), contents).map_err(|error| error.to_string())?;
    let mut command = std::process::Command::new("xdg-mime");
    command.args(["default", &name, &format!("x-scheme-handler/{scheme}")]);
    let output = crate::system::command::capture(command, std::time::Duration::from_secs(5), 64 * 1024)?;
    if output.status.success() { Ok(()) } else { Err(format!("xdg-mime protocol registration failed ({}): {}", output.status, String::from_utf8_lossy(&output.stderr).trim())) }
}
