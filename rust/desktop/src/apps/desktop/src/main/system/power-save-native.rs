use super::SleepPreventionMode;
use std::sync::{mpsc, Mutex, OnceLock};

#[cfg(target_os = "linux")]
#[path = "power-save-linux.rs"]
mod platform;
#[cfg(target_os = "macos")]
#[path = "power-save-macos.rs"]
mod platform;

#[cfg(windows)]
mod platform {
    use super::SleepPreventionMode;
    #[link(name = "kernel32")]
    extern "system" { fn SetThreadExecutionState(flags: u32) -> u32; }
    pub struct Inhibitor;
    impl Inhibitor {
        pub fn new(mode: SleepPreventionMode) -> Result<Self, String> {
            let flags = 0x8000_0000 | 1 | if mode == SleepPreventionMode::PreventDisplaySleep { 2 } else { 0 };
            if unsafe { SetThreadExecutionState(flags) } == 0 { return Err(std::io::Error::last_os_error().to_string()); }
            Ok(Self)
        }
        pub fn clear(&mut self) -> Result<(), String> {
            if unsafe { SetThreadExecutionState(0x8000_0000) } == 0 { return Err(std::io::Error::last_os_error().to_string()); }
            Ok(())
        }
    }
}

struct Worker {
    sender: mpsc::SyncSender<(SleepPreventionMode, mpsc::SyncSender<Result<(), String>>)>,
    thread: std::thread::JoinHandle<Result<(), String>>,
    mode: SleepPreventionMode,
}

fn worker() -> &'static Mutex<Option<Worker>> {
    static WORKER: OnceLock<Mutex<Option<Worker>>> = OnceLock::new();
    WORKER.get_or_init(|| Mutex::new(None))
}

pub fn active_mode() -> SleepPreventionMode {
    worker().lock().unwrap_or_else(|error| error.into_inner()).as_ref().map_or(SleepPreventionMode::AllowSleep, |worker| worker.mode)
}

pub fn set_mode(mode: SleepPreventionMode) -> Result<(), String> {
    let mut slot = worker().lock().map_err(|_| "Power inhibition worker poisoned")?;
    if slot.is_none() && mode == SleepPreventionMode::AllowSleep { return Ok(()); }
    if slot.is_none() {
        let (sender, receiver) = mpsc::sync_channel::<(SleepPreventionMode, mpsc::SyncSender<Result<(), String>>)>(1);
        let thread = std::thread::Builder::new().name("desktop-power-inhibition".into()).spawn(move || {
            let mut inhibitor: Option<platform::Inhibitor> = None;
            while let Ok((mode, reply)) = receiver.recv() {
                let result = if mode == SleepPreventionMode::AllowSleep {
                    match inhibitor.as_mut().map(platform::Inhibitor::clear).transpose() {
                        Ok(_) => { inhibitor.take(); Ok(()) },
                        Err(error) => Err(error),
                    }
                } else {
                    match platform::Inhibitor::new(mode) {
                        Ok(next) => { inhibitor = Some(next); Ok(()) },
                        Err(error) => Err(error),
                    }
                };
                let _ = reply.send(result);
            }
            if let Some(mut inhibitor) = inhibitor { inhibitor.clear()?; }
            Ok(())
        }).map_err(|error| error.to_string())?;
        *slot = Some(Worker { sender, thread, mode: SleepPreventionMode::AllowSleep });
    }
    let worker = slot.as_mut().ok_or("Power inhibition worker did not start")?;
    if worker.mode == mode { return Ok(()); }
    let (sender, receiver) = mpsc::sync_channel(1);
    worker.sender.send((mode, sender)).map_err(|_| "Power inhibition worker stopped")?;
    receiver.recv().map_err(|_| "Power inhibition worker stopped before acknowledgement")??;
    worker.mode = mode;
    Ok(())
}

pub fn shutdown() -> Result<(), String> {
    let mut slot = worker().lock().map_err(|_| "Power inhibition worker poisoned")?;
    if let Some(Worker { sender, thread, .. }) = slot.take() {
        drop(sender);
        thread.join().map_err(|_| "Power inhibition worker panicked")??;
    }
    Ok(())
}
