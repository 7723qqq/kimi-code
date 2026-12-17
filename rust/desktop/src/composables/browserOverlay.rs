// Browser overlay menu/dialog model (apps/desktop/src/main/browser/browser-overlay*.ts).

const BROWSER_OVERLAY_GUTTER: f32 = 12.0;

const BROWSER_OVERLAY_VIEWPORT_MARGIN: f32 = 8.0;

const BROWSER_OVERLAY_PROVISIONAL_HEIGHT: f32 = 720.0;

const BROWSER_ZOOM_STEPS: [f64; 17] = [
    0.25, 0.33, 0.5, 0.67, 0.75, 0.8, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0, 4.0, 5.0,
];

#[derive(Clone, Debug)]
enum BrowserOverlayEntryData {
    Separator,
    Section {
        id: String,
        label: String,
    },
    Note {
        id: String,
        label: String,
    },
    Choices {
        id: String,
        label: String,
        icon: String,
        value: String,
        options: Vec<(String, String)>,
        disabled: bool,
        notice: Option<(String, String, String)>,
    },
    Zoom {
        id: String,
        label: String,
        icon: String,
        value: String,
        decrease_action: String,
        decrease_label: String,
        increase_action: String,
        increase_label: String,
        reset_action: String,
        reset_label: String,
        decrease_disabled: bool,
        increase_disabled: bool,
        reset_disabled: bool,
    },
    Item {
        id: String,
        label: String,
        icon: String,
        favicon: Option<String>,
        shortcut: Vec<String>,
        disabled: bool,
        selected: Option<bool>,
        danger: bool,
        starred: bool,
        keep_open: bool,
        label_ranges: Vec<(usize, usize)>,
        description_ranges: Vec<(usize, usize)>,
        metrics: Vec<(String, String)>,
        description: Option<String>,
        detail: Option<String>,
        tone: Option<String>,
        actions: Vec<BrowserOverlayActionButton>,
        progress: Option<(String, Option<f64>, bool)>,
    },
}

fn browser_overlay_item(id: &str, label: &str, icon: &str) -> BrowserOverlayEntryData {
    BrowserOverlayEntryData::Item {
        id: id.to_string(),
        label: label.to_string(),
        icon: icon.to_string(),
        favicon: None,
        shortcut: Vec::new(),
        disabled: false,
        selected: None,
        danger: false,
        starred: false,
        keep_open: false,
        label_ranges: Vec::new(),
        description_ranges: Vec::new(),
        metrics: Vec::new(),
        description: None,
        detail: None,
        tone: None,
        actions: Vec::new(),
        progress: None,
    }
}

#[derive(Clone, Debug, Default)]
struct BrowserOverlayAgentMark {
    label: String,
    hint: String,
    chosen: bool,
}

#[derive(Clone, Debug, Default)]
struct BrowserOverlayDialogInputData {
    label: String,
    value: String,
    placeholder: String,
    read_only: bool,
    single_line: bool,
}

#[derive(Clone, Debug, Default)]
struct BrowserOverlayDialogData {
    dialog_id: String,
    title: String,
    message: String,
    confirm_label: String,
    cancel_label: String,
    close_label: String,
    variant_primary: bool,
    dismissible: bool,
    single_action: bool,
    loading: bool,
    preserve_focus: bool,
    agent: Option<BrowserOverlayAgentMark>,
    input: Option<BrowserOverlayDialogInputData>,
    checkbox: Option<(String, bool, bool)>,
    auxiliary: Option<(String, bool)>,
    files: Vec<String>,
    page_dialog_id: Option<String>,
    agent_choice: Option<bool>,
    annotation: Option<BrowserCaptureData>,
}

#[derive(Clone, Debug)]
enum BrowserOverlayConfigData {
    Menu {
        menu_id: String,
        anchor: (f32, f32, f32, f32),
        placement: String,
        offset: f32,
        width: f32,
        max_height: Option<f32>,
        auto_width: bool,
        preserve_focus: bool,
        initial_focus_first: bool,
        items: Vec<BrowserOverlayEntryData>,
        footer_start: Option<usize>,
        query: String,
    },
    Dialog(BrowserOverlayDialogData),
}

#[derive(Clone, Debug)]
enum BrowserOverlayActionMsg {
    MenuItem {
        menu_id: String,
        item_id: String,
        keep_open: bool,
    },
    DialogAction {
        dialog_id: String,
        action: String,
        value: Option<String>,
        checked: Option<bool>,
    },
    Dismiss {
        reason: String,
    },
}

static BROWSER_OVERLAY_SENDER: OnceLock<Sender<BrowserOverlayActionMsg>> = OnceLock::new();

static BROWSER_DIALOG_SEQ: AtomicU64 = AtomicU64::new(0);

fn browser_overlay_send(msg: BrowserOverlayActionMsg) {
    if let Some(tx) = BROWSER_OVERLAY_SENDER.get() {
        let _ = tx.send(msg);
    }
}

struct BrowserOverlayRegistry {
    current: Option<(u64, BrowserOverlayConfigData)>,
    next_request_id: u64,
    scheme: String,
    locale: Locale,
}

fn browser_overlay_state() -> &'static Arc<std::sync::Mutex<BrowserOverlayRegistry>> {
    static STATE: OnceLock<Arc<std::sync::Mutex<BrowserOverlayRegistry>>> = OnceLock::new();
    STATE.get_or_init(|| {
        Arc::new(std::sync::Mutex::new(BrowserOverlayRegistry {
            current: None,
            next_request_id: 0,
            scheme: "system".to_string(),
            locale: Locale::En,
        }))
    })
}

fn browser_overlay_current() -> Option<(u64, BrowserOverlayConfigData)> {
    browser_overlay_state()
        .lock()
        .ok()
        .and_then(|g| g.current.clone())
}

fn browser_overlay_set(cfg: BrowserOverlayConfigData, scheme: String, locale: Locale) -> u64 {
    let identity = cfg.identity();
    let mut g = match browser_overlay_state().lock() {
        Ok(g) => g,
        Err(_) => return 0,
    };
    g.scheme = scheme;
    g.locale = locale;
    let request_id = match &g.current {
        Some((id, cur)) if cur.identity() == identity => *id,
        _ => {
            g.next_request_id += 1;
            g.next_request_id
        }
    };
    g.current = Some((request_id, cfg));
    request_id
}

fn browser_overlay_clear(request_id: u64) {
    if let Ok(mut g) = browser_overlay_state().lock() {
        if let Some((id, _)) = &g.current {
            if *id == request_id {
                g.current = None;
            }
        }
    }
}

fn browser_overlay_theme() -> (String, Locale) {
    match browser_overlay_state().lock() {
        Ok(g) => (g.scheme.clone(), g.locale),
        Err(_) => ("system".to_string(), Locale::En),
    }
}

#[derive(Clone, Debug)]
struct PendingPageDialog {
    dialog_id: String,
    tab_id: String,
    kind: String,
    origin: String,
    message: String,
    default_value: Option<String>,
    accept: Option<Vec<String>>,
    multiple: Option<bool>,
    files: Option<Vec<String>>,
    target: Option<String>,
    repeat: Option<String>,
    opened_at_ms: i64,
    user_only: bool,
    agent_choice: Option<bool>,
    linger_until: Option<std::time::Instant>,
}

fn browser_dialog_inbox() -> &'static Arc<std::sync::Mutex<Vec<PendingPageDialog>>> {
    static INBOX: OnceLock<Arc<std::sync::Mutex<Vec<PendingPageDialog>>>> = OnceLock::new();
    INBOX.get_or_init(|| Arc::new(std::sync::Mutex::new(Vec::new())))
}

fn browser_beforeunload_armed() -> &'static Arc<std::sync::Mutex<std::collections::HashSet<String>>> {
    static ARMED: OnceLock<Arc<std::sync::Mutex<std::collections::HashSet<String>>>> =
        OnceLock::new();
    ARMED.get_or_init(|| Arc::new(std::sync::Mutex::new(std::collections::HashSet::new())))
}

