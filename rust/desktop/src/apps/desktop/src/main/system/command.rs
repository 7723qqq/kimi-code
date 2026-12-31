use std::io::Read;
use std::process::{Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

pub struct NativeCommandOutput {
    pub status: ExitStatus,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

#[cfg(unix)]
fn prepare_pipe(pipe: &impl std::os::fd::AsRawFd) -> Result<(), String> {
    extern "C" { fn fcntl(fd: i32, operation: i32, ...) -> i32; }
    #[cfg(target_os = "macos")]
    let nonblocking = 4;
    #[cfg(not(target_os = "macos"))]
    let nonblocking = 2048;
    let flags = unsafe { fcntl(pipe.as_raw_fd(), 3) };
    if flags < 0 || unsafe { fcntl(pipe.as_raw_fd(), 4, flags | nonblocking) } < 0 { return Err(std::io::Error::last_os_error().to_string()); }
    Ok(())
}

#[cfg(windows)]
fn prepare_pipe(_: &impl std::os::windows::io::AsRawHandle) -> Result<(), String> { Ok(()) }

fn append(output: &mut Vec<u8>, bytes: &[u8], limit: usize) -> Result<(), String> {
    if bytes.len() > limit.saturating_sub(output.len()) { return Err(format!("Native command output exceeds {limit} bytes")); }
    output.extend_from_slice(bytes);
    Ok(())
}

#[cfg(unix)]
fn drain(pipe: &mut (impl Read + std::os::fd::AsRawFd), output: &mut Vec<u8>, limit: usize) -> Result<(), String> {
    let mut bytes = [0; 8192];
    loop {
        match pipe.read(&mut bytes) {
            Ok(0) => break,
            Ok(count) => append(output, &bytes[..count], limit)?,
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => break,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {},
            Err(error) => return Err(error.to_string()),
        }
    }
    Ok(())
}

#[cfg(windows)]
fn drain(pipe: &mut (impl Read + std::os::windows::io::AsRawHandle), output: &mut Vec<u8>, limit: usize) -> Result<(), String> {
    #[link(name = "kernel32")]
    extern "system" { fn PeekNamedPipe(handle: *mut std::ffi::c_void, buffer: *mut std::ffi::c_void, size: u32, read: *mut u32, available: *mut u32, remaining: *mut u32) -> i32; }
    let mut bytes = [0; 8192];
    loop {
        let mut available = 0;
        let success = unsafe { PeekNamedPipe(pipe.as_raw_handle(), std::ptr::null_mut(), 0, std::ptr::null_mut(), &mut available, std::ptr::null_mut()) };
        if success == 0 {
            let error = std::io::Error::last_os_error();
            if error.raw_os_error() == Some(109) { break; }
            return Err(error.to_string());
        }
        if available == 0 { break; }
        let length = bytes.len().min(available as usize);
        let count = pipe.read(&mut bytes[..length]).map_err(|error| error.to_string())?;
        if count == 0 { break; }
        append(output, &bytes[..count], limit)?;
    }
    Ok(())
}

pub fn capture(command: Command, timeout: Duration, limit: usize) -> Result<NativeCommandOutput, String> {
    capture_inner(command, Some(timeout), limit, None, None)
}

pub fn capture_cancellable(command: Command, timeout: Option<Duration>, limit: usize, cancelled: &std::sync::atomic::AtomicBool, mut progress: impl FnMut()) -> Result<NativeCommandOutput, String> {
    capture_inner(command, timeout, limit, Some(cancelled), Some(&mut progress))
}

fn capture_inner(mut command: Command, timeout: Option<Duration>, limit: usize, cancelled: Option<&std::sync::atomic::AtomicBool>, mut progress: Option<&mut dyn FnMut()>) -> Result<NativeCommandOutput, String> {
    if timeout.is_some_and(|timeout| timeout.is_zero()) || timeout.is_none() && cancelled.is_none() || limit == 0 { return Err("Native command requires a timeout or cancellation and positive output bounds".into()); }
    if cancelled.is_some_and(|cancelled| cancelled.load(std::sync::atomic::Ordering::Acquire)) { return Err("Native command cancelled".into()); }
    let deadline = timeout.map(|timeout| Instant::now().checked_add(timeout).ok_or_else(|| "Native command timeout exceeds the clock range".to_string())).transpose()?;
    command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(unix)]
    { use std::os::unix::process::CommandExt; command.process_group(0); }
    #[cfg(windows)]
    { use std::os::windows::process::CommandExt; command.creation_flags(0x0800_0000); }
    let mut child = command.spawn().map_err(|error| error.to_string())?;
    let tree = match crate::release::pr_preview_launcher::ChildTree::attach(&child) {
        Ok(tree) => tree,
        Err(error) => { let _ = child.kill(); let _ = child.wait(); return Err(error); }
    };
    let result = (|| {
        let mut stdout = child.stdout.take().ok_or("Native command stdout is unavailable")?;
        let mut stderr = child.stderr.take().ok_or("Native command stderr is unavailable")?;
        prepare_pipe(&stdout)?;
        prepare_pipe(&stderr)?;
        let mut output = Vec::new();
        let mut errors = Vec::new();
        loop {
            if cancelled.is_some_and(|cancelled| cancelled.load(std::sync::atomic::Ordering::Acquire)) { return Err("Native command cancelled".into()); }
            if let Some(progress) = progress.as_mut() { progress(); }
            drain(&mut stdout, &mut output, limit)?;
            drain(&mut stderr, &mut errors, limit)?;
            if let Some(status) = child.try_wait().map_err(|error| error.to_string())? {
                drain(&mut stdout, &mut output, limit)?;
                drain(&mut stderr, &mut errors, limit)?;
                return Ok(NativeCommandOutput { status, stdout: output, stderr: errors });
            }
            if deadline.is_some_and(|deadline| Instant::now() >= deadline) { return Err(format!("Native command timed out after {}ms", timeout.map(|timeout| timeout.as_millis()).unwrap_or(0))); }
            std::thread::sleep(Duration::from_millis(10));
        }
    })();
    drop(tree);
    if result.is_err() { let _ = child.kill(); }
    let waited = child.wait().map_err(|error| error.to_string());
    result.and_then(|output| waited.map(|_| output))
}


#[cfg(test)]
mod tests {
    use super::*;
    #[core::prelude::v1::test]
    fn native_command_cancellation_prevents_starting_a_new_process() {
        let cancelled = std::sync::atomic::AtomicBool::new(true);
        let result = capture_cancellable(Command::new("kimi-nonexistent-cancelled-command"), None, 1024, &cancelled, || ());
        assert_eq!(result.err().as_deref(), Some("Native command cancelled"));
        assert!(capture(Command::new("kimi-nonexistent-invalid-command"), Duration::ZERO, 1024).is_err());
    }
}
