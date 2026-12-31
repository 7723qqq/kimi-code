use std::path::Path;
use std::sync::OnceLock;

pub fn start(directory: &Path) -> Result<(), String> {
    std::fs::create_dir_all(directory).map_err(|error| error.to_string())?;
    static STARTED: OnceLock<Result<(), String>> = OnceLock::new();
    STARTED.get_or_init(|| platform::start(directory)).clone()
}

#[cfg(windows)]
mod platform {
    use super::*;
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    static DIRECTORY: OnceLock<std::path::PathBuf> = OnceLock::new();
    static PREVIOUS: AtomicUsize = AtomicUsize::new(0);
    static RECORDING: AtomicBool = AtomicBool::new(false);
    type Filter = unsafe extern "system" fn(*mut c_void) -> i32;
    #[link(name = "kernel32")]
    extern "system" {
        fn SetUnhandledExceptionFilter(filter: Option<Filter>) -> Option<Filter>;
        fn GetCurrentProcess() -> *mut c_void;
        fn GetCurrentProcessId() -> u32;
        fn GetCurrentThreadId() -> u32;
        fn CreateFileW(name: *const u16, access: u32, sharing: u32, security: *const c_void, creation: u32, attributes: u32, template: *mut c_void) -> *mut c_void;
        fn CloseHandle(handle: *mut c_void) -> i32;
        fn GetSystemTimeAsFileTime(time: *mut u64);
    }
    #[repr(C)]
    struct ExceptionInfo { thread: u32, pointers: *mut c_void, client_pointers: i32 }
    #[link(name = "dbghelp")]
    extern "system" {
        fn MiniDumpWriteDump(process: *mut c_void, pid: u32, file: *mut c_void, kind: u32, exception: *const ExceptionInfo, streams: *const c_void, callback: *const c_void) -> i32;
    }
    unsafe extern "system" fn record(exception: *mut c_void) -> i32 {
        if !RECORDING.swap(true, Ordering::AcqRel) {
            if let Some(directory) = DIRECTORY.get() {
                let mut time = 0;
                GetSystemTimeAsFileTime(&mut time);
                let path = directory.join(format!("native-{}-{time}.dmp", GetCurrentProcessId()));
                let path: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
                let file = CreateFileW(path.as_ptr(), 0x4000_0000, 1, std::ptr::null(), 1, 0x80, std::ptr::null_mut());
                if !file.is_null() && file as isize != -1 {
                    let info = ExceptionInfo { thread: GetCurrentThreadId(), pointers: exception, client_pointers: 0 };
                    MiniDumpWriteDump(GetCurrentProcess(), GetCurrentProcessId(), file, 0x1000, &info, std::ptr::null(), std::ptr::null());
                    CloseHandle(file);
                }
            }
        }
        let previous = PREVIOUS.load(Ordering::Acquire);
        if previous != 0 { return std::mem::transmute::<usize, Filter>(previous)(exception); }
        0
    }
    pub fn start(directory: &Path) -> Result<(), String> {
        DIRECTORY.set(directory.to_path_buf()).map_err(|_| "Native crash directory already set")?;
        let previous = unsafe { SetUnhandledExceptionFilter(Some(record)) };
        PREVIOUS.store(previous.map_or(0, |filter| filter as usize), Ordering::Release);
        Ok(())
    }
}

#[cfg(unix)]
mod platform {
    use super::*;
    use std::ffi::{c_char, c_void, CString};
    use std::os::unix::ffi::OsStrExt;
    use std::sync::atomic::{AtomicI32, Ordering};
    static DIRECTORY: AtomicI32 = AtomicI32::new(-1);
    static FILE: OnceLock<CString> = OnceLock::new();
    extern "C" {
        fn open(path: *const c_char, flags: i32, ...) -> i32;
        fn openat(directory: i32, path: *const c_char, flags: i32, ...) -> i32;
        fn write(fd: i32, bytes: *const c_void, count: usize) -> isize;
        fn fsync(fd: i32) -> i32;
        fn close(fd: i32) -> i32;
        fn signal(signal: i32, handler: usize) -> usize;
        fn raise(signal: i32) -> i32;
        fn _exit(code: i32) -> !;
    }
    unsafe extern "C" fn record(number: i32) {
        signal(number, 0);
        let directory = DIRECTORY.load(Ordering::Acquire);
        if let Some(file) = FILE.get() {
            #[cfg(target_os = "macos")]
            let flags = 1 | 0x200 | 0x400;
            #[cfg(not(target_os = "macos"))]
            let flags = 1 | 0x40 | 0x200;
            let fd = openat(directory, file.as_ptr(), flags, 0o600_i32);
            if fd >= 0 {
                let bytes: &[u8] = match number {
                    4 => b"{\"kind\":\"native-fatal-signal\",\"signal\":4}\n",
                    6 => b"{\"kind\":\"native-fatal-signal\",\"signal\":6}\n",
                    8 => b"{\"kind\":\"native-fatal-signal\",\"signal\":8}\n",
                    11 => b"{\"kind\":\"native-fatal-signal\",\"signal\":11}\n",
                    _ => b"{\"kind\":\"native-fatal-signal\",\"signal\":\"SIGBUS\"}\n",
                };
                write(fd, bytes.as_ptr().cast(), bytes.len());
                fsync(fd);
                close(fd);
            }
        }
        if raise(number) != 0 { _exit(128 + number); }
    }
    pub fn start(directory: &Path) -> Result<(), String> {
        let directory = CString::new(directory.as_os_str().as_bytes()).map_err(|error| error.to_string())?;
        #[cfg(target_os = "macos")]
        let flags = 0x10_0000 | 0x100_0000;
        #[cfg(not(target_os = "macos"))]
        let flags = 0x1_0000 | 0x8_0000;
        let fd = unsafe { open(directory.as_ptr(), flags) };
        if fd < 0 { return Err(std::io::Error::last_os_error().to_string()); }
        DIRECTORY.store(fd, Ordering::Release);
        let file = CString::new(format!("native-{}-signal.json", std::process::id())).map_err(|error| error.to_string())?;
        FILE.set(file).map_err(|_| "Native signal incident path already set")?;
        #[cfg(target_os = "macos")]
        let signals = [4, 6, 8, 10, 11];
        #[cfg(not(target_os = "macos"))]
        let signals = [4, 6, 7, 8, 11];
        let mut installed = Vec::new();
        for number in signals {
            let previous = unsafe { signal(number, record as usize) };
            if previous == usize::MAX {
                for (number, handler) in installed { unsafe { signal(number, handler); } }
                unsafe { close(fd); }
                DIRECTORY.store(-1, Ordering::Release);
                return Err(std::io::Error::last_os_error().to_string());
            }
            installed.push((number, previous));
        }
        Ok(())
    }
}