fn browser_unload_pending_tabs() -> &'static Arc<std::sync::Mutex<std::collections::HashSet<String>>> {
    static PENDING: OnceLock<Arc<std::sync::Mutex<std::collections::HashSet<String>>>> =
        OnceLock::new();
    PENDING.get_or_init(|| Arc::new(std::sync::Mutex::new(std::collections::HashSet::new())))
}

fn browser_unload_grants() -> &'static Arc<std::sync::Mutex<std::collections::HashMap<String, std::time::Instant>>> {
    static GRANTS: OnceLock<
        Arc<std::sync::Mutex<std::collections::HashMap<String, std::time::Instant>>>,
    > = OnceLock::new();
    GRANTS.get_or_init(|| Arc::new(std::sync::Mutex::new(std::collections::HashMap::new())))
}

fn browser_clip_text(text: &str, max: usize) -> String {
    if text.chars().count() > max {
        let cut: String = text.chars().take(max.saturating_sub(1)).collect();
        format!("{cut}…")
    } else {
        text.to_string()
    }
}

fn browser_page_origin_of(url: &str) -> String {
    if let Some(pos) = url.find("://") {
        let rest = &url[pos + 3..];
        let authority = rest.split('/').next().unwrap_or("");
        return format!("{}://{}", &url[..pos], authority);
    }
    match url.split(':').next() {
        Some(scheme) if !scheme.is_empty() => format!("{scheme}//"),
        _ => String::new(),
    }
}

fn browser_overlay_layout(
    content_w: f32,
    content_h: f32,
    anchor: (f32, f32, f32, f32),
    placement: &str,
    offset: f32,
    card_w: f32,
    card_h: f32,
    allow_flip: bool,
) -> ((f32, f32, f32, f32), String) {
    let margin = BROWSER_OVERLAY_VIEWPORT_MARGIN.max(BROWSER_OVERLAY_GUTTER);
    let placement = if placement.is_empty() {
        "bottom-end"
    } else {
        placement
    };
    let end_aligned = placement.ends_with("-end");
    let prefers_bottom = placement.starts_with("bottom-");
    let mut resolved = placement.to_string();
    let mut card_x = if end_aligned {
        anchor.0 + anchor.2 - card_w
    } else {
        anchor.0
    };
    let below_y = anchor.1 + anchor.3 + offset;
    let above_y = anchor.1 - card_h - offset;
    let mut card_y = if prefers_bottom { below_y } else { above_y };
    let preferred_fits = card_y >= margin && card_y + card_h <= content_h - margin;
    if allow_flip && !preferred_fits {
        let alternate_y = if prefers_bottom { above_y } else { below_y };
        let alternate_fits =
            alternate_y >= margin && alternate_y + card_h <= content_h - margin;
        if alternate_fits {
            card_y = alternate_y;
            resolved = format!(
                "{}-{}",
                if prefers_bottom { "top" } else { "bottom" },
                if end_aligned { "end" } else { "start" }
            );
        }
    }
    card_x = card_x
        .clamp(margin, (content_w - margin - card_w).max(margin));
    card_y = card_y
        .clamp(margin, (content_h - margin - card_h).max(margin));
    let x = (card_x - BROWSER_OVERLAY_GUTTER).max(0.0);
    let y = (card_y - BROWSER_OVERLAY_GUTTER).max(0.0);
    let w = (content_w - x).min(card_w + BROWSER_OVERLAY_GUTTER * 2.0);
    let h = (content_h - y).min(card_h + BROWSER_OVERLAY_GUTTER * 2.0);
    (((x, y, w.max(1.0), h.max(1.0))), resolved)
}

fn browser_overlay_text_width(text: &str) -> f32 {
    text.chars()
        .map(|c| if (c as u32) > 0xFF { 12.5 } else { 6.8 })
        .sum()
}

fn browser_overlay_entry_height(entry: &BrowserOverlayEntryData) -> f32 {
    match entry {
        BrowserOverlayEntryData::Separator => 9.0,
        BrowserOverlayEntryData::Section { .. } => 26.0,
        BrowserOverlayEntryData::Note { label, .. } => {
            let lines = ((label.chars().count() as f32 / 34.0).ceil()).max(1.0);
            lines * 17.0 + 10.0
        }
        BrowserOverlayEntryData::Choices { .. } => 40.0,
        BrowserOverlayEntryData::Zoom { .. } => 36.0,
        BrowserOverlayEntryData::Item {
            description,
            progress,
            ..
        } => {
            if description.is_some() || progress.is_some() {
                46.0
            } else {
                32.0
            }
        }
    }
}

fn browser_overlay_entry_text_width(entry: &BrowserOverlayEntryData) -> f32 {
    match entry {
        BrowserOverlayEntryData::Separator => 0.0,
        BrowserOverlayEntryData::Section { label, .. } | BrowserOverlayEntryData::Note { label, .. } => {
            browser_overlay_text_width(label)
        }
        BrowserOverlayEntryData::Choices {
            label, options, ..
        } => {
            browser_overlay_text_width(label)
                + options
                    .iter()
                    .map(|(_, l)| browser_overlay_text_width(l) + 18.0)
                    .sum::<f32>()
                + 96.0
        }
        BrowserOverlayEntryData::Zoom {
            label, value, ..
        } => browser_overlay_text_width(label) + browser_overlay_text_width(value) + 150.0,
        BrowserOverlayEntryData::Item {
            label,
            description,
            detail,
            shortcut,
            ..
        } => {
            let mut w = browser_overlay_text_width(label) + 64.0;
            if let Some(d) = description {
                w = w.max(browser_overlay_text_width(d) + 64.0);
            }
            if let Some(d) = detail {
                w += browser_overlay_text_width(d) + 12.0;
            }
            if !shortcut.is_empty() {
                w += shortcut.iter().map(|s| browser_overlay_text_width(s) + 14.0).sum::<f32>();
            }
            w
        }
    }
}

fn browser_overlay_menu_estimate(
    items: &[BrowserOverlayEntryData],
    requested_width: f32,
    auto_width: bool,
    max_height: Option<f32>,
    content_w: f32,
    content_h: f32,
) -> (f32, f32) {
    let max_w = (content_w - BROWSER_OVERLAY_GUTTER * 2.0).max(1.0);
    let content_est = items
        .iter()
        .map(browser_overlay_entry_text_width)
        .fold(0.0f32, f32::max);
    let card_w = if auto_width {
        content_est.clamp(180.0f32.min(max_w), requested_width.min(max_w).max(1.0))
    } else {
        requested_width.min(max_w).max(1.0)
    };
    let mut card_h: f32 = items.iter().map(browser_overlay_entry_height).sum::<f32>() + 8.0;
    let cap = max_height
        .unwrap_or(BROWSER_OVERLAY_PROVISIONAL_HEIGHT)
        .min(BROWSER_OVERLAY_PROVISIONAL_HEIGHT)
        .min((content_h - BROWSER_OVERLAY_GUTTER * 2.0).max(1.0));
    card_h = card_h.min(cap.max(1.0));
    (card_w, card_h.max(36.0))
}

fn browser_overlay_dialog_estimate(d: &BrowserOverlayDialogData, avail_w: f32) -> (f32, f32) {
    let card_w = 440.0f32.min((avail_w - 24.0).max(260.0));
    let msg_lines = ((d.message.chars().count() as f32 / 42.0).ceil()).max(if d.message.is_empty() { 0.0 } else { 1.0 });
    let mut h = 54.0 + msg_lines * 20.0;
    if d.agent.is_some() {
        h += 26.0;
    }
    if let Some(input) = &d.input {
        h += if input.single_line { 46.0 } else { 84.0 };
        if !input.label.is_empty() && !input.single_line {
            h += 20.0;
        }
    }
    if d.checkbox.is_some() {
        h += 30.0;
    }
    if !d.files.is_empty() {
        h += (d.files.len() as f32 * 18.0 + 16.0).min(150.0);
    }
    if d.annotation.is_some() {
        h += 320.0;
    }
    h += 62.0;
    (card_w, h)
}

