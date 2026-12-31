use super::tray::{self, TrayAttention, TrayMenuItemSpec};
use gio::prelude::*;
use glib::{prelude::*, Variant};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock, RwLock, atomic::{AtomicBool, Ordering}};

const ITEM_PATH: &str = "/StatusNotifierItem";
const MENU_PATH: &str = "/StatusNotifierItem/Menu";
const ITEM_INTERFACE: &str = "org.kde.StatusNotifierItem";
const MENU_INTERFACE: &str = "com.canonical.dbusmenu";
const ITEM_XML: &str = r#"<node><interface name="org.kde.StatusNotifierItem">
<property name="Category" type="s" access="read"/><property name="Id" type="s" access="read"/><property name="Title" type="s" access="read"/><property name="Status" type="s" access="read"/><property name="WindowId" type="u" access="read"/>
<property name="IconName" type="s" access="read"/><property name="IconPixmap" type="a(iiay)" access="read"/><property name="OverlayIconName" type="s" access="read"/><property name="OverlayIconPixmap" type="a(iiay)" access="read"/>
<property name="AttentionIconName" type="s" access="read"/><property name="AttentionIconPixmap" type="a(iiay)" access="read"/><property name="AttentionMovieName" type="s" access="read"/>
<property name="ToolTip" type="(sa(iiay)ss)" access="read"/><property name="ItemIsMenu" type="b" access="read"/><property name="Menu" type="o" access="read"/>
<method name="ContextMenu"><arg type="i" direction="in"/><arg type="i" direction="in"/></method><method name="Activate"><arg type="i" direction="in"/><arg type="i" direction="in"/></method><method name="SecondaryActivate"><arg type="i" direction="in"/><arg type="i" direction="in"/></method><method name="Scroll"><arg type="i" direction="in"/><arg type="s" direction="in"/></method>
<signal name="NewTitle"/><signal name="NewIcon"/><signal name="NewAttentionIcon"/><signal name="NewOverlayIcon"/><signal name="NewToolTip"/><signal name="NewStatus"><arg type="s"/></signal>
</interface></node>"#;
const MENU_XML: &str = r#"<node><interface name="com.canonical.dbusmenu">
<property name="Version" type="u" access="read"/><property name="TextDirection" type="s" access="read"/><property name="Status" type="s" access="read"/><property name="IconThemePath" type="as" access="read"/>
<method name="GetLayout"><arg type="i" direction="in"/><arg type="i" direction="in"/><arg type="as" direction="in"/><arg type="u" direction="out"/><arg type="(ia{sv}av)" direction="out"/></method>
<method name="GetGroupProperties"><arg type="ai" direction="in"/><arg type="as" direction="in"/><arg type="a(ia{sv})" direction="out"/></method>
<method name="GetProperty"><arg type="i" direction="in"/><arg type="s" direction="in"/><arg type="v" direction="out"/></method>
<method name="Event"><arg type="i" direction="in"/><arg type="s" direction="in"/><arg type="v" direction="in"/><arg type="u" direction="in"/></method>
<method name="EventGroup"><arg type="a(isvu)" direction="in"/><arg type="ai" direction="out"/></method>
<method name="AboutToShow"><arg type="i" direction="in"/><arg type="b" direction="out"/></method>
<method name="AboutToShowGroup"><arg type="ai" direction="in"/><arg type="ai" direction="out"/><arg type="ai" direction="out"/></method>
<signal name="ItemsPropertiesUpdated"><arg type="a(ia{sv})"/><arg type="a(ias)"/></signal><signal name="LayoutUpdated"><arg type="u"/><arg type="i"/></signal><signal name="ItemActivationRequested"><arg type="i"/><arg type="u"/></signal>
</interface></node>"#;

#[derive(Default)]
struct State { attention: TrayAttention, locale: String, entries: Vec<TrayMenuItemSpec>, revision: u32, icon: Vec<(i32, i32, Vec<u8>)> }
fn state() -> &'static Arc<RwLock<State>> {
    static STATE: OnceLock<Arc<RwLock<State>>> = OnceLock::new();
    STATE.get_or_init(|| Arc::new(RwLock::new(State::default())))
}
static CREATED: AtomicBool = AtomicBool::new(false);
fn worker() -> &'static Mutex<Option<super::native_bus::Worker>> {
    static WORKER: OnceLock<Mutex<Option<super::native_bus::Worker>>> = OnceLock::new();
    WORKER.get_or_init(|| Mutex::new(None))
}

