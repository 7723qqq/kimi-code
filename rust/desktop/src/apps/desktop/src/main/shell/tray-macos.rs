use super::tray::{self, TrayAttention, TrayMenuItemSpec};
use objc2::{class, define_class, msg_send, sel, DefinedClass, MainThreadOnly};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_foundation::{MainThreadMarker, NSData, NSObject, NSObjectProtocol, NSString};
use std::cell::RefCell;

struct TargetIvars { items: Vec<TrayMenuItemSpec> }
define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = TargetIvars]
    #[name = "KimiNativeTrayMenuTarget"]
    struct MenuTarget;
    unsafe impl NSObjectProtocol for MenuTarget {}
    impl MenuTarget {
        #[unsafe(method(performTrayAction:))]
        fn activate(&self, item: &AnyObject) {
            let tag: isize = unsafe { msg_send![item, tag] };
            if let Ok(index) = usize::try_from(tag) {
                if let Some(item) = self.ivars().items.get(index) { super::native_actions::dispatch_tray(item); }
            }
        }
    }
);

struct Tray {
    bar: Retained<AnyObject>,
    item: Retained<AnyObject>,
    target: Option<Retained<MenuTarget>>,
    previous_target: Option<Retained<MenuTarget>>,
    last: Option<(TrayAttention, String)>,
}

impl Tray {
    fn new() -> Result<Self, String> {
        MainThreadMarker::new().ok_or("Native tray must be created on the main thread")?;
        let data = NSData::with_bytes(include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../apps/desktop/build/trayTemplate.png")));
        let raw: *mut AnyObject = unsafe { msg_send![class!(NSImage), alloc] };
        let raw: *mut AnyObject = unsafe { msg_send![raw, initWithData: &*data] };
        let image = unsafe { Retained::from_raw(raw) }.ok_or("Could not decode the native tray image")?;
        unsafe { let _: () = msg_send![&*image, setTemplate: true]; }
        let bar: Retained<AnyObject> = unsafe { msg_send![class!(NSStatusBar), systemStatusBar] };
        let item: Retained<AnyObject> = unsafe { msg_send![&*bar, statusItemWithLength: -1.0_f64] };
        let button: *mut AnyObject = unsafe { msg_send![&*item, button] };
        if button.is_null() { unsafe { let _: () = msg_send![&*bar, removeStatusItem: &*item]; } return Err("Native tray button is unavailable".into()); }
        unsafe { let _: () = msg_send![button, setImage: &*image]; }
        Ok(Self { bar, item, target: None, previous_target: None, last: None })
    }

    fn synchronize(&mut self, attention: &TrayAttention, locale: &str) -> Result<(), String> {
        if self.last.as_ref().is_some_and(|(previous, language)| previous == attention && language == locale) { return Ok(()); }
        let mtm = MainThreadMarker::new().ok_or("Native tray updates must run on the main thread")?;
        let entries = tray::build_tray_menu(attention, locale);
        let target = MenuTarget::alloc(mtm).set_ivars(TargetIvars { items: entries.clone() });
        let target: Retained<MenuTarget> = unsafe { msg_send![super(target), init] };
        let menu: Retained<AnyObject> = unsafe { msg_send![class!(NSMenu), new] };
        unsafe { let _: () = msg_send![&*menu, setAutoenablesItems: false]; }
        for (index, entry) in entries.iter().enumerate() {
            let item: Retained<AnyObject> = if entry.is_separator {
                unsafe { msg_send![class!(NSMenuItem), separatorItem] }
            } else {
                let item: *mut AnyObject = unsafe { msg_send![class!(NSMenuItem), alloc] };
                let action = entry.action.as_ref().map(|_| sel!(performTrayAction:));
                let item: *mut AnyObject = unsafe { msg_send![item, initWithTitle: &*NSString::from_str(&entry.label), action: action, keyEquivalent: &*NSString::from_str("")] };
                let item = unsafe { Retained::from_raw(item) }.ok_or("Could not create a native tray menu item")?;
                unsafe {
                    let _: () = msg_send![&*item, setTarget: &*target];
                    let _: () = msg_send![&*item, setTag: index as isize];
                    let _: () = msg_send![&*item, setEnabled: entry.enabled];
                }
                item
            };
            unsafe { let _: () = msg_send![&*menu, addItem: &*item]; }
        }
        let badge = tray::dock_badge_text(attention);
        let (_, packaged) = crate::release::pr_preview_launcher::host_identity();
        let title = if packaged { badge.clone() } else { format!("dev{badge}") };
        let summary = tray::tray_attention_summary(attention, locale);
        let tooltip = if summary.is_empty() { "Kimi Code".into() } else { format!("Kimi Code — {summary}") };
        unsafe {
            let button: *mut AnyObject = msg_send![&*self.item, button];
            let _: () = msg_send![button, setTitle: &*NSString::from_str(&title)];
            let _: () = msg_send![button, setToolTip: &*NSString::from_str(&tooltip)];
            let _: () = msg_send![&*self.item, setMenu: &*menu];
            let application: Retained<AnyObject> = msg_send![class!(NSApplication), sharedApplication];
            let dock: *mut AnyObject = msg_send![&*application, dockTile];
            let _: () = msg_send![dock, setBadgeLabel: &*NSString::from_str(&badge)];
        }
        self.previous_target = self.target.replace(target);
        self.last = Some((attention.clone(), locale.into()));
        Ok(())
    }
}
impl Drop for Tray {
    fn drop(&mut self) { unsafe { let _: () = msg_send![&*self.bar, removeStatusItem: &*self.item]; } }
}
thread_local! { static TRAY: RefCell<Option<Tray>> = const { RefCell::new(None) }; }

pub fn initialize() -> Result<(), String> {
    TRAY.with(|tray| {
        if tray.borrow().is_some() { return Ok(()); }
        *tray.borrow_mut() = Some(Tray::new()?);
        Ok(())
    })
}
pub fn synchronize(attention: &TrayAttention, locale: &str) -> Result<(), String> {
    TRAY.with(|tray| match tray.borrow_mut().as_mut() { Some(tray) => tray.synchronize(attention, locale), None => Ok(()) })
}
pub fn created() -> bool { TRAY.with(|tray| tray.borrow().is_some()) }
pub fn shutdown() { TRAY.with(|tray| { tray.borrow_mut().take(); }); }