fn browser_overlay_icon_glyph(icon: &str) -> &'static str {
    match icon {
        "search" | "zoom-scan" => "🔍",
        "printer" => "⎙",
        "device-desktop" => "🖥",
        "eye" => "👁",
        "screenshot" => "📷",
        "download" => "⬇",
        "history" => "🕐",
        "trash" => "🗑",
        "settings" => "⚙",
        "globe" => "🌐",
        "file-text" => "📄",
        "pointer" => "☝",
        "minus" => "−",
        "plus" => "+",
        "refresh" => "⟳",
        "close" => "✕",
        "check" => "✓",
        "star" => "★",
        "robot" => "🤖",
        "alert-triangle" => "⚠",
        "external-link" => "↗",
        _ => "",
    }
}

fn browser_overlay_enabled_indices(items: &[BrowserOverlayEntryData]) -> Vec<usize> {
    let mut out = Vec::new();
    for (ix, entry) in items.iter().enumerate() {
        let enabled = match entry {
            BrowserOverlayEntryData::Item { disabled, .. } => !*disabled,
            BrowserOverlayEntryData::Choices { disabled, .. } => !*disabled,
            BrowserOverlayEntryData::Zoom {
                decrease_disabled,
                increase_disabled,
                reset_disabled,
                ..
            } => !(*decrease_disabled && *increase_disabled && *reset_disabled),
            _ => false,
        };
        if enabled {
            out.push(ix);
        }
    }
    out
}

const BROWSER_PAGE_DIALOG_INIT_SCRIPT: &str = r#"(function(){
try{
function post(o){try{if(window.ipc&&window.ipc.postMessage){window.ipc.postMessage(JSON.stringify(o));}}catch(e){}}
function pageOrigin(){try{var o=location.origin;if(o&&o!=="null")return o;return location.protocol+"//";}catch(e){return "";}}
function clip(s,n){s=String(s==null?"":s);return s.length>n?s.slice(0,n):s;}
function notify(kind,message,defaultValue){
var d={kimiPageDialog:true,kind:kind,origin:pageOrigin(),message:clip(message,4096)};
if(defaultValue!=null)d.defaultValue=clip(defaultValue,10000);
post(d);
}
window.alert=function(m){notify("alert",m==null?"":m,null);};
window.confirm=function(m){notify("confirm",m==null?"":m,null);return false;};
window.prompt=function(m,v){notify("prompt",m==null?"":m,v==null?"":String(v));return null;};
try{
var origAdd=window.addEventListener;
window.addEventListener=function(type,listener,options){
if(type==="beforeunload"){try{post({kimiPageDialog:true,kind:"beforeunload-armed",armed:true});}catch(e){}}
return origAdd.call(window,type,listener,options);
};
}catch(e){}
if(window.onbeforeunload!=null){post({kimiPageDialog:true,kind:"beforeunload-armed",armed:true});}
}catch(e){}

#[derive(Clone, Debug)]
struct BrowserOverlayMenuData {
    menu_id: String,
    anchor: (f32, f32, f32, f32),
    placement: String,
    offset: f32,
    width: f32,
    max_height: Option<f32>,
    auto_width: bool,
    preserve_focus: bool,
    initial_focus_first: bool,
    items: Vec<BrowserOverlayEntryData>,
    footer_start: Option<usize>,
    query: String,
}

fn browser_overlay_cfg_menu(m: BrowserOverlayMenuData) -> BrowserOverlayConfigData {
    BrowserOverlayConfigData::Menu {
        menu_id: m.menu_id,
        anchor: m.anchor,
        placement: m.placement,
        offset: m.offset,
        width: m.width,
        max_height: m.max_height,
        auto_width: m.auto_width,
        preserve_focus: m.preserve_focus,
        initial_focus_first: m.initial_focus_first,
        items: m.items,
        footer_start: m.footer_start,
        query: m.query,
    }
}

fn browser_overlay_menu_of(cfg: &BrowserOverlayConfigData) -> Option<BrowserOverlayMenuData> {
    match cfg {
        BrowserOverlayConfigData::Menu {
            menu_id,
            anchor,
            placement,
            offset,
            width,
            max_height,
            auto_width,
            preserve_focus,
            initial_focus_first,
            items,
            footer_start,
            query,
        } => Some(BrowserOverlayMenuData {
            menu_id: menu_id.clone(),
            anchor: *anchor,
            placement: placement.clone(),
            offset: *offset,
            width: *width,
            max_height: *max_height,
            auto_width: *auto_width,
            preserve_focus: *preserve_focus,
            initial_focus_first: *initial_focus_first,
            items: items.clone(),
            footer_start: *footer_start,
            query: query.clone(),
        }),
        _ => None,
    }
}

fn browser_next_dialog_id() -> String {
    format!(
        "dialog-{}",
        BROWSER_DIALOG_SEQ.fetch_add(1, Ordering::Relaxed) + 1
    )
}

fn browser_now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn browser_overlay_menu_navigation_index(
    key: &str,
    shift: bool,
    index: i32,
    count: usize,
) -> Option<i32> {
    if !matches!(
        key.to_ascii_lowercase().as_str(),
        "arrowdown" | "arrowup" | "home" | "end" | "tab"
    ) {
        let lower = key.to_ascii_lowercase();
        if !matches!(lower.as_str(), "arrowdown" | "arrowup" | "home" | "end" | "tab") {
            return None;
        }
    }
    if count == 0 {
        return Some(-1);
    }
    let lower = key.to_ascii_lowercase();
    if lower == "home" {
        return Some(0);
    }
    if lower == "end" {
        return Some(count as i32 - 1);
    }
    let direction = if lower == "arrowup" || (lower == "tab" && shift) {
        -1
    } else {
        1
    };
    if index < 0 {
        return Some(if direction == -1 {
            count as i32 - 1
        } else {
            0
        });
    }
    Some(
        (index + direction + count as i32).rem_euclid(count as i32),
    )
}
const BROWSER_OVERLAY_GUTTER: f32 = 12.0;

const BROWSER_OVERLAY_VIEWPORT_MARGIN: f32 = 8.0;

const BROWSER_OVERLAY_PROVISIONAL_HEIGHT: f32 = 720.0;

const BROWSER_ZOOM_STEPS: [f64; 17] = [
    0.25, 0.33, 0.5, 0.67, 0.75, 0.8, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0, 4.0, 5.0,
];

#[derive(Clone, Debug)]
enum BrowserOverlayEntryData {
    Separator,
    Section {
        id: String,
        label: String,
    },
    Note {
        id: String,
        label: String,
    },
    Choices {
        id: String,
        label: String,
        icon: String,
        value: String,
        options: Vec<(String, String)>,
        disabled: bool,
        notice: Option<(String, String, String)>,
    },
    Zoom {
        id: String,
        label: String,
        icon: String,
        value: String,
        decrease_action: String,
        decrease_label: String,
        increase_action: String,
        increase_label: String,
        reset_action: String,
        reset_label: String,
        decrease_disabled: bool,
        increase_disabled: bool,
        reset_disabled: bool,
    },
    Item {
        id: String,
        label: String,
        icon: String,
        favicon: Option<String>,
        shortcut: Vec<String>,
        disabled: bool,
        selected: Option<bool>,
        danger: bool,
        starred: bool,
        keep_open: bool,
        label_ranges: Vec<(usize, usize)>,
        description_ranges: Vec<(usize, usize)>,
        metrics: Vec<(String, String)>,
        description: Option<String>,
        detail: Option<String>,
        tone: Option<String>,
        actions: Vec<BrowserOverlayActionButton>,
        progress: Option<(String, Option<f64>, bool)>,
    },
}

fn browser_overlay_item(id: &str, label: &str, icon: &str) -> BrowserOverlayEntryData {
    BrowserOverlayEntryData::Item {
        id: id.to_string(),
        label: label.to_string(),
        icon: icon.to_string(),
        favicon: None,
        shortcut: Vec::new(),
        disabled: false,
        selected: None,
        danger: false,
        starred: false,
        keep_open: false,
        label_ranges: Vec::new(),
        description_ranges: Vec::new(),
        metrics: Vec::new(),
        description: None,
        detail: None,
        tone: None,
        actions: Vec::new(),
        progress: None,
    }
}

#[derive(Clone, Debug, Default)]
struct BrowserOverlayAgentMark {
    label: String,
    hint: String,
    chosen: bool,
}