fn icon() -> Result<Vec<(i32, i32, Vec<u8>)>, String> {
    let bytes = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../apps/desktop/build/tray.png"));
    let pixbuf = gtk::gdk_pixbuf::Pixbuf::from_read(std::io::Cursor::new(bytes.as_slice())).map_err(|error| error.to_string())?;
    let (width, height, stride, channels) = (pixbuf.width(), pixbuf.height(), pixbuf.rowstride(), pixbuf.n_channels());
    if width <= 0 || height <= 0 || width > 1024 || height > 1024 || channels < 3 { return Err("Invalid native tray image".into()); }
    let source = pixbuf.read_pixel_bytes();
    let source = source.as_ref();
    let mut result = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height { for x in 0..width {
        let index = (y * stride + x * channels) as usize;
        let pixel = source.get(index..index + channels as usize).ok_or("Truncated native tray image")?;
        result.extend([if channels == 4 { pixel[3] } else { 255 }, pixel[0], pixel[1], pixel[2]]);
    } }
    Ok(vec![(width, height, result)])
}

fn properties(entry: Option<&TrayMenuItemSpec>, requested: &[String]) -> HashMap<String, Variant> {
    let mut values = HashMap::new();
    if let Some(entry) = entry {
        if entry.is_separator { values.insert("type".into(), "separator".to_variant()); }
        else { values.insert("label".into(), entry.label.to_variant()); values.insert("enabled".into(), entry.enabled.to_variant()); }
        values.insert("visible".into(), true.to_variant());
    } else { values.insert("children-display".into(), "submenu".to_variant()); }
    if !requested.is_empty() { values.retain(|key, _| requested.contains(key)); }
    values
}
fn layout(state: &State, id: i32, depth: i32, requested: &[String]) -> Option<Variant> {
    let entry = if id == 0 { None } else { Some(state.entries.get(usize::try_from(id.checked_sub(1)?).ok()?)?) };
    let children = if id == 0 && depth != 0 { state.entries.iter().enumerate().filter_map(|(index, _)| layout(state, index as i32 + 1, 0, requested)).collect::<Vec<_>>() } else { Vec::new() };
    Some((id, properties(entry, requested), children).to_variant())
}
fn activate(state: &State, id: i32, event: &str) -> bool {
    let entry = id.checked_sub(1).and_then(|id| usize::try_from(id).ok()).and_then(|index| state.entries.get(index));
    let Some(entry) = entry.filter(|entry| entry.enabled && !entry.is_separator) else { return false; };
    if event == "clicked" { super::native_actions::dispatch_tray(entry); }
    true
}
fn menu_call(state: &State, method: &str, args: &Variant) -> Option<Variant> {
    match method {
        "GetLayout" => {
            let (id, depth, names) = args.get::<(i32, i32, Vec<String>)>()?;
            Some(Variant::tuple_from_iter([state.revision.to_variant(), layout(state, id, depth, &names)?]))
        }
        "GetGroupProperties" => {
            let (mut ids, names) = args.get::<(Vec<i32>, Vec<String>)>()?;
            if ids.is_empty() { ids.extend(0..=state.entries.len() as i32); }
            let values = ids.into_iter().filter_map(|id| {
                let entry = if id == 0 { None } else { Some(state.entries.get(usize::try_from(id.checked_sub(1)?).ok()?)?) };
                Some((id, properties(entry, &names)))
            }).collect::<Vec<_>>();
            Some((values,).to_variant())
        }
        "GetProperty" => {
            let (id, name) = args.get::<(i32, String)>()?;
            let entry = if id == 0 { None } else { Some(state.entries.get(usize::try_from(id.checked_sub(1)?).ok()?)?) };
            Some((properties(entry, &[]).remove(&name)?,).to_variant())
        }
        "Event" => { let (id, event, _, _) = args.get::<(i32, String, Variant, u32)>()?; activate(state, id, &event); Some(().to_variant()) }
        "EventGroup" => {
            let (events,) = args.get::<(Vec<(i32, String, Variant, u32)>,)>()?;
            let failed = events.into_iter().filter_map(|(id, event, _, _)| (!activate(state, id, &event)).then_some(id)).collect::<Vec<_>>();
            Some((failed,).to_variant())
        }
        "AboutToShow" => Some((false,).to_variant()),
        "AboutToShowGroup" => Some((Vec::<i32>::new(), Vec::<i32>::new()).to_variant()),
        _ => None,
    }
}
fn item_property(state: &State, property: &str) -> Variant {
    match property {
        "Category" => "ApplicationStatus".to_variant(), "Id" => "kimi-code".to_variant(), "Title" => "Kimi Code".to_variant(),
        "Status" => "Active".to_variant(), "WindowId" => 0_u32.to_variant(), "ItemIsMenu" => true.to_variant(),
        "Menu" => glib::variant::ObjectPath::try_from(MENU_PATH).unwrap().to_variant(),
        "IconPixmap" | "AttentionIconPixmap" => state.icon.to_variant(),
        "OverlayIconPixmap" => Vec::<(i32, i32, Vec<u8>)>::new().to_variant(),
        "ToolTip" => ("", state.icon.clone(), "Kimi Code", tray::tray_attention_summary(&state.attention, &state.locale)).to_variant(),
        _ => "".to_variant(),
    }
}

