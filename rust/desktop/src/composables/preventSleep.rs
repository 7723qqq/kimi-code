// Sleep prevention (apps/desktop/src/main/system/prevent-lid-sleep.ts, power-save-blocker.ts).

#[cfg(windows)]
fn apply_prevent_sleep(mode: &str) {
    unsafe extern "system" {
        fn SetThreadExecutionState(es_flags: u32) -> u32;
    }
    const ES_CONTINUOUS: u32 = 0x8000_0000;
    const ES_SYSTEM_REQUIRED: u32 = 0x0000_0001;
    const ES_DISPLAY_REQUIRED: u32 = 0x0000_0002;
    const ES_AWAYMODE_REQUIRED: u32 = 0x0000_0040;
    let flags = match mode {
        "prevent-display-sleep" => ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED,
        "prevent-app-suspension" => ES_CONTINUOUS | ES_AWAYMODE_REQUIRED,
        _ => ES_CONTINUOUS,
    };
    unsafe {
        SetThreadExecutionState(flags);
    }
}

#[cfg(not(windows))]
fn apply_prevent_sleep(_mode: &str) {}
#[cfg(windows)]
fn apply_prevent_sleep(mode: &str) {
    unsafe extern "system" {
        fn SetThreadExecutionState(es_flags: u32) -> u32;
    }
    const ES_CONTINUOUS: u32 = 0x8000_0000;
    const ES_SYSTEM_REQUIRED: u32 = 0x0000_0001;
    const ES_DISPLAY_REQUIRED: u32 = 0x0000_0002;
    const ES_AWAYMODE_REQUIRED: u32 = 0x0000_0040;
    let flags = match mode {
        "prevent-display-sleep" => ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED,
        "prevent-app-suspension" => ES_CONTINUOUS | ES_AWAYMODE_REQUIRED,
        _ => ES_CONTINUOUS,
    };
    unsafe {
        SetThreadExecutionState(flags);
    }
}

#[cfg(not(windows))]
fn apply_prevent_sleep(_mode: &str) {}