#[derive(Clone, Debug, Default)]
struct BrowserOverlayDialogInputData {
    label: String,
    value: String,
    placeholder: String,
    read_only: bool,
    single_line: bool,
}

#[derive(Clone, Debug, Default)]
struct BrowserOverlayDialogData {
    dialog_id: String,
    title: String,
    message: String,
    confirm_label: String,
    cancel_label: String,
    close_label: String,
    variant_primary: bool,
    dismissible: bool,
    single_action: bool,
    loading: bool,
    preserve_focus: bool,
    agent: Option<BrowserOverlayAgentMark>,
    input: Option<BrowserOverlayDialogInputData>,
    checkbox: Option<(String, bool, bool)>,
    auxiliary: Option<(String, bool)>,
    files: Vec<String>,
    page_dialog_id: Option<String>,
    agent_choice: Option<bool>,
    annotation: Option<BrowserCaptureData>,
}

#[derive(Clone, Debug)]
enum BrowserOverlayConfigData {
    Menu {
        menu_id: String,
        anchor: (f32, f32, f32, f32),
        placement: String,
        offset: f32,
        width: f32,
        max_height: Option<f32>,
        auto_width: bool,
        preserve_focus: bool,
        initial_focus_first: bool,
        items: Vec<BrowserOverlayEntryData>,
        footer_start: Option<usize>,
        query: String,
    },
    Dialog(BrowserOverlayDialogData),
}

#[derive(Clone, Debug)]
enum BrowserOverlayActionMsg {
    MenuItem {
        menu_id: String,
        item_id: String,
        keep_open: bool,
    },
    DialogAction {
        dialog_id: String,
        action: String,
        value: Option<String>,
        checked: Option<bool>,
    },
    Dismiss {
        reason: String,
    },
}

static BROWSER_OVERLAY_SENDER: OnceLock<Sender<BrowserOverlayActionMsg>> = OnceLock::new();

static BROWSER_DIALOG_SEQ: AtomicU64 = AtomicU64::new(0);

fn browser_overlay_send(msg: BrowserOverlayActionMsg) {
    if let Some(tx) = BROWSER_OVERLAY_SENDER.get() {
        let _ = tx.send(msg);
    }
}

struct BrowserOverlayRegistry {
    current: Option<(u64, BrowserOverlayConfigData)>,
    next_request_id: u64,
    scheme: String,
    locale: Locale,
}

fn browser_overlay_state() -> &'static Arc<std::sync::Mutex<BrowserOverlayRegistry>> {
    static STATE: OnceLock<Arc<std::sync::Mutex<BrowserOverlayRegistry>>> = OnceLock::new();
    STATE.get_or_init(|| {
        Arc::new(std::sync::Mutex::new(BrowserOverlayRegistry {
            current: None,
            next_request_id: 0,
            scheme: "system".to_string(),
            locale: Locale::En,
        }))
    })
}

fn browser_overlay_current() -> Option<(u64, BrowserOverlayConfigData)> {
    browser_overlay_state()
        .lock()
        .ok()
        .and_then(|g| g.current.clone())
}

fn browser_overlay_set(cfg: BrowserOverlayConfigData, scheme: String, locale: Locale) -> u64 {
    let identity = cfg.identity();
    let mut g = match browser_overlay_state().lock() {
        Ok(g) => g,
        Err(_) => return 0,
    };
    g.scheme = scheme;
    g.locale = locale;
    let request_id = match &g.current {
        Some((id, cur)) if cur.identity() == identity => *id,
        _ => {
            g.next_request_id += 1;
            g.next_request_id
        }
    };
    g.current = Some((request_id, cfg));
    request_id
}

fn browser_overlay_clear(request_id: u64) {
    if let Ok(mut g) = browser_overlay_state().lock() {
        if let Some((id, _)) = &g.current {
            if *id == request_id {
                g.current = None;
            }
        }
    }
}

fn browser_overlay_theme() -> (String, Locale) {
    match browser_overlay_state().lock() {
        Ok(g) => (g.scheme.clone(), g.locale),
        Err(_) => ("system".to_string(), Locale::En),
    }
}

#[derive(Clone, Debug)]
struct PendingPageDialog {
    dialog_id: String,
    tab_id: String,
    kind: String,
    origin: String,
    message: String,
    default_value: Option<String>,
    accept: Option<Vec<String>>,
    multiple: Option<bool>,
    files: Option<Vec<String>>,
    target: Option<String>,
    repeat: Option<String>,
    opened_at_ms: i64,
    user_only: bool,
    agent_choice: Option<bool>,
    linger_until: Option<std::time::Instant>,
}

fn browser_dialog_inbox() -> &'static Arc<std::sync::Mutex<Vec<PendingPageDialog>>> {
    static INBOX: OnceLock<Arc<std::sync::Mutex<Vec<PendingPageDialog>>>> = OnceLock::new();
    INBOX.get_or_init(|| Arc::new(std::sync::Mutex::new(Vec::new())))
}

fn browser_beforeunload_armed() -> &'static Arc<std::sync::Mutex<std::collections::HashSet<String>>> {
    static ARMED: OnceLock<Arc<std::sync::Mutex<std::collections::HashSet<String>>>> =
        OnceLock::new();
    ARMED.get_or_init(|| Arc::new(std::sync::Mutex::new(std::collections::HashSet::new())))
}

fn browser_unload_pending_tabs() -> &'static Arc<std::sync::Mutex<std::collections::HashSet<String>>> {
    static PENDING: OnceLock<Arc<std::sync::Mutex<std::collections::HashSet<String>>>> =
        OnceLock::new();
    PENDING.get_or_init(|| Arc::new(std::sync::Mutex::new(std::collections::HashSet::new())))
}

fn browser_unload_grants() -> &'static Arc<std::sync::Mutex<std::collections::HashMap<String, std::time::Instant>>> {
    static GRANTS: OnceLock<
        Arc<std::sync::Mutex<std::collections::HashMap<String, std::time::Instant>>>,
    > = OnceLock::new();
    GRANTS.get_or_init(|| Arc::new(std::sync::Mutex::new(std::collections::HashMap::new())))
}

fn browser_clip_text(text: &str, max: usize) -> String {
    if text.chars().count() > max {
        let cut: String = text.chars().take(max.saturating_sub(1)).collect();
        format!("{cut}…")
    } else {
        text.to_string()
    }
}

fn browser_page_origin_of(url: &str) -> String {
    if let Some(pos) = url.find("://") {
        let rest = &url[pos + 3..];
        let authority = rest.split('/').next().unwrap_or("");
        return format!("{}://{}", &url[..pos], authority);
    }
    match url.split(':').next() {
        Some(scheme) if !scheme.is_empty() => format!("{scheme}//"),
        _ => String::new(),
    }
}

fn browser_overlay_layout(
    content_w: f32,
    content_h: f32,
    anchor: (f32, f32, f32, f32),
    placement: &str,
    offset: f32,
    card_w: f32,
    card_h: f32,
    allow_flip: bool,
) -> ((f32, f32, f32, f32), String) {
    let margin = BROWSER_OVERLAY_VIEWPORT_MARGIN.max(BROWSER_OVERLAY_GUTTER);
    let placement = if placement.is_empty() {
        "bottom-end"
    } else {
        placement
    };
    let end_aligned = placement.ends_with("-end");
    let prefers_bottom = placement.starts_with("bottom-");
    let mut resolved = placement.to_string();
    let mut card_x = if end_aligned {
        anchor.0 + anchor.2 - card_w
    } else {
        anchor.0
    };
    let below_y = anchor.1 + anchor.3 + offset;
    let above_y = anchor.1 - card_h - offset;
    let mut card_y = if prefers_bottom { below_y } else { above_y };
    let preferred_fits = card_y >= margin && card_y + card_h <= content_h - margin;
    if allow_flip && !preferred_fits {
        let alternate_y = if prefers_bottom { above_y } else { below_y };
        let alternate_fits =
            alternate_y >= margin && alternate_y + card_h <= content_h - margin;
        if alternate_fits {
            card_y = alternate_y;
            resolved = format!(
                "{}-{}",
                if prefers_bottom { "top" } else { "bottom" },
                if end_aligned { "end" } else { "start" }
            );
        }
    }
    card_x = card_x
        .clamp(margin, (content_w - margin - card_w).max(margin));
    card_y = card_y
        .clamp(margin, (content_h - margin - card_h).max(margin));
    let x = (card_x - BROWSER_OVERLAY_GUTTER).max(0.0);
    let y = (card_y - BROWSER_OVERLAY_GUTTER).max(0.0);
    let w = (content_w - x).min(card_w + BROWSER_OVERLAY_GUTTER * 2.0);
    let h = (content_h - y).min(card_h + BROWSER_OVERLAY_GUTTER * 2.0);
    (((x, y, w.max(1.0), h.max(1.0))), resolved)
}