fn register_watcher(connection: &gio::DBusConnection, cancel: &gio::Cancellable, freedesktop: bool) {
    let service = if freedesktop { "org.freedesktop.StatusNotifierWatcher" } else { "org.kde.StatusNotifierWatcher" };
    let retry_connection = connection.clone();
    let retry_cancel = cancel.clone();
    connection.call(Some(service), "/StatusNotifierWatcher", service, "RegisterStatusNotifierItem", Some(&(ITEM_PATH,).to_variant()), None, gio::DBusCallFlags::NONE, 3000, Some(cancel), move |result| {
        match result {
            Ok(_) => { CREATED.store(true, Ordering::Release); },
            Err(_) if !freedesktop && !retry_cancel.is_cancelled() => register_watcher(&retry_connection, &retry_cancel, true),
            Err(error) if !retry_cancel.is_cancelled() => { CREATED.store(false, Ordering::Release); crate::diagnostics::log::warn(&format!("Native Linux tray registration failed: {error}")); },
            _ => {},
        }
    });
}

fn run(stop: Arc<AtomicBool>, cancel: gio::Cancellable) -> Result<(), String> {
    let connection = super::native_bus::connect(&cancel)?;
    state().write().unwrap_or_else(|error| error.into_inner()).icon = icon()?;
    let item_info = gio::DBusNodeInfo::for_xml(ITEM_XML).map_err(|error| error.to_string())?.lookup_interface(ITEM_INTERFACE).ok_or("Native tray interface missing")?;
    let menu_info = gio::DBusNodeInfo::for_xml(MENU_XML).map_err(|error| error.to_string())?.lookup_interface(MENU_INTERFACE).ok_or("Native tray menu interface missing")?;
    let item = connection.register_object(ITEM_PATH, &item_info, |connection, _, _, _, method, _, invocation| {
        match method {
            "Activate" | "SecondaryActivate" => super::native_actions::dispatch_tray(&TrayMenuItemSpec { label: String::new(), enabled: true, is_separator: false, action: Some("show-window".into()), session_id: None }),
            "ContextMenu" => { let _ = connection.emit_signal(None, MENU_PATH, MENU_INTERFACE, "ItemActivationRequested", Some(&(0_i32, 0_u32).to_variant())); },
            _ => {},
        }
        invocation.return_value(Some(&().to_variant()));
    }, |_, _, _, _, property| item_property(&state().read().unwrap_or_else(|error| error.into_inner()), property), |_, _, _, _, _, _| false).map_err(|error| error.to_string())?;
    let menu = connection.register_object(MENU_PATH, &menu_info, |_, _, _, _, method, args, invocation| {
        let result = menu_call(&state().read().unwrap_or_else(|error| error.into_inner()), method, &args);
        match result { Some(value) => invocation.return_value(Some(&value)), None => invocation.return_dbus_error("com.canonical.dbusmenu.Error.InvalidArgs", "Invalid menu request") }
    }, |_, _, _, _, property| match property { "Version" => 3_u32.to_variant(), "TextDirection" => "ltr".to_variant(), "Status" => "normal".to_variant(), _ => Vec::<String>::new().to_variant() }, |_, _, _, _, _, _| false).map_err(|error| error.to_string())?;
    let watch_cancel = cancel.clone();
    let subscription = connection.signal_subscribe(Some("org.freedesktop.DBus"), Some("org.freedesktop.DBus"), Some("NameOwnerChanged"), Some("/org/freedesktop/DBus"), None, gio::DBusSignalFlags::NONE, move |connection, _, _, _, _, arguments| {
        if let Some((name, _, owner)) = arguments.get::<(String, String, String)>() {
            if matches!(name.as_str(), "org.kde.StatusNotifierWatcher" | "org.freedesktop.StatusNotifierWatcher") {
                CREATED.store(false, Ordering::Release);
                if !owner.is_empty() { register_watcher(connection, &watch_cancel, name.starts_with("org.freedesktop")); }
            }
        }
    });
    register_watcher(&connection, &cancel, false);
    let context = glib::MainContext::ref_thread_default();
    let mut revision = 0;
    while !stop.load(Ordering::Acquire) && !connection.is_closed() {
        for _ in 0..64 { if !context.pending() { break; } context.iteration(false); }
        let next = state().read().unwrap_or_else(|error| error.into_inner()).revision;
        if next != revision {
            revision = next;
            connection.emit_signal(None, MENU_PATH, MENU_INTERFACE, "LayoutUpdated", Some(&(revision, 0_i32).to_variant())).map_err(|error| error.to_string())?;
            connection.emit_signal(None, ITEM_PATH, ITEM_INTERFACE, "NewToolTip", Some(&().to_variant())).map_err(|error| error.to_string())?;
        }
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
    CREATED.store(false, Ordering::Release);
    connection.signal_unsubscribe(subscription);
    connection.unregister_object(menu).map_err(|error| error.to_string())?;
    connection.unregister_object(item).map_err(|error| error.to_string())?;
    let closed = connection.close_sync(None::<&gio::Cancellable>).map_err(|error| error.to_string());
    for _ in 0..64 { if !context.pending() { break; } context.iteration(false); }
    closed
}

pub fn initialize() -> Result<(), String> {
    let mut worker = worker().lock().map_err(|_| "Native Linux tray worker poisoned")?;
    if worker.is_none() { *worker = Some(super::native_bus::Worker::start("desktop-tray-linux", run)?); }
    Ok(())
}
pub fn synchronize(attention: &TrayAttention, locale: &str) {
    let mut state = state().write().unwrap_or_else(|error| error.into_inner());
    if state.attention == *attention && state.locale == locale { return; }
    state.entries = tray::build_tray_menu(attention, locale);
    state.attention = attention.clone();
    state.locale = locale.into();
    state.revision = state.revision.wrapping_add(1).max(1);
}
pub fn created() -> bool { CREATED.load(Ordering::Acquire) }
pub fn shutdown() -> Result<(), String> {
    if let Some(mut worker) = worker().lock().map_err(|_| "Native Linux tray worker poisoned")?.take() { worker.shutdown()?; }
    CREATED.store(false, Ordering::Release);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[core::prelude::v1::test]
    fn native_linux_tray_menu_matches_dbus_layout_and_property_signatures() {
        let attention = TrayAttention::default();
        let state = State { entries: tray::build_tray_menu(&attention, "en"), attention, locale: "en".into(), revision: 4, icon: Vec::new() };
        let response_layout = menu_call(&state, "GetLayout", &(0_i32, -1_i32, Vec::<String>::new()).to_variant()).unwrap();
        assert_eq!(response_layout.type_().as_str(), "(u(ia{sv}av))");
        assert_eq!(item_property(&state, "Menu").type_().as_str(), "o");
        assert_eq!(item_property(&state, "ToolTip").type_().as_str(), "(sa(iiay)ss)");
        let groups = menu_call(&state, "GetGroupProperties", &(Vec::<i32>::new(), Vec::<String>::new()).to_variant()).unwrap();
        assert_eq!(groups.type_().as_str(), "(a(ia{sv}))");
        assert!(layout(&state, i32::MIN, 0, &[]).is_none());
        assert!(!activate(&state, i32::MIN, "clicked"));
    }
}
