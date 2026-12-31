use super::SleepPreventionMode;
use std::ffi::{c_char, c_void, CString};

type CfString = *const c_void;
#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    fn CFStringCreateWithCString(allocator: *const c_void, value: *const c_char, encoding: u32) -> CfString;
    fn CFRelease(value: *const c_void);
}
#[link(name = "IOKit", kind = "framework")]
extern "C" {
    fn IOPMAssertionCreateWithName(kind: CfString, level: u32, name: CfString, id: *mut u32) -> i32;
    fn IOPMAssertionRelease(id: u32) -> i32;
}

struct StringRef(CfString);
impl StringRef {
    fn new(value: &str) -> Result<Self, String> {
        let text = CString::new(value).map_err(|error| error.to_string())?;
        let value = unsafe { CFStringCreateWithCString(std::ptr::null(), text.as_ptr(), 0x0800_0100) };
        if value.is_null() { return Err("CoreFoundation could not create power assertion text".into()); }
        Ok(Self(value))
    }
}
impl Drop for StringRef { fn drop(&mut self) { unsafe { CFRelease(self.0); } } }

pub struct Inhibitor { id: Option<u32> }
impl Inhibitor {
    pub fn new(mode: SleepPreventionMode) -> Result<Self, String> {
        let kind = StringRef::new(if mode == SleepPreventionMode::PreventDisplaySleep { "PreventUserIdleDisplaySleep" } else { "PreventUserIdleSystemSleep" })?;
        let reason = StringRef::new("Kimi Code sleep prevention")?;
        let mut id = 0;
        let status = unsafe { IOPMAssertionCreateWithName(kind.0, 255, reason.0, &mut id) };
        if status != 0 { return Err(format!("IOPM power assertion failed: {status:#x}")); }
        Ok(Self { id: Some(id) })
    }
    pub fn clear(&mut self) -> Result<(), String> {
        if let Some(id) = self.id {
            let status = unsafe { IOPMAssertionRelease(id) };
            if status != 0 { return Err(format!("IOPM power assertion release failed: {status:#x}")); }
            self.id = None;
        }
        Ok(())
    }
}
impl Drop for Inhibitor {
    fn drop(&mut self) { if let Err(error) = self.clear() { crate::diagnostics::log::warn(&error); } }
}