fn browser_overlay_text_width(text: &str) -> f32 {
    text.chars()
        .map(|c| if (c as u32) > 0xFF { 12.5 } else { 6.8 })
        .sum()
}

fn browser_overlay_entry_height(entry: &BrowserOverlayEntryData) -> f32 {
    match entry {
        BrowserOverlayEntryData::Separator => 9.0,
        BrowserOverlayEntryData::Section { .. } => 26.0,
        BrowserOverlayEntryData::Note { label, .. } => {
            let lines = ((label.chars().count() as f32 / 34.0).ceil()).max(1.0);
            lines * 17.0 + 10.0
        }
        BrowserOverlayEntryData::Choices { .. } => 40.0,
        BrowserOverlayEntryData::Zoom { .. } => 36.0,
        BrowserOverlayEntryData::Item {
            description,
            progress,
            ..
        } => {
            if description.is_some() || progress.is_some() {
                46.0
            } else {
                32.0
            }
        }
    }
}

fn browser_overlay_entry_text_width(entry: &BrowserOverlayEntryData) -> f32 {
    match entry {
        BrowserOverlayEntryData::Separator => 0.0,
        BrowserOverlayEntryData::Section { label, .. } | BrowserOverlayEntryData::Note { label, .. } => {
            browser_overlay_text_width(label)
        }
        BrowserOverlayEntryData::Choices {
            label, options, ..
        } => {
            browser_overlay_text_width(label)
                + options
                    .iter()
                    .map(|(_, l)| browser_overlay_text_width(l) + 18.0)
                    .sum::<f32>()
                + 96.0
        }
        BrowserOverlayEntryData::Zoom {
            label, value, ..
        } => browser_overlay_text_width(label) + browser_overlay_text_width(value) + 150.0,
        BrowserOverlayEntryData::Item {
            label,
            description,
            detail,
            shortcut,
            ..
        } => {
            let mut w = browser_overlay_text_width(label) + 64.0;
            if let Some(d) = description {
                w = w.max(browser_overlay_text_width(d) + 64.0);
            }
            if let Some(d) = detail {
                w += browser_overlay_text_width(d) + 12.0;
            }
            if !shortcut.is_empty() {
                w += shortcut.iter().map(|s| browser_overlay_text_width(s) + 14.0).sum::<f32>();
            }
            w
        }
    }
}

fn browser_overlay_menu_estimate(
    items: &[BrowserOverlayEntryData],
    requested_width: f32,
    auto_width: bool,
    max_height: Option<f32>,
    content_w: f32,
    content_h: f32,
) -> (f32, f32) {
    let max_w = (content_w - BROWSER_OVERLAY_GUTTER * 2.0).max(1.0);
    let content_est = items
        .iter()
        .map(browser_overlay_entry_text_width)
        .fold(0.0f32, f32::max);
    let card_w = if auto_width {
        content_est.clamp(180.0f32.min(max_w), requested_width.min(max_w).max(1.0))
    } else {
        requested_width.min(max_w).max(1.0)
    };
    let mut card_h: f32 = items.iter().map(browser_overlay_entry_height).sum::<f32>() + 8.0;
    let cap = max_height
        .unwrap_or(BROWSER_OVERLAY_PROVISIONAL_HEIGHT)
        .min(BROWSER_OVERLAY_PROVISIONAL_HEIGHT)
        .min((content_h - BROWSER_OVERLAY_GUTTER * 2.0).max(1.0));
    card_h = card_h.min(cap.max(1.0));
    (card_w, card_h.max(36.0))
}

fn browser_overlay_dialog_estimate(d: &BrowserOverlayDialogData, avail_w: f32) -> (f32, f32) {
    let card_w = 440.0f32.min((avail_w - 24.0).max(260.0));
    let msg_lines = ((d.message.chars().count() as f32 / 42.0).ceil()).max(if d.message.is_empty() { 0.0 } else { 1.0 });
    let mut h = 54.0 + msg_lines * 20.0;
    if d.agent.is_some() {
        h += 26.0;
    }
    if let Some(input) = &d.input {
        h += if input.single_line { 46.0 } else { 84.0 };
        if !input.label.is_empty() && !input.single_line {
            h += 20.0;
        }
    }
    if d.checkbox.is_some() {
        h += 30.0;
    }
    if !d.files.is_empty() {
        h += (d.files.len() as f32 * 18.0 + 16.0).min(150.0);
    }
    if d.annotation.is_some() {
        h += 320.0;
    }
    h += 62.0;
    (card_w, h)
}

fn browser_overlay_icon_glyph(icon: &str) -> &'static str {
    match icon {
        "search" | "zoom-scan" => "🔍",
        "printer" => "⎙",
        "device-desktop" => "🖥",
        "eye" => "👁",
        "screenshot" => "📷",
        "download" => "⬇",
        "history" => "🕐",
        "trash" => "🗑",
        "settings" => "⚙",
        "globe" => "🌐",
        "file-text" => "📄",
        "pointer" => "☝",
        "minus" => "−",
        "plus" => "+",
        "refresh" => "⟳",
        "close" => "✕",
        "check" => "✓",
        "star" => "★",
        "robot" => "🤖",
        "alert-triangle" => "⚠",
        "external-link" => "↗",
        _ => "",
    }
}

fn browser_overlay_enabled_indices(items: &[BrowserOverlayEntryData]) -> Vec<usize> {
    let mut out = Vec::new();
    for (ix, entry) in items.iter().enumerate() {
        let enabled = match entry {
            BrowserOverlayEntryData::Item { disabled, .. } => !*disabled,
            BrowserOverlayEntryData::Choices { disabled, .. } => !*disabled,
            BrowserOverlayEntryData::Zoom {
                decrease_disabled,
                increase_disabled,
                reset_disabled,
                ..
            } => !(*decrease_disabled && *increase_disabled && *reset_disabled),
            _ => false,
        };
        if enabled {
            out.push(ix);
        }
    }
    out
}

const BROWSER_PAGE_DIALOG_INIT_SCRIPT: &str = r#"(function(){
try{
function post(o){try{if(window.ipc&&window.ipc.postMessage){window.ipc.postMessage(JSON.stringify(o));}}catch(e){}}
function pageOrigin(){try{var o=location.origin;if(o&&o!=="null")return o;return location.protocol+"//";}catch(e){return "";}}
function clip(s,n){s=String(s==null?"":s);return s.length>n?s.slice(0,n):s;}
function notify(kind,message,defaultValue){
var d={kimiPageDialog:true,kind:kind,origin:pageOrigin(),message:clip(message,4096)};
if(defaultValue!=null)d.defaultValue=clip(defaultValue,10000);
post(d);
}
window.alert=function(m){notify("alert",m==null?"":m,null);};
window.confirm=function(m){notify("confirm",m==null?"":m,null);return false;};
window.prompt=function(m,v){notify("prompt",m==null?"":m,v==null?"":String(v));return null;};
try{
var origAdd=window.addEventListener;
window.addEventListener=function(type,listener,options){
if(type==="beforeunload"){try{post({kimiPageDialog:true,kind:"beforeunload-armed",armed:true});}catch(e){}}
return origAdd.call(window,type,listener,options);
};
}catch(e){}
if(window.onbeforeunload!=null){post({kimiPageDialog:true,kind:"beforeunload-armed",armed:true});}
}catch(e){}

#[derive(Clone, Debug)]
struct BrowserOverlayMenuData {
    menu_id: String,
    anchor: (f32, f32, f32, f32),
    placement: String,
    offset: f32,
    width: f32,
    max_height: Option<f32>,
    auto_width: bool,
    preserve_focus: bool,
    initial_focus_first: bool,
    items: Vec<BrowserOverlayEntryData>,
    footer_start: Option<usize>,
    query: String,
}

