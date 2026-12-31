use std::path::Path;

pub(super) fn open_path(path: &Path) -> Result<(), String> {
    #[cfg(windows)]
    { windows::open(path, None) }
    #[cfg(target_os = "macos")]
    {
        let mut command = std::process::Command::new("/usr/bin/open");
        command.arg(path);
        let output = super::super::command::capture(command, std::time::Duration::from_secs(10), 64 * 1024)?;
        if output.status.success() { Ok(()) } else { Err(String::from_utf8_lossy(&output.stderr).trim().to_string()) }
    }
    #[cfg(target_os = "linux")]
    {
        use gio::prelude::*;
        let file = gio::File::for_path(path);
        gio::AppInfo::launch_default_for_uri(&file.uri(), None::<&gio::AppLaunchContext>).map_err(|error| error.to_string())
    }
}

pub(super) fn open_uri(uri: &str) -> Result<(), String> {
    #[cfg(windows)]
    { windows::open(Path::new(uri), None) }
    #[cfg(target_os = "macos")]
    {
        let mut command = std::process::Command::new("/usr/bin/open");
        command.arg(uri);
        let output = super::super::command::capture(command, std::time::Duration::from_secs(10), 64 * 1024)?;
        if output.status.success() { Ok(()) } else { Err(String::from_utf8_lossy(&output.stderr).trim().to_string()) }
    }
    #[cfg(target_os = "linux")]
    { use gio::prelude::*; gio::AppInfo::launch_default_for_uri(uri, None::<&gio::AppLaunchContext>).map_err(|error| error.to_string()) }
}

pub(super) fn reveal_path(path: &Path) -> Result<(), String> {
    #[cfg(windows)]
    { windows::reveal(path) }
    #[cfg(not(windows))]
    { open_path(path.parent().unwrap_or(path)) }
}

pub(super) fn open_console(command: &Path, directory: &Path) -> Result<(), String> {
    #[cfg(windows)]
    { windows::open(command, Some(directory)) }
    #[cfg(not(windows))]
    { let _ = (command, directory); Err("Windows console launch requires Windows".into()) }
}

#[cfg(windows)]
mod windows {
    use super::*;
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "shell32")]
    extern "system" {
        fn ShellExecuteW(window: *mut c_void, operation: *const u16, file: *const u16, parameters: *const u16, directory: *const u16, show: i32) -> isize;
        fn SHParseDisplayName(name: *const u16, context: *mut c_void, result: *mut *mut c_void, attributes: u32, output: *mut u32) -> i32;
        fn SHOpenFolderAndSelectItems(folder: *const c_void, count: u32, children: *const *const c_void, flags: u32) -> i32;
    }
    #[link(name = "ole32")]
    extern "system" {
        fn CoInitializeEx(reserved: *mut c_void, flags: u32) -> i32;
        fn CoUninitialize();
        fn CoTaskMemFree(memory: *mut c_void);
    }
    struct Apartment(bool);
    impl Apartment {
        fn new() -> Result<Self, String> {
            let status = unsafe { CoInitializeEx(std::ptr::null_mut(), 2) };
            if status < 0 && status != 0x80010106_u32 as i32 { return Err(format!("Shell COM initialization failed: {status:#x}")); }
            Ok(Self(status >= 0))
        }
    }
    impl Drop for Apartment { fn drop(&mut self) { if self.0 { unsafe { CoUninitialize(); } } } }
    fn wide(path: &Path) -> Result<Vec<u16>, String> {
        let value = path.as_os_str().encode_wide().collect::<Vec<_>>();
        if value.contains(&0) { return Err("Shell path contains NUL".into()); }
        Ok(value.into_iter().chain(Some(0)).collect())
    }
    pub(super) fn open(path: &Path, directory: Option<&Path>) -> Result<(), String> {
        let _apartment = Apartment::new()?;
        let path = wide(path)?;
        let directory = directory.map(wide).transpose()?;
        let status = unsafe { ShellExecuteW(std::ptr::null_mut(), std::ptr::null(), path.as_ptr(), std::ptr::null(), directory.as_ref().map_or(std::ptr::null(), |value| value.as_ptr()), 5) };
        if status > 32 { Ok(()) } else { Err(format!("System shell could not open the path (code {status})")) }
    }
    pub(super) fn reveal(path: &Path) -> Result<(), String> {
        let _apartment = Apartment::new()?;
        let path = wide(path)?;
        let mut identifier = std::ptr::null_mut();
        let status = unsafe { SHParseDisplayName(path.as_ptr(), std::ptr::null_mut(), &mut identifier, 0, std::ptr::null_mut()) };
        if status < 0 || identifier.is_null() { return Err(format!("Could not resolve the path in Explorer: {status:#x}")); }
        let status = unsafe { SHOpenFolderAndSelectItems(identifier, 0, std::ptr::null(), 0) };
        unsafe { CoTaskMemFree(identifier); }
        if status >= 0 { Ok(()) } else { Err(format!("Could not reveal the file in Explorer: {status:#x}")) }
    }
}
