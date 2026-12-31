use std::io::Read;
use std::os::fd::AsRawFd;
use std::process::Child;
use std::sync::{mpsc, Mutex};
use std::time::{Duration, Instant};

struct OwnedChild(Child);
impl std::ops::Deref for OwnedChild { type Target = Child; fn deref(&self) -> &Child { &self.0 } }
impl std::ops::DerefMut for OwnedChild { fn deref_mut(&mut self) -> &mut Child { &mut self.0 } }
impl Drop for OwnedChild {
    fn drop(&mut self) { self.0.stdin.take(); let _ = self.0.kill(); let _ = self.0.wait(); }
}

struct Helper { stop: mpsc::Sender<()>, worker: std::thread::JoinHandle<Result<(), String>> }
static HELPER: Mutex<Option<Helper>> = Mutex::new(None);

fn nonblocking(fd: i32) -> Result<(), String> {
    extern "C" { fn fcntl(fd: i32, operation: i32, ...) -> i32; }
    #[cfg(target_os = "macos")]
    let flag = 4;
    #[cfg(not(target_os = "macos"))]
    let flag = 2048;
    let flags = unsafe { fcntl(fd, 3) };
    if flags < 0 || unsafe { fcntl(fd, 4, flags | flag) } < 0 { return Err(std::io::Error::last_os_error().to_string()); }
    Ok(())
}

fn read_available(input: &mut impl Read, output: &mut Vec<u8>, limit: usize) -> Result<(), String> {
    let mut bytes = [0_u8; 4096];
    for _ in 0..32 {
        match input.read(&mut bytes) {
            Ok(0) => break,
            Ok(count) => {
                output.extend_from_slice(&bytes[..count]);
                if output.len() > limit { output.drain(..output.len() - limit); }
            }
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => break,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {},
            Err(error) => return Err(error.to_string()),
        }
    }
    Ok(())
}

pub fn await_ready(child: &mut Child, marker: Option<&[u8]>) -> Result<(), String> {
    let result = (|| {
        nonblocking(child.stdout.as_ref().ok_or("Lid helper has no readiness pipe")?.as_raw_fd())?;
        nonblocking(child.stderr.as_ref().ok_or("Lid helper has no diagnostic pipe")?.as_raw_fd())?;
        let deadline = Instant::now() + Duration::from_millis(super::LID_SLEEP_HELPER_TIMEOUT_MS);
        let mut output = Vec::new();
        let mut errors = Vec::new();
        loop {
            if let Some(stdout) = child.stdout.as_mut() { read_available(stdout, &mut output, 256)?; }
            if let Some(stderr) = child.stderr.as_mut() { read_available(stderr, &mut errors, 4096)?; }
            if let Some(status) = child.try_wait().map_err(|error| error.to_string())? {
                return Err(format!("Lid helper exited before activation ({status}): {}", String::from_utf8_lossy(&errors).trim()));
            }
            if marker.map_or(!output.is_empty(), |marker| output.windows(marker.len()).any(|window| window == marker)) { return Ok(()); }
            if Instant::now() >= deadline { return Err("Lid helper readiness timed out".into()); }
            std::thread::sleep(Duration::from_millis(10));
        }
    })();
    if result.is_err() { child.stdin.take(); let _ = child.kill(); let _ = child.wait(); }
    result
}

pub fn start() -> Result<(), String> {
    let mut slot = HELPER.lock().map_err(|_| "Lid helper state poisoned")?;
    if let Some(helper) = slot.as_ref() { if !helper.worker.is_finished() { return Ok(()); } }
    if let Some(helper) = slot.take() { helper.worker.join().map_err(|_| "Lid helper worker panicked")??; }
    #[cfg(target_os = "macos")]
    let mut child = super::start_mac_lid_prevention()?;
    #[cfg(target_os = "linux")]
    let mut child = super::start_linux_lid_inhibit()?;
    let mut child = OwnedChild(child);
    let (stop, receiver) = mpsc::channel();
    let worker = std::thread::Builder::new().name("desktop-lid-helper".into()).spawn(move || {
        let mut output = Vec::new();
        let mut errors = Vec::new();
        loop {
            if receiver.recv_timeout(Duration::from_millis(100)) != Err(mpsc::RecvTimeoutError::Timeout) {
                child.stdin.take();
                match child.try_wait().map_err(|error| error.to_string())? {
                    Some(_) => {},
                    None => { child.kill().map_err(|error| error.to_string())?; child.wait().map_err(|error| error.to_string())?; }
                }
                return Ok(());
            }
            if let Some(stdout) = child.stdout.as_mut() { read_available(stdout, &mut output, 256)?; }
            if let Some(stderr) = child.stderr.as_mut() { read_available(stderr, &mut errors, 4096)?; }
            if let Some(status) = child.try_wait().map_err(|error| error.to_string())? {
                if let Err(error) = super::save_prevent_lid_sleep(false) { crate::diagnostics::log::warn(&error); }
                crate::diagnostics::log::warn(&format!("[power] Lid helper exited ({status}): {}", String::from_utf8_lossy(&errors).trim()));
                return Ok(());
            }
        }
    }).map_err(|error| error.to_string())?;
    *slot = Some(Helper { stop, worker });
    Ok(())
}

pub fn stop() -> Result<(), String> {
    let helper = HELPER.lock().map_err(|_| "Lid helper state poisoned")?.take();
    if let Some(helper) = helper {
        let _ = helper.stop.send(());
        helper.worker.join().map_err(|_| "Lid helper worker panicked")??;
    }
    Ok(())
}