fn browser_overlay_cfg_menu(m: BrowserOverlayMenuData) -> BrowserOverlayConfigData {
    BrowserOverlayConfigData::Menu {
        menu_id: m.menu_id,
        anchor: m.anchor,
        placement: m.placement,
        offset: m.offset,
        width: m.width,
        max_height: m.max_height,
        auto_width: m.auto_width,
        preserve_focus: m.preserve_focus,
        initial_focus_first: m.initial_focus_first,
        items: m.items,
        footer_start: m.footer_start,
        query: m.query,
    }
}

fn browser_overlay_menu_of(cfg: &BrowserOverlayConfigData) -> Option<BrowserOverlayMenuData> {
    match cfg {
        BrowserOverlayConfigData::Menu {
            menu_id,
            anchor,
            placement,
            offset,
            width,
            max_height,
            auto_width,
            preserve_focus,
            initial_focus_first,
            items,
            footer_start,
            query,
        } => Some(BrowserOverlayMenuData {
            menu_id: menu_id.clone(),
            anchor: *anchor,
            placement: placement.clone(),
            offset: *offset,
            width: *width,
            max_height: *max_height,
            auto_width: *auto_width,
            preserve_focus: *preserve_focus,
            initial_focus_first: *initial_focus_first,
            items: items.clone(),
            footer_start: *footer_start,
            query: query.clone(),
        }),
        _ => None,
    }
}

fn browser_next_dialog_id() -> String {
    format!(
        "dialog-{}",
        BROWSER_DIALOG_SEQ.fetch_add(1, Ordering::Relaxed) + 1
    )
}

fn browser_now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn browser_overlay_menu_navigation_index(
    key: &str,
    shift: bool,
    index: i32,
    count: usize,
) -> Option<i32> {
    if !matches!(
        key.to_ascii_lowercase().as_str(),
        "arrowdown" | "arrowup" | "home" | "end" | "tab"
    ) {
        let lower = key.to_ascii_lowercase();
        if !matches!(lower.as_str(), "arrowdown" | "arrowup" | "home" | "end" | "tab") {
            return None;
        }
    }
    if count == 0 {
        return Some(-1);
    }
    let lower = key.to_ascii_lowercase();
    if lower == "home" {
        return Some(0);
    }
    if lower == "end" {
        return Some(count as i32 - 1);
    }
    let direction = if lower == "arrowup" || (lower == "tab" && shift) {
        -1
    } else {
        1
    };
    if index < 0 {
        return Some(if direction == -1 {
            count as i32 - 1
        } else {
            0
        });
    }
    Some(
        (index + direction + count as i32).rem_euclid(count as i32),
    )
}
const BROWSER_OVERLAY_GUTTER: f32 = 12.0;

const BROWSER_OVERLAY_VIEWPORT_MARGIN: f32 = 8.0;

const BROWSER_OVERLAY_PROVISIONAL_HEIGHT: f32 = 720.0;

const BROWSER_ZOOM_STEPS: [f64; 17] = [
    0.25, 0.33, 0.5, 0.67, 0.75, 0.8, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0, 4.0, 5.0,
];

#[derive(Clone, Debug)]
enum BrowserOverlayEntryData {
    Separator,
    Section {
        id: String,
        label: String,
    },
    Note {
        id: String,
        label: String,
    },
    Choices {
        id: String,
        label: String,
        icon: String,
        value: String,
        options: Vec<(String, String)>,
        disabled: bool,
        notice: Option<(String, String, String)>,
    },
    Zoom {
        id: String,
        label: String,
        icon: String,
        value: String,
        decrease_action: String,
        decrease_label: String,
        increase_action: String,
        increase_label: String,
        reset_action: String,
        reset_label: String,
        decrease_disabled: bool,
        increase_disabled: bool,
        reset_disabled: bool,
    },
    Item {
        id: String,
        label: String,
        icon: String,
        favicon: Option<String>,
        shortcut: Vec<String>,
        disabled: bool,
        selected: Option<bool>,
        danger: bool,
        starred: bool,
        keep_open: bool,
        label_ranges: Vec<(usize, usize)>,
        description_ranges: Vec<(usize, usize)>,
        metrics: Vec<(String, String)>,
        description: Option<String>,
        detail: Option<String>,
        tone: Option<String>,
        actions: Vec<BrowserOverlayActionButton>,
        progress: Option<(String, Option<f64>, bool)>,
    },
}

fn browser_overlay_item(id: &str, label: &str, icon: &str) -> BrowserOverlayEntryData {
    BrowserOverlayEntryData::Item {
        id: id.to_string(),
        label: label.to_string(),
        icon: icon.to_string(),
        favicon: None,
        shortcut: Vec::new(),
        disabled: false,
        selected: None,
        danger: false,
        starred: false,
        keep_open: false,
        label_ranges: Vec::new(),
        description_ranges: Vec::new(),
        metrics: Vec::new(),
        description: None,
        detail: None,
        tone: None,
        actions: Vec::new(),
        progress: None,
    }
}

#[derive(Clone, Debug, Default)]
struct BrowserOverlayAgentMark {
    label: String,
    hint: String,
    chosen: bool,
}

#[derive(Clone, Debug, Default)]
struct BrowserOverlayDialogInputData {
    label: String,
    value: String,
    placeholder: String,
    read_only: bool,
    single_line: bool,
}

#[derive(Clone, Debug, Default)]
struct BrowserOverlayDialogData {
    dialog_id: String,
    title: String,
    message: String,
    confirm_label: String,
    cancel_label: String,
    close_label: String,
    variant_primary: bool,
    dismissible: bool,
    single_action: bool,
    loading: bool,
    preserve_focus: bool,
    agent: Option<BrowserOverlayAgentMark>,
    input: Option<BrowserOverlayDialogInputData>,
    checkbox: Option<(String, bool, bool)>,
    auxiliary: Option<(String, bool)>,
    files: Vec<String>,
    page_dialog_id: Option<String>,
    agent_choice: Option<bool>,
    annotation: Option<BrowserCaptureData>,
}

#[derive(Clone, Debug)]
enum BrowserOverlayConfigData {
    Menu {
        menu_id: String,
        anchor: (f32, f32, f32, f32),
        placement: String,
        offset: f32,
        width: f32,
        max_height: Option<f32>,
        auto_width: bool,
        preserve_focus: bool,
        initial_focus_first: bool,
        items: Vec<BrowserOverlayEntryData>,
        footer_start: Option<usize>,
        query: String,
    },
    Dialog(BrowserOverlayDialogData),
}

#[derive(Clone, Debug)]
enum BrowserOverlayActionMsg {
    MenuItem {
        menu_id: String,
        item_id: String,
        keep_open: bool,
    },
    DialogAction {
        dialog_id: String,
        action: String,
        value: Option<String>,
        checked: Option<bool>,
    },
    Dismiss {
        reason: String,
    },
}

static BROWSER_OVERLAY_SENDER: OnceLock<Sender<BrowserOverlayActionMsg>> = OnceLock::new();

static BROWSER_DIALOG_SEQ: AtomicU64 = AtomicU64::new(0);

fn browser_overlay_send(msg: BrowserOverlayActionMsg) {
    if let Some(tx) = BROWSER_OVERLAY_SENDER.get() {
        let _ = tx.send(msg);
    }
}

struct BrowserOverlayRegistry {
    current: Option<(u64, BrowserOverlayConfigData)>,
    next_request_id: u64,
    scheme: String,
    locale: Locale,
}

fn browser_overlay_state() -> &'static Arc<std::sync::Mutex<BrowserOverlayRegistry>> {
    static STATE: OnceLock<Arc<std::sync::Mutex<BrowserOverlayRegistry>>> = OnceLock::new();
    STATE.get_or_init(|| {
        Arc::new(std::sync::Mutex::new(BrowserOverlayRegistry {
            current: None,
            next_request_id: 0,
            scheme: "system".to_string(),
            locale: Locale::En,
        }))
    })
}

