use super::SleepPreventionMode;
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::os::fd::{FromRawFd, OwnedFd};

type Pointer = *mut c_void;
#[link(name = "dbus-1")]
extern "C" {
    fn dbus_threads_init_default() -> c_int;
    fn dbus_bus_get_private(kind: c_int, error: Pointer) -> Pointer;
    fn dbus_connection_set_exit_on_disconnect(connection: Pointer, enabled: c_int);
    fn dbus_connection_close(connection: Pointer);
    fn dbus_connection_unref(connection: Pointer);
    fn dbus_connection_send_with_reply_and_block(connection: Pointer, message: Pointer, timeout: c_int, error: Pointer) -> Pointer;
    fn dbus_message_new_method_call(destination: *const c_char, path: *const c_char, interface: *const c_char, method: *const c_char) -> Pointer;
    fn dbus_message_append_args(message: Pointer, first_type: c_int, ...) -> c_int;
    fn dbus_message_get_args(message: Pointer, error: Pointer, first_type: c_int, ...) -> c_int;
    fn dbus_message_get_error_name(message: Pointer) -> *const c_char;
    fn dbus_message_unref(message: Pointer);
}

struct Bus(Pointer);
impl Bus {
    fn open(system: bool) -> Result<Self, String> {
        if unsafe { dbus_threads_init_default() } == 0 { return Err("Could not initialize D-Bus thread synchronization".into()); }
        let connection = unsafe { dbus_bus_get_private(if system { 1 } else { 0 }, std::ptr::null_mut()) };
        if connection.is_null() { return Err(format!("Could not open {} D-Bus for power inhibition", if system { "system" } else { "session" })); }
        unsafe { dbus_connection_set_exit_on_disconnect(connection, 0); }
        Ok(Self(connection))
    }
    fn call(&self, message: &Message) -> Result<Message, String> {
        let reply = unsafe { dbus_connection_send_with_reply_and_block(self.0, message.0, 3000, std::ptr::null_mut()) };
        if reply.is_null() { return Err("Power inhibition D-Bus request failed or timed out".into()); }
        let reply = Message(reply);
        let error = unsafe { dbus_message_get_error_name(reply.0) };
        if !error.is_null() { return Err(format!("Power inhibition D-Bus error: {}", unsafe { CStr::from_ptr(error) }.to_string_lossy())); }
        Ok(reply)
    }
}
impl Drop for Bus {
    fn drop(&mut self) { unsafe { dbus_connection_close(self.0); dbus_connection_unref(self.0); } }
}

struct Message(Pointer);
impl Message {
    fn new(destination: &str, path: &str, interface: &str, method: &str) -> Result<Self, String> {
        let strings = [destination, path, interface, method].map(CString::new);
        let strings = strings.into_iter().collect::<Result<Vec<_>, _>>().map_err(|error| error.to_string())?;
        let message = unsafe { dbus_message_new_method_call(strings[0].as_ptr(), strings[1].as_ptr(), strings[2].as_ptr(), strings[3].as_ptr()) };
        if message.is_null() { return Err("Could not allocate power inhibition D-Bus message".into()); }
        Ok(Self(message))
    }
}
impl Drop for Message { fn drop(&mut self) { unsafe { dbus_message_unref(self.0); } } }

pub struct Inhibitor {
    sleep: Option<OwnedFd>,
    display: Option<(Bus, u32)>,
}
impl Inhibitor {
    pub fn new(mode: SleepPreventionMode) -> Result<Self, String> {
        let mut inhibitor = Self { sleep: None, display: None };
        let system = Bus::open(true)?;
        let request = Message::new("org.freedesktop.login1", "/org/freedesktop/login1", "org.freedesktop.login1.Manager", "Inhibit")?;
        let what = c"sleep".as_ptr();
        let who = c"Kimi Code".as_ptr();
        let reason = c"Kimi Code sleep prevention".as_ptr();
        let block = c"block".as_ptr();
        let appended = unsafe { dbus_message_append_args(request.0, 115, &what, 115, &who, 115, &reason, 115, &block, 0) };
        if appended == 0 { return Err("Could not encode login1 sleep inhibition".into()); }
        let reply = system.call(&request)?;
        let mut fd: c_int = -1;
        if unsafe { dbus_message_get_args(reply.0, std::ptr::null_mut(), 104, &mut fd, 0) } == 0 || fd < 0 { return Err("login1 did not return a sleep inhibitor file descriptor".into()); }
        inhibitor.sleep = Some(unsafe { OwnedFd::from_raw_fd(fd) });
        if mode == SleepPreventionMode::PreventDisplaySleep {
            let session = Bus::open(false)?;
            let request = Message::new("org.freedesktop.ScreenSaver", "/org/freedesktop/ScreenSaver", "org.freedesktop.ScreenSaver", "Inhibit")?;
            if unsafe { dbus_message_append_args(request.0, 115, &who, 115, &reason, 0) } == 0 { return Err("Could not encode display sleep inhibition".into()); }
            let reply = session.call(&request)?;
            let mut cookie = 0_u32;
            if unsafe { dbus_message_get_args(reply.0, std::ptr::null_mut(), 117, &mut cookie, 0) } == 0 { return Err("ScreenSaver did not return a display inhibitor cookie".into()); }
            inhibitor.display = Some((session, cookie));
        }
        Ok(inhibitor)
    }
    pub fn clear(&mut self) -> Result<(), String> {
        self.sleep.take();
        if let Some((session, cookie)) = self.display.take() {
            let request = Message::new("org.freedesktop.ScreenSaver", "/org/freedesktop/ScreenSaver", "org.freedesktop.ScreenSaver", "UnInhibit")?;
            if unsafe { dbus_message_append_args(request.0, 117, &cookie, 0) } == 0 { return Err("Could not encode display sleep inhibitor release".into()); }
            session.call(&request)?;
        }
        Ok(())
    }
}
impl Drop for Inhibitor {
    fn drop(&mut self) { if let Err(error) = self.clear() { crate::diagnostics::log::warn(&error); } }
}
