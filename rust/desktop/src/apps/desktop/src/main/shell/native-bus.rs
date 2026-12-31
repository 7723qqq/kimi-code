use gio::prelude::*;
use std::sync::{Arc, atomic::{AtomicBool, Ordering}};

pub struct Connection { bus: gio::DBusConnection, cancel: gio::Cancellable, context: glib::MainContext }
impl std::ops::Deref for Connection {
    type Target = gio::DBusConnection;
    fn deref(&self) -> &Self::Target { &self.bus }
}
impl Drop for Connection {
    fn drop(&mut self) {
        self.cancel.cancel();
        if !self.bus.is_closed() {
            if let Err(error) = self.bus.close_sync(None::<&gio::Cancellable>) { crate::diagnostics::log::warn(&format!("Native desktop D-Bus connection close failed: {error}")); }
        }
        for _ in 0..64 { if !self.context.pending() { break; } self.context.iteration(false); }
    }
}

pub fn connect(cancel: &gio::Cancellable) -> Result<Connection, String> {
    let address = gio::dbus_address_get_for_bus_sync(gio::BusType::Session, Some(cancel)).map_err(|error| error.to_string())?;
    let connection = gio::DBusConnection::for_address_sync(&address, gio::DBusConnectionFlags::AUTHENTICATION_CLIENT | gio::DBusConnectionFlags::MESSAGE_BUS_CONNECTION, None, Some(cancel)).map_err(|error| error.to_string())?;
    connection.set_exit_on_close(false);
    Ok(Connection { bus: connection, cancel: cancel.clone(), context: glib::MainContext::ref_thread_default() })
}

pub struct Worker {
    pub stop: Arc<AtomicBool>,
    pub cancel: gio::Cancellable,
    thread: Option<std::thread::JoinHandle<()>>,
}
impl Worker {
    pub fn start(name: &str, run: impl FnOnce(Arc<AtomicBool>, gio::Cancellable) -> Result<(), String> + Send + 'static) -> Result<Self, String> {
        let stop = Arc::new(AtomicBool::new(false));
        let cancel = gio::Cancellable::new();
        let worker_stop = stop.clone();
        let worker_cancel = cancel.clone();
        let name = name.to_string();
        let thread = std::thread::Builder::new().name(name.clone()).spawn(move || {
            let context = glib::MainContext::new();
            match context.with_thread_default(|| run(worker_stop, worker_cancel)) {
                Ok(Ok(())) => {},
                Ok(Err(error)) => crate::diagnostics::log::warn(&format!("{name}: {error}")),
                Err(error) => crate::diagnostics::log::warn(&format!("{name}: {error}")),
            }
        }).map_err(|error| error.to_string())?;
        Ok(Self { stop, cancel, thread: Some(thread) })
    }
    pub fn shutdown(&mut self) -> Result<(), String> {
        self.stop.store(true, Ordering::Release);
        self.cancel.cancel();
        if let Some(thread) = self.thread.take() { thread.join().map_err(|_| "Native desktop D-Bus worker panicked")?; }
        Ok(())
    }
}
impl Drop for Worker {
    fn drop(&mut self) { if let Err(error) = self.shutdown() { crate::diagnostics::log::warn(&error); } }
}