fn browser_overlay_current() -> Option<(u64, BrowserOverlayConfigData)> {
    browser_overlay_state()
        .lock()
        .ok()
        .and_then(|g| g.current.clone())
}

fn browser_overlay_set(cfg: BrowserOverlayConfigData, scheme: String, locale: Locale) -> u64 {
    let identity = cfg.identity();
    let mut g = match browser_overlay_state().lock() {
        Ok(g) => g,
        Err(_) => return 0,
    };
    g.scheme = scheme;
    g.locale = locale;
    let request_id = match &g.current {
        Some((id, cur)) if cur.identity() == identity => *id,
        _ => {
            g.next_request_id += 1;
            g.next_request_id
        }
    };
    g.current = Some((request_id, cfg));
    request_id
}

fn browser_overlay_clear(request_id: u64) {
    if let Ok(mut g) = browser_overlay_state().lock() {
        if let Some((id, _)) = &g.current {
            if *id == request_id {
                g.current = None;
            }
        }
    }
}

fn browser_overlay_theme() -> (String, Locale) {
    match browser_overlay_state().lock() {
        Ok(g) => (g.scheme.clone(), g.locale),
        Err(_) => ("system".to_string(), Locale::En),
    }
}

#[derive(Clone, Debug)]
struct PendingPageDialog {
    dialog_id: String,
    tab_id: String,
    kind: String,
    origin: String,
    message: String,
    default_value: Option<String>,
    accept: Option<Vec<String>>,
    multiple: Option<bool>,
    files: Option<Vec<String>>,
    target: Option<String>,
    repeat: Option<String>,
    opened_at_ms: i64,
    user_only: bool,
    agent_choice: Option<bool>,
    linger_until: Option<std::time::Instant>,
}

fn browser_dialog_inbox() -> &'static Arc<std::sync::Mutex<Vec<PendingPageDialog>>> {
    static INBOX: OnceLock<Arc<std::sync::Mutex<Vec<PendingPageDialog>>>> = OnceLock::new();
    INBOX.get_or_init(|| Arc::new(std::sync::Mutex::new(Vec::new())))
}

fn browser_beforeunload_armed() -> &'static Arc<std::sync::Mutex<std::collections::HashSet<String>>> {
    static ARMED: OnceLock<Arc<std::sync::Mutex<std::collections::HashSet<String>>>> =
        OnceLock::new();
    ARMED.get_or_init(|| Arc::new(std::sync::Mutex::new(std::collections::HashSet::new())))
}

fn browser_unload_pending_tabs() -> &'static Arc<std::sync::Mutex<std::collections::HashSet<String>>> {
    static PENDING: OnceLock<Arc<std::sync::Mutex<std::collections::HashSet<String>>>> =
        OnceLock::new();
    PENDING.get_or_init(|| Arc::new(std::sync::Mutex::new(std::collections::HashSet::new())))
}

fn browser_unload_grants() -> &'static Arc<std::sync::Mutex<std::collections::HashMap<String, std::time::Instant>>> {
    static GRANTS: OnceLock<
        Arc<std::sync::Mutex<std::collections::HashMap<String, std::time::Instant>>>,
    > = OnceLock::new();
    GRANTS.get_or_init(|| Arc::new(std::sync::Mutex::new(std::collections::HashMap::new())))
}

fn browser_clip_text(text: &str, max: usize) -> String {
    if text.chars().count() > max {
        let cut: String = text.chars().take(max.saturating_sub(1)).collect();
        format!("{cut}…")
    } else {
        text.to_string()
    }
}

fn browser_page_origin_of(url: &str) -> String {
    if let Some(pos) = url.find("://") {
        let rest = &url[pos + 3..];
        let authority = rest.split('/').next().unwrap_or("");
        return format!("{}://{}", &url[..pos], authority);
    }
    match url.split(':').next() {
        Some(scheme) if !scheme.is_empty() => format!("{scheme}//"),
        _ => String::new(),
    }
}

fn browser_overlay_layout(
    content_w: f32,
    content_h: f32,
    anchor: (f32, f32, f32, f32),
    placement: &str,
    offset: f32,
    card_w: f32,
    card_h: f32,
    allow_flip: bool,
) -> ((f32, f32, f32, f32), String) {
    let margin = BROWSER_OVERLAY_VIEWPORT_MARGIN.max(BROWSER_OVERLAY_GUTTER);
    let placement = if placement.is_empty() {
        "bottom-end"
    } else {
        placement
    };
    let end_aligned = placement.ends_with("-end");
    let prefers_bottom = placement.starts_with("bottom-");
    let mut resolved = placement.to_string();
    let mut card_x = if end_aligned {
        anchor.0 + anchor.2 - card_w
    } else {
        anchor.0
    };
    let below_y = anchor.1 + anchor.3 + offset;
    let above_y = anchor.1 - card_h - offset;
    let mut card_y = if prefers_bottom { below_y } else { above_y };
    let preferred_fits = card_y >= margin && card_y + card_h <= content_h - margin;
    if allow_flip && !preferred_fits {
        let alternate_y = if prefers_bottom { above_y } else { below_y };
        let alternate_fits =
            alternate_y >= margin && alternate_y + card_h <= content_h - margin;
        if alternate_fits {
            card_y = alternate_y;
            resolved = format!(
                "{}-{}",
                if prefers_bottom { "top" } else { "bottom" },
                if end_aligned { "end" } else { "start" }
            );
        }
    }
    card_x = card_x
        .clamp(margin, (content_w - margin - card_w).max(margin));
    card_y = card_y
        .clamp(margin, (content_h - margin - card_h).max(margin));
    let x = (card_x - BROWSER_OVERLAY_GUTTER).max(0.0);
    let y = (card_y - BROWSER_OVERLAY_GUTTER).max(0.0);
    let w = (content_w - x).min(card_w + BROWSER_OVERLAY_GUTTER * 2.0);
    let h = (content_h - y).min(card_h + BROWSER_OVERLAY_GUTTER * 2.0);
    (((x, y, w.max(1.0), h.max(1.0))), resolved)
}

fn browser_overlay_text_width(text: &str) -> f32 {
    text.chars()
        .map(|c| if (c as u32) > 0xFF { 12.5 } else { 6.8 })
        .sum()
}

fn browser_overlay_entry_height(entry: &BrowserOverlayEntryData) -> f32 {
    match entry {
        BrowserOverlayEntryData::Separator => 9.0,
        BrowserOverlayEntryData::Section { .. } => 26.0,
        BrowserOverlayEntryData::Note { label, .. } => {
            let lines = ((label.chars().count() as f32 / 34.0).ceil()).max(1.0);
            lines * 17.0 + 10.0
        }
        BrowserOverlayEntryData::Choices { .. } => 40.0,
        BrowserOverlayEntryData::Zoom { .. } => 36.0,
        BrowserOverlayEntryData::Item {
            description,
            progress,
            ..
        } => {
            if description.is_some() || progress.is_some() {
                46.0
            } else {
                32.0
            }
        }
    }
}

fn browser_overlay_entry_text_width(entry: &BrowserOverlayEntryData) -> f32 {
    match entry {
        BrowserOverlayEntryData::Separator => 0.0,
        BrowserOverlayEntryData::Section { label, .. } | BrowserOverlayEntryData::Note { label, .. } => {
            browser_overlay_text_width(label)
        }
        BrowserOverlayEntryData::Choices {
            label, options, ..
        } => {
            browser_overlay_text_width(label)
                + options
                    .iter()
                    .map(|(_, l)| browser_overlay_text_width(l) + 18.0)
                    .sum::<f32>()
                + 96.0
        }
        BrowserOverlayEntryData::Zoom {
            label, value, ..
        } => browser_overlay_text_width(label) + browser_overlay_text_width(value) + 150.0,
        BrowserOverlayEntryData::Item {
            label,
            description,
            detail,
            shortcut,
            ..
        } => {
            let mut w = browser_overlay_text_width(label) + 64.0;
            if let Some(d) = description {
                w = w.max(browser_overlay_text_width(d) + 64.0);
            }
            if let Some(d) = detail {
                w += browser_overlay_text_width(d) + 12.0;
            }
            if !shortcut.is_empty() {
                w += shortcut.iter().map(|s| browser_overlay_text_width(s) + 14.0).sum::<f32>();
            }
            w
        }
    }
}

fn browser_overlay_menu_estimate(
    items: &[BrowserOverlayEntryData],
    requested_width: f32,
    auto_width: bool,
    max_height: Option<f32>,
    content_w: f32,
    content_h: f32,
) -> (f32, f32) {
    let max_w = (content_w - BROWSER_OVERLAY_GUTTER * 2.0).max(1.0);
    let content_est = items
        .iter()
        .map(browser_overlay_entry_text_width)
        .fold(0.0f32, f32::max);
    let card_w = if auto_width {
        content_est.clamp(180.0f32.min(max_w), requested_width.min(max_w).max(1.0))
    } else {
        requested_width.min(max_w).max(1.0)
    };
    let mut card_h: f32 = items.iter().map(browser_overlay_entry_height).sum::<f32>() + 8.0;
    let cap = max_height
        .unwrap_or(BROWSER_OVERLAY_PROVISIONAL_HEIGHT)
        .min(BROWSER_OVERLAY_PROVISIONAL_HEIGHT)
        .min((content_h - BROWSER_OVERLAY_GUTTER * 2.0).max(1.0));
    card_h = card_h.min(cap.max(1.0));
    (card_w, card_h.max(36.0))
}

fn browser_overlay_dialog_estimate(d: &BrowserOverlayDialogData, avail_w: f32) -> (f32, f32) {
    let card_w = 440.0f32.min((avail_w - 24.0).max(260.0));
    let msg_lines = ((d.message.chars().count() as f32 / 42.0).ceil()).max(if d.message.is_empty() { 0.0 } else { 1.0 });
    let mut h = 54.0 + msg_lines * 20.0;
    if d.agent.is_some() {
        h += 26.0;
    }
    if let Some(input) = &d.input {
        h += if input.single_line { 46.0 } else { 84.0 };
        if !input.label.is_empty() && !input.single_line {
            h += 20.0;
        }
    }
    if d.checkbox.is_some() {
        h += 30.0;
    }
    if !d.files.is_empty() {
        h += (d.files.len() as f32 * 18.0 + 16.0).min(150.0);
    }
    if d.annotation.is_some() {
        h += 320.0;
    }
    h += 62.0;
    (card_w, h)
}

fn browser_overlay_icon_glyph(icon: &str) -> &'static str {
    match icon {
        "search" | "zoom-scan" => "🔍",
        "printer" => "⎙",
        "device-desktop" => "🖥",
        "eye" => "👁",
        "screenshot" => "📷",
        "download" => "⬇",
        "history" => "🕐",
        "trash" => "🗑",
        "settings" => "⚙",
        "globe" => "🌐",
        "file-text" => "📄",
        "pointer" => "☝",
        "minus" => "−",
        "plus" => "+",
        "refresh" => "⟳",
        "close" => "✕",
        "check" => "✓",
        "star" => "★",
        "robot" => "🤖",
        "alert-triangle" => "⚠",
        "external-link" => "↗",
        _ => "",
    }
}

fn browser_overlay_enabled_indices(items: &[BrowserOverlayEntryData]) -> Vec<usize> {
    let mut out = Vec::new();
    for (ix, entry) in items.iter().enumerate() {
        let enabled = match entry {
            BrowserOverlayEntryData::Item { disabled, .. } => !*disabled,
            BrowserOverlayEntryData::Choices { disabled, .. } => !*disabled,
            BrowserOverlayEntryData::Zoom {
                decrease_disabled,
                increase_disabled,
                reset_disabled,
                ..
            } => !(*decrease_disabled && *increase_disabled && *reset_disabled),
            _ => false,
        };
        if enabled {
            out.push(ix);
        }
    }
    out
}

const BROWSER_PAGE_DIALOG_INIT_SCRIPT: &str = r#"(function(){
try{
function post(o){try{if(window.ipc&&window.ipc.postMessage){window.ipc.postMessage(JSON.stringify(o));}}catch(e){}}
function pageOrigin(){try{var o=location.origin;if(o&&o!=="null")return o;return location.protocol+"//";}catch(e){return "";}}
function clip(s,n){s=String(s==null?"":s);return s.length>n?s.slice(0,n):s;}
function notify(kind,message,defaultValue){
var d={kimiPageDialog:true,kind:kind,origin:pageOrigin(),message:clip(message,4096)};
if(defaultValue!=null)d.defaultValue=clip(defaultValue,10000);
post(d);
}
window.alert=function(m){notify("alert",m==null?"":m,null);};
window.confirm=function(m){notify("confirm",m==null?"":m,null);return false;};
window.prompt=function(m,v){notify("prompt",m==null?"":m,v==null?"":String(v));return null;};
try{
var origAdd=window.addEventListener;
window.addEventListener=function(type,listener,options){
if(type==="beforeunload"){try{post({kimiPageDialog:true,kind:"beforeunload-armed",armed:true});}catch(e){}}
return origAdd.call(window,type,listener,options);
};
}catch(e){}
if(window.onbeforeunload!=null){post({kimiPageDialog:true,kind:"beforeunload-armed",armed:true});}
}catch(e){}

#[derive(Clone, Debug)]
struct BrowserOverlayMenuData {
    menu_id: String,
    anchor: (f32, f32, f32, f32),
    placement: String,
    offset: f32,
    width: f32,
    max_height: Option<f32>,
    auto_width: bool,
    preserve_focus: bool,
    initial_focus_first: bool,
    items: Vec<BrowserOverlayEntryData>,
    footer_start: Option<usize>,
    query: String,
}

fn browser_overlay_cfg_menu(m: BrowserOverlayMenuData) -> BrowserOverlayConfigData {
    BrowserOverlayConfigData::Menu {
        menu_id: m.menu_id,
        anchor: m.anchor,
        placement: m.placement,
        offset: m.offset,
        width: m.width,
        max_height: m.max_height,
        auto_width: m.auto_width,
        preserve_focus: m.preserve_focus,
        initial_focus_first: m.initial_focus_first,
        items: m.items,
        footer_start: m.footer_start,
        query: m.query,
    }
}

fn browser_overlay_menu_of(cfg: &BrowserOverlayConfigData) -> Option<BrowserOverlayMenuData> {
    match cfg {
        BrowserOverlayConfigData::Menu {
            menu_id,
            anchor,
            placement,
            offset,
            width,
            max_height,
            auto_width,
            preserve_focus,
            initial_focus_first,
            items,
            footer_start,
            query,
        } => Some(BrowserOverlayMenuData {
            menu_id: menu_id.clone(),
            anchor: *anchor,
            placement: placement.clone(),
            offset: *offset,
            width: *width,
            max_height: *max_height,
            auto_width: *auto_width,
            preserve_focus: *preserve_focus,
            initial_focus_first: *initial_focus_first,
            items: items.clone(),
            footer_start: *footer_start,
            query: query.clone(),
        }),
        _ => None,
    }
}

fn browser_next_dialog_id() -> String {
    format!(
        "dialog-{}",
        BROWSER_DIALOG_SEQ.fetch_add(1, Ordering::Relaxed) + 1
    )
}

fn browser_now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn browser_overlay_menu_navigation_index(
    key: &str,
    shift: bool,
    index: i32,
    count: usize,
) -> Option<i32> {
    if !matches!(
        key.to_ascii_lowercase().as_str(),
        "arrowdown" | "arrowup" | "home" | "end" | "tab"
    ) {
        let lower = key.to_ascii_lowercase();
        if !matches!(lower.as_str(), "arrowdown" | "arrowup" | "home" | "end" | "tab") {
            return None;
        }
    }
    if count == 0 {
        return Some(-1);
    }
    let lower = key.to_ascii_lowercase();
    if lower == "home" {
        return Some(0);
    }
    if lower == "end" {
        return Some(count as i32 - 1);
    }
    let direction = if lower == "arrowup" || (lower == "tab" && shift) {
        -1
    } else {
        1
    };
    if index < 0 {
        return Some(if direction == -1 {
            count as i32 - 1
        } else {
            0
        });
    }
    Some(
        (index + direction + count as i32).rem_euclid(count as i32),
    )
}
