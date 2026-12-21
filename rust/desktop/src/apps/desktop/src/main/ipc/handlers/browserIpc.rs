
// ---------------------------------------------------------------------------
// Shared payload shapes.
// ---------------------------------------------------------------------------

/// `isLocalFileUrl`: a parseable URL whose protocol is `file:`.
pub fn is_local_file_url(value: &str) -> bool {
    match reqwest::Url::parse(value) {
        Ok(url) => url.scheme() == "file",
        Err(_) => false,
    }
}

/// `asBrowserId`: a browser schema id, else null.
pub fn as_browser_id(value: &Value) -> Option<String> {
    if is_browser_schema_id(value) {
        value.as_str().map(str::to_string)
    } else {
        None
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserFindRequest {
    pub browser_id: String,
    pub text: String,
    pub forward: bool,
    pub find_next: bool,
}

/// `pageValidators.find`: browser id, string text <= 4096, two booleans.
pub fn parse_browser_find_request(value: &Value) -> Option<BrowserFindRequest> {
    let record = value.as_object()?;
    let browser_id = record.get("browserId")?;
    if !is_browser_schema_id(browser_id) {
        return None;
    }
    let text = record.get("text")?.as_str()?;
    if text.encode_utf16().count() > 4096 {
        return None;
    }
    Some(BrowserFindRequest {
        browser_id: browser_id.as_str()?.to_string(),
        text: text.to_string(),
        forward: record.get("forward")?.as_bool()?,
        find_next: record.get("findNext")?.as_bool()?,
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserNavigateRequest {
    pub browser_id: String,
    pub address: String,
    pub url_suffix: Option<String>,
}

/// `asBrowserNavigateRequest`: browser id, 1..=4096 address (non-blank after
/// trim), optional 4096 url suffix.
pub fn parse_browser_navigate_request(value: &Value) -> Option<BrowserNavigateRequest> {
    let record = value.as_object()?;
    let browser_id = record.get("browserId")?;
    if !is_browser_schema_id(browser_id) {
        return None;
    }
    let address = record.get("address")?.as_str()?;
    let units = address.encode_utf16().count();
    if units < 1 || units > BROWSER_STATE_URL_MAX || address.trim().is_empty() {
        return None;
    }
    let url_suffix = match record.get("urlSuffix") {
        None => None,
        Some(suffix) => {
            let suffix = suffix.as_str()?;
            if suffix.encode_utf16().count() > BROWSER_STATE_URL_MAX {
                return None;
            }
            Some(suffix.to_string())
        }
    };
    Some(BrowserNavigateRequest { browser_id: browser_id.as_str()?.to_string(), address: address.to_string(), url_suffix })
}

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserCloneRequest {
    pub source_id: String,
    pub target_id: String,
}

/// `asBrowserCloneRequest`: two browser ids that differ.
pub fn parse_browser_clone_request(value: &Value) -> Option<BrowserCloneRequest> {
    let record = value.as_object()?;
    let source_id = record.get("sourceId")?;
    let target_id = record.get("targetId")?;
    if !is_browser_schema_id(source_id) || !is_browser_schema_id(target_id) {
        return None;
    }
    let (source_id, target_id) = (source_id.as_str()?, target_id.as_str()?);
    if source_id == target_id {
        return None;
    }
    Some(BrowserCloneRequest { source_id: source_id.to_string(), target_id: target_id.to_string() })
}

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserFocusEmulationRequest {
    pub browser_id: String,
    pub enabled: bool,
}

pub fn parse_browser_focus_emulation_request(value: &Value) -> Option<BrowserFocusEmulationRequest> {
    let record = value.as_object()?;
    let browser_id = record.get("browserId")?;
    if !is_browser_schema_id(browser_id) {
        return None;
    }
    Some(BrowserFocusEmulationRequest {
        browser_id: browser_id.as_str()?.to_string(),
        enabled: record.get("enabled")?.as_bool()?,
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserZoomRequest {
    pub browser_id: String,
    pub action: String,
}

pub fn parse_browser_zoom_request(value: &Value) -> Option<BrowserZoomRequest> {
    let record = value.as_object()?;
    let browser_id = record.get("browserId")?;
    if !is_browser_schema_id(browser_id) {
        return None;
    }
    let action = record.get("action")?.as_str()?;
    if !BROWSER_ZOOM_ACTIONS.contains(&action) {
        return None;
    }
    Some(BrowserZoomRequest { browser_id: browser_id.as_str()?.to_string(), action: action.to_string() })
}

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserVisibilityRequest {
    pub browser_id: String,
    pub visible: bool,
}

pub fn parse_browser_visibility_request(value: &Value) -> Option<BrowserVisibilityRequest> {
    let record = value.as_object()?;
    let browser_id = record.get("browserId")?;
    if !is_browser_schema_id(browser_id) {
        return None;
    }
    Some(BrowserVisibilityRequest {
        browser_id: browser_id.as_str()?.to_string(),
        visible: record.get("visible")?.as_bool()?,
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserOcclusionRequest {
    pub browser_id: String,
    pub occluded: bool,
}

pub fn parse_browser_occlusion_request(value: &Value) -> Option<BrowserOcclusionRequest> {
    let record = value.as_object()?;
    let browser_id = record.get("browserId")?;
    if !is_browser_schema_id(browser_id) {
        return None;
    }
    Some(BrowserOcclusionRequest {
        browser_id: browser_id.as_str()?.to_string(),
        occluded: record.get("occluded")?.as_bool()?,
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserBoundsRequest {
    pub browser_id: String,
    pub bounds: BrowserBounds,
}

/// `asBrowserBoundsRequest`: browser id plus a bounds object, rounded.
pub fn parse_browser_bounds_request(value: &Value) -> Option<BrowserBoundsRequest> {
    let record = value.as_object()?;
    let browser_id = record.get("browserId")?;
    if !is_browser_schema_id(browser_id) {
        return None;
    }
    let bounds = as_browser_bounds(record.get("bounds")?)?;
    Some(BrowserBoundsRequest { browser_id: browser_id.as_str()?.to_string(), bounds })
}

/// `isBrowserTabCommand`: closed object with a browser id and a known action.
pub fn is_browser_tab_command(value: &Value) -> bool {
    let Some(record) = value.as_object() else {
        return false;
    };
    if record.len() != 2 {
        return false;
    }
    let Some(browser_id) = record.get("browserId") else {
        return false;
    };
    if !is_browser_schema_id(browser_id) {
        return false;
    }
    record
        .get("action")
        .and_then(Value::as_str)
        .map(|action| BROWSER_TAB_COMMAND_ACTIONS.contains(&action))
        .unwrap_or(false)
}

pub fn as_browser_tab_command(value: &Value) -> Option<BrowserTabCommand> {
    if !is_browser_tab_command(value) {
        return None;
    }
    Some(BrowserTabCommand {
        browser_id: value.get("browserId")?.as_str()?.to_string(),
        action: value.get("action")?.as_str()?.to_string(),
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserDownloadAction {
    pub id: String,
    pub action: String,
}

/// `asBrowserDownloadAction`: closed object with a 1..=128 id and known action.
pub fn as_browser_download_action(value: &Value) -> Option<BrowserDownloadAction> {
    let record = value.as_object()?;
    if record.len() != 2 {
        return None;
    }
    let id = record.get("id")?.as_str()?;
    let units = id.encode_utf16().count();
    if !(1..=BROWSER_DOWNLOAD_ID_MAX).contains(&units) {
        return None;
    }
    let action = record.get("action")?.as_str()?;
    if !BROWSER_DOWNLOAD_ACTIONS.contains(&action) {
        return None;
    }
    Some(BrowserDownloadAction { id: id.to_string(), action: action.to_string() })
}

pub fn is_browser_download_id(value: &Value) -> bool {
    value
        .as_str()
        .map(|text| (1..=BROWSER_DOWNLOAD_ID_MAX).contains(&text.encode_utf16().count()))
        .unwrap_or(false)
}

pub fn is_browser_downloads_watch(v
, String>;
    fn update_browser_device_mode(&mut self, browser_id: &str, request: &Value) -> Result<Value, String>;
    fn set_browser_occluded(&mut self, browser_id: &str, occluded: bool);
    fn set_browser_visible(&mut self, browser_id: &str, visible: bool);
    fn set_browser_bounds(&mut self, browser_id: &str, bounds: &BrowserBounds);
    fn capture_browser_screenshot(&mut self, browser_id: &str) -> Result<Value, String>;
    fn close_browser(&mut self, browser_id: &str);
    fn clear_browser_data(&mut self, browser_id: &str) -> Result<Value, String>;
    fn clear_browser_site_data(&mut self, origin: &str) -> Result<Value, String>;
    fn browser_ids_for_site(&self, origin: &str) -> Vec<String>;

    fn take_over_browser(&mut self, browser_id: &str);
    fn take_over_all_browsers(&mut self);
    fn take_over_closed_browser(&mut self, browser_id: &str);
    fn set_browser_controls(&mut self, config: &Value);
    fn mark_browser_control_ready(&mut self, sender_id: &str);
    fn handle_browser_control_takeover(&mut self, sender_id: &str, payload: &Value);
    fn handle_browser_control_download(&mut self, sender_id: &str, payload: &Value);

    fn get_browser_permission_requests(&mut self) -> Value;
    fn resolve_browser_permission_request(&mut self, decision: &Value) -> bool;
    fn list_browser_dialogs(&mut self) -> Value;
    fn respond_browser_dialog(&mut self, dialog_id: &str, response: Value, by: &str) -> String;
    fn get_browser_sites(&mut self) -> Value;
    fn get_browser_site(&mut self, origin: &str) -> Value;
    fn update_browser_site_permission(&mut self, origin: &str, permission: &str, setting: &str) -> Value;
    fn update_browser_site_autoplay(&mut self, origin: &str, setting: &str) -> Value;
    fn update_browser_site_sound(&mut self, origin: &str, setting: &str) -> Value;
    fn get_browser_system_permission_denials(&mut self) -> Value;
    fn open_browser_system_permission_settings(&mut self, permission: &str);
    fn update_browser_preferences(&mut self, patch: &Value) -> Value;
    fn get_browser_data(&mut self) -> Value;
    fn set_browser_agent_download_directory(&mut self, directory: &str) -> Value;
    fn check_browser_downloads_access(&mut self) -> Value;
    fn forget_browser_site_visits(&mut self);
    fn clear_browser_history(&mut self) -> Value;
    fn clear_browser_downloads(&mut self) -> Value;
    fn read_browser_downloads(&mut self) -> Value;
    fn get_browser_download_items(&mut self) -> Value;
    fn remove_browser_download(&mut self, download_id: &str) -> Value;
    fn control_browser_download(&mut self, id: &str, action: &str) -> Value;
    fn open_browser_download(&mut self, id: &str, action: &str, strings: DownloadDialogStrings) -> Value;
    fn retry_browser_view_download(&mut self, download_id: &str) -> Value;
    fn on_browser_downloads_changed(&mut self, listener: Box<dyn Fn()>);
    fn send_to_renderer(&mut self, channel: &str, payload: Value);
    /// `contents.on('did-start-loading' | 'destroyed', reset)` for the sender.
    fn downloads_watcher_contents(&mut self, sender_id: &str) -> Option<&mut dyn BrowserContents>;

    fn set_browser_agent_control(&mut self, enabled: bool);
    fn set_browser_subagent_control(&mut self, enabled: bool);
    fn apply_default_browser_zoom(&mut self, factor: f64);
    fn apply_browser_user_agent_preference(&mut self);
    fn apply_browser_autoplay_policy(&mut self);
    fn apply_browser_sound(&mut self);
    fn track_desktop_event(&mut self, event: &str, properties: Value);

    fn pick_browser_annotation(&mut self, browser_id: &str, options: &BrowserAnnotationPickOptions) -> Value;
    fn cancel_browser_annotation_pick(&mut self, browser_id: &str);
    fn complete_browser_annotation_capture(&mut self, id: &str, action: &str) -> Value;
    fn collect_browser_annotation_assets(&mut self, retained: &[String]);
    fn read_browser_annotation_asset(&mut self, reference_id: &str) -> Value;
    fn show_browser_annotation(&mut self, id: &str, ordinal: i64, locate: bool) -> Value;
    fn hide_browser_annotation(&mut self, reference_id: &str);
    fn read_browser_receipt(&mut self, session_id: &str, receipt_id: &str) -> Value;
    fn delete_browser_receipts(&mut self, session_id: &str) -> Value;
    fn copy_browser_receipts(&mut self, source_id: &str, target_id: &str) -> Value;

    fn handle_browser_ui_response(&mut self, sender_id: &str, payload: &Value);

    fn is_browser_overlay_sender(&self, sender_id: &str) -> bool;
    fn open_browser_overlay_menu(&mut self, request: &Value);
    fn open_browser_overlay_dialog(&mut self, request: &Value);
    fn close_browser_overlay_menu(&mut self, menu_id: &str);
    fn close_browser_overlay_dialog(&mut self, dialog_id: &str, reason: &str);
    fn request_browser_overlay_dialog_dismiss(&mut self, dialog_id: &str);
    fn request_browser_overlay_host_confirm(&mut self, sender_id: &str, request_id: f64);
    fn resolve_browser_overlay_host_confirm(&mut self, result: &Value);
    fn mark_browser_overlay_ready(&mut self, sender_id: &str);
    fn show_browser_overlay_rendered(&mut self, sender_id: &str, rendered: &Value);
    fn mark_browser_overlay_hidden(&mut self, sender_id: &str, hidden: &Value);
    fn activate_browser_overlay_item(&mut self, sender_id: &str, request: &Value);
    fn submit_browser_overlay_form(&mut self, sender_id: &str, action: &Value);
    fn dismiss_browser_overlay(&mut self, sender_id: &str, request: &Value);
    fn focus_browser_overlay(&mut self, sender_id: &str);
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserOpenDialogResult {
    pub canceled: bool,
    pub file_paths: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ShellRequest {
    OpenExternal { url: String },
    OpenPath { path: String },
    ShowItemInFolder { path: String },
}

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserTabCommand {
    pub browser_id: String,
    pub action: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DownloadDialogStrings {
    pub open_dialog: Value,
    pub blocked_dialog: Value,
    pub open_failed_dialog: Value,
}

// ---------------------------------------------------------------------------
// Local pages policy (main/browser/local-pages-policy.ts).
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct LocalPagesPolicy {
    pub is_packaged: bool,
    pub unsafe_env: Option<String>,
    pub exec_path: String,
    pub platform: String,
    /// The fuse decision; `None` until the binary is first read.
    pub fuse_disabled: Option<bool>,
    pub decision: Option<LocalPagesDecision>,
    pub privileges: bool,
    pub warnings: Vec<String>,
}

/// `readFuseWithin`: read the fuse binary, giving up after
/// `FUSE_READ_TIMEOUT_MS`. Returns the decision and the timeout warning.
pub fn read_fuse_within(exec_path: &str, platform: &str) -> (bool, Option<String>) {
    let binary = electron_fuse_binary(exec_path, platform);
    let (sender, receiver) = channel();
    std::thread::spawn(move || {
        let disabled = std::fs::read(binary)
            .map(|bytes| file_protocol_privileges_disabled(&bytes))
            .unwrap_or(false);
        let _ = sender.send(disabled);
    });
    match receiver.recv_timeout(Duration::from_millis(FUSE_READ_TIMEOUT_MS)) {
        Ok(disabled) => (disabled, None),
        Err(_) => (
            false,
            Some(format!(
                "[kimi-desktop] reading the grantFileProtocolExtraPrivileges fuse timed out after {FUSE_READ_TIMEOUT_MS}ms: local HTML pages stay off for this run"
            )),
        ),
    }
}

/// `KIMI_DESKTOP_UNSAFE_LOCAL_PAGES=1` warning, verbatim from the TS.
pub fn unsafe_local_pages_warning() -> String {
    format!(
        "[kimi-desktop] {UNSAFE_LOCAL_PAGES_ENV}=1: local HTML pages run with Electron's extra file:// privileges and can read other local files. This flag cannot reproduce shipped file:// behaviour, because grantFileProtocolExtraPrivileges is a build-time property of the binary: module scripts, workers, cross-frame DOM access, canvas tainting, service workers and storage all behave differently here than in a packaged build."
    )
}

impl LocalPagesPolicy {
    pub fn new(is_packaged: bool, unsafe_env: Option<String>, exec_path: &str, platform: &str) -> Self {
        Self {
            is_packaged,
            unsafe_env,
            exec_path: exec_path.to_string(),
            platform: platform.to_string(),
            fuse_disabled: None,
            decision: None,
            privileges: true,
            warnings: Vec::new(),
        }
    }

    fn decide(&mut self) -> LocalPagesDecision {
        let fuse_disabled = if self.is_packaged {
            match self.fuse_disabled {
                Some(value) => value,
                None => {
                    let (value, timeout_warning) = read_fuse_within(&self.exec_path, &self.platform);
                    if let Some(warning) = timeout_warning {
                        self.warnings.push(warning);
                    }
                    self.fuse_disabled = Some(value);
                    value
                }
            }
        } else {
            false
        };
        decide_local_pages(self.is_packaged, fuse_disabled, self.unsafe_env.as_deref())
    }

    /// `createLocalPagesPolicy(...)()`: the decision is computed once and
    /// cached; a disabled fuse clears the extra file:// privileges.
    pub fn allowed(&mut self) -> bool {
        if self.decision.is_none() {
            let decision = self.decide();
            if decision == LocalPagesDecision::FuseDisabled {
                self.privileges = false;
            }
            if decision == LocalPagesDecision::UnsafeEnv {
                self.warnings.push(unsafe_local_pages_warning());
            }
            self.decision = Some(decision);
        }
        self.decision != Some(LocalPagesDecision::Denied)
    }

    /// `extraPrivileges`.
    pub fn extra_privileges(&self) -> bool {
        self.privileges
    }

    /// `readFuseWithin`: the fuse binary path for the platform.
    pub fn fuse_binary(&self) -> String {
        electron_fuse_binary(&self.exec_path, &self.platform)
    }
}

pub fn local_pages_error() -> String {
    "local pages need a build with file:// privileges turned off".to_string()
}

// ---------------------------------------------------------------------------
// Download watcher state machine.
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DownloadsWatcher {
    pub watched: bool,
    pub watcher_id: Option<String>,
}

impl DownloadsWatcher {
    /// `IPC.browserWatchDownloads`: the sender may flip `watched`; a sender
    /// that already owns the watcher is left alone. Returns true when the
    /// caller must register the reset listeners on the sender's contents.
    pub fn watch(&mut self, watch: bool, sender_id: &str) -> bool {
        self.watched = watch;
        if !watch || self.watcher_id.as_deref() == Some(sender_id) {
            return false;
        }
        self.watcher_id = Some(sender_id.to_string());
        true
    }

    /// `reset` as the listeners apply it: only the owning contents resets.
    pub fn reset(&mut self, contents_id: &str) {
        if self.watcher_id.as_deref() != Some(contents_id) {
            return;
        }
        self.watcher_id = None;
        self.watched = false;
    }

    /// `onBrowserDownloadsChanged`: forward items only while watched.
    pub fn on_changed(&self) -> bool {
        self.watched
    }
}

// ---------------------------------------------------------------------------
// Preferences patch.
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserPreferencesPatch {
    pub raw: Value,
}

/// `isBrowserPreferencesPatch`: an object with only known keys and every
/// present field in range; `userAgentPresets` must be valid saved presets.
pub fn is_browser_preferences_patch(value: &Value) -> bool {
    let Some(record) = value.as_object() else {
        return false;
    };
    if !record.keys().all(|key| BROWSER_PREFERENCE_PATCH_KEYS.contains(&key.as_str())) {
        return false;
    }
    for (key, field) in record {
        let ok = match key.as_str() {
            "agentControl" | "subagentControl" | "agentLocalFiles" | "askWhereToSave" => field.is_boolean(),
            "searchEngine" => field.as_str().map(is_browser_search_engine).unwrap_or(false),
            "autoplay" => is_browser_autoplay(field),
            "sound" => is_browser_sound(field),
            "defaultZoomFactor" => field
                .as_f64()
                .map(|number| number.is_finite() && (BROWSER_DEFAULT_ZOOM_MIN..=BROWSER_DEFAULT_ZOOM_MAX).contains(&number))
                .unwrap_or(false),
            "customUserAgent" => field.is_null() || field.as_str().map(is_browser_custom_user_agent).unwrap_or(false),
            "userAgentPresets" => is_browser_user_agent_saved_presets(field),
            "agentDownloadDirectory" => field.is_null(),
            "agentDownloadLimitBytes" => match field {
                Value::Null => true,
                other => other
                    .as_f64()
                    .map(|number| number.is_finite() && number.fract() == 0.0 && number >= 1.0 && number <= MAX_SAFE_INTEGER)
                    .unwrap_or(false),
            },
            _ => false,
        };
        if !ok {
            return false;
        }
    }
    true
}

pub fn as_browser_preferences_patch(value: &Value) -> Option<BrowserPreferencesPatch> {
    is_browser_preferences_patch(value).then(|| BrowserPreferencesPatch { raw: value.clone() })
}

/// One side effect `IPC.browserUpdatePreferences` runs after the update.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreferencesEffect {
    SetAgentControl,
    SetSubagentControl,
    TakeOverAllAndApplyDefaultZoom,
    ApplyUserAgent,
    ApplyAutoplay,
    TrackAutoplayChanged,
    ApplySound,
    TrackSoundChanged,
}

/// Effects in TS declaration order for the keys present in the raw patch.
pub fn preferences_effects(patch: &Value) -> Vec<PreferencesEffect> {
    let Some(record) = patch.as_object() else {
        return Vec::new();
    };
    let mut effects = Vec::new();
    if record.contains_key("agentControl") {
        effects.push(PreferencesEffect::SetAgentControl);
    }
    if record.contains_key("subagentControl") {
        effects.push(PreferencesEffect::SetSubagentControl);
    }
    if record.contains_key("defaultZoomFactor") {
        effects.push(PreferencesEffect::TakeOverAllAndApplyDefaultZoom);
    }
    if record.contains_key("customUserAgent") {
        effects.push(PreferencesEffect::ApplyUserAgent);
    }
    if record.contains_key("autoplay") {
        effects.push(PreferencesEffect::ApplyAutoplay);
        effects.push(PreferencesEffect::TrackAutoplayChanged);
    }
    if record.contains_key("sound") {
        effects.push(PreferencesEffect::ApplySound);
        effects.push(PreferencesEffect::TrackSoundChanged);
    }
    effects
}

// ---------------------------------------------------------------------------
// Shared payload shapes.
// ---------------------------------------------------------------------------

/// `isLocalFileUrl`: a parseable URL whose protocol is `file:`.
pub fn is_local_file_url(value: &str) -> bool {
    match reqwest::Url::parse(value) {
        Ok(url) => url.scheme() == "file",
        Err(_) => false,
    }
}

/// `asBrowserId`: a browser schema id, else null.
pub fn as_browser_id(value: &Value) -> Option<String> {
    if is_browser_schema_id(value) {
        value.as_str().map(str::to_string)
    } else {
        None
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserFindRequest {
    pub browser_id: String,
    pub text: String,
    pub forward: bool,
    pub find_next: bool,
}

/// `pageValidators.find`: browser id, string text <= 4096, two booleans.
pub fn parse_browser_find_request(value: &Value) -> Option<BrowserFindRequest> {
    let record = value.as_object()?;
    let browser_id = record.get("browserId")?;
    if !is_browser_schema_id(browser_id) {
        return None;
    }
    let text = record.get("text")?.as_str()?;
    if text.encode_utf16().count() > 4096 {
        return None;
    }
    Some(BrowserFindRequest {
        browser_id: browser_id.as_str()?.to_string(),
        text: text.to_string(),
        forward: record.get("forward")?.as_bool()?,
        find_next: record.get("findNext")?.as_bool()?,
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserNavigateRequest {
    pub browser_id: String,
    pub address: String,
    pub url_suffix: Option<String>,
}

/// `asBrowserNavigateRequest`: browser id, 1..=4096 address (non-blank after
/// trim), optional 4096 url suffix.
pub fn parse_browser_navigate_request(value: &Value) -> Option<BrowserNavigateRequest> {
    let record = value.as_object()?;
    let browser_id = record.get("browserId")?;
    if !is_browser_schema_id(browser_id) {
        return None;
    }
    let address = record.get("address")?.as_str()?;
    let units = address.encode_utf16().count();
    if units < 1 || units > BROWSER_STATE_URL_MAX || address.trim().is_empty() {
        return None;
    }
    let url_suffix = match record.get("urlSuffix") {
        None => None,
        Some(suffix) => {
            let suffix = suffix.as_str()?;
            if suffix.encode_utf16().count() > BROWSER_STATE_URL_MAX {
                return None;
            }
            Some(suffix.to_string())
        }
    };
    Some(BrowserNavigateRequest { browser_id: browser_id.as_str()?.to_string(), address: address.to_string(), url_suffix })
}

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserCloneRequest {
    pub source_id: String,
    pub target_id: String,
}

/// `asBrowserCloneRequest`: two browser ids that differ.
pub fn parse_browser_clone_request(value: &Value) -> Option<BrowserCloneRequest> {
    let record = value.as_object()?;
    let source_id = record.get("sourceId")?;
    let target_id = record.get("targetId")?;
    if !is_browser_schema_id(source_id) || !is_browser_schema_id(target_id) {
        return None;
    }
    let (source_id, target_id) = (source_id.as_str()?, target_id.as_str()?);
    if source_id == target_id {
        return None;
    }
    Some(BrowserCloneRequest { source_id: source_id.to_string(), target_id: target_id.to_string() })
}

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserFocusEmulationRequest {
    pub browser_id: String,
    pub enabled: bool,
}

pub fn parse_browser_focus_emulation_request(value: &Value) -> Option<BrowserFocusEmulationRequest> {
    let record = value.as_object()?;
    let browser_id = record.get("browserId")?;
    if !is_browser_schema_id(browser_id) {
        return None;
    }
    Some(BrowserFocusEmulationRequest {
        browser_id: browser_id.as_str()?.to_string(),
        enabled: record.get("enabled")?.as_bool()?,
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserZoomRequest {
    pub browser_id: String,
    pub action: String,
}

pub fn parse_browser_zoom_request(value: &Value) -> Option<BrowserZoomRequest> {
    let record = value.as_object()?;
    let browser_id = record.get("browserId")?;
    if !is_browser_schema_id(browser_id) {
        return None;
    }
    let action = record.get("action")?.as_str()?;
    if !BROWSER_ZOOM_ACTIONS.contains(&action) {
        return None;
    }
    Some(BrowserZoomRequest { browser_id: browser_id.as_str()?.to_string(), action: action.to_string() })
}

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserVisibilityRequest {
    pub browser_id: String,
    pub visible: bool,
}

pub fn parse_browser_visibility_request(value: &Value) -> Option<BrowserVisibilityRequest> {
    let record = value.as_object()?;
    let browser_id = record.get("browserId")?;
    if !is_browser_schema_id(browser_id) {
        return None;
    }
    Some(BrowserVisibilityRequest {
        browser_id: browser_id.as_str()?.to_string(),
        visible: record.get("visible")?.as_bool()?,
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserOcclusionRequest {
    pub browser_id: String,
    pub occluded: bool,
}

pub fn parse_browser_occlusion_request(value: &Value) -> Option<BrowserOcclusionRequest> {
    let record = value.as_object()?;
    let browser_id = record.get("browserId")?;
    if !is_browser_schema_id(browser_id) {
        return None;
    }
    Some(BrowserOcclusionRequest {
        browser_id: browser_id.as_str()?.to_string(),
        occluded: record.get("occluded")?.as_bool()?,
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserBoundsRequest {
    pub browser_id: String,
    pub bounds: BrowserBounds,
}

/// `asBrowserBoundsRequest`: browser id plus a bounds object, rounded.
pub fn parse_browser_bounds_request(value: &Value) -> Option<BrowserBoundsRequest> {
    let record = value.as_object()?;
    let browser_id = record.get("browserId")?;
    if !is_browser_schema_id(browser_id) {
        return None;
    }
    let bounds = as_browser_bounds(record.get("bounds")?)?;
    Some(BrowserBoundsRequest { browser_id: browser_id.as_str()?.to_string(), bounds })
}

/// `isBrowserTabCommand`: closed object with a browser id and a known action.
pub fn is_browser_tab_command(value: &Value) -> bool {
    let Some(record) = value.as_object() else {
        return false;
    };
    if record.len() != 2 {
        return false;
    }
    let Some(browser_id) = record.get("browserId") else {
        return false;
    };
    if !is_browser_schema_id(browser_id) {
        return false;
    }
    record
        .get("action")
        .and_then(Value::as_str)
        .map(|action| BROWSER_TAB_COMMAND_ACTIONS.contains(&action))
        .unwrap_or(false)
}

pub fn as_browser_tab_command(value: &Value) -> Option<BrowserTabCommand> {
    if !is_browser_tab_command(value) {
        return None;
    }
    Some(BrowserTabCommand {
        browser_id: value.get("browserId")?.as_str()?.to_string(),
        action: value.get("action")?.as_str()?.to_string(),
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserDownloadAction {
    pub id: String,
    pub action: String,
}

/// `asBrowserDownloadAction`: closed object with a 1..=128 id and known action.
pub fn as_browser_download_action(value: &Value) -> Option<BrowserDownloadAction> {
    let record = value.as_object()?;
    if record.len() != 2 {
        return None;
    }
    let id = record.get("id")?.as_str()?;
    let units = id.encode_utf16().count();
    if !(1..=BROWSER_DOWNLOAD_ID_MAX).contains(&units) {
        return None;
    }
    let action = record.get("action")?.as_str()?;
    if !BROWSER_DOWNLOAD_ACTIONS.contains(&action) {
        return None;
    }
    Some(BrowserDownloadAction { id: id.to_string(), action: action.to_string() })
}

pub fn is_browser_download_id(value: &Value) -> bool {
    value
        .as_str()
        .map(|text| (1..=BROWSER_DOWNLOAD_ID_MAX).contains(&text.encode_utf16().count()))
        .unwrap_or(false)
}

pub fn is_browser_downloads_watch(value: &Value) -> bool {
    value.is_boolean()
}

/// `BrowserPageDialogAnswerSchema` + the handler's text merge: text is
/// forwarded only for an accepted dialog that supplied one.
#[derive(Clone, Debug, PartialEq)]
pub struct BrowserPageDialogAnswer {
    pub dialog_id: String,
    pub accept: bool,
    pub text: Option<String>,
}

pub fn parse_browser_page_dialog_answer(value: &Value) -> Option<BrowserPageDialogAnswer> {
    let answer = as_browser_page_dialog_answer(value)?;
    let text = match (&answer.text, answer.accept) {
        (Some(text), true) => Some(text.clone()),
        _ => None,
    };
    Some(BrowserPageDialogAnswer { dialog_id: answer.dialog_id, accept: answer.accept, text })
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AnnotationCompletion {
    pub id: String,
    pub action: String,
}

/// `annotationValidators.completion`.
pub fn parse_annotation_completion(value: &Value) -> Option<AnnotationCompletion> {
    let record = value.as_object()?;
    let id = record.get("id")?.as_str()?;
    if !annotation_validators::reference_id(id) {
        return None;
    }
    let action = record.get("action")?.as_str()?;
    if !annotation_validators::capture_action(action) {
        return None;
    }
    Some(AnnotationCompletion { id: id.to_string(), action: action.to_string() })
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AnnotationMarker {
    pub id: String,
    pub ordinal: i64,
    pub locate: bool,
}

/// `annotationValidators.marker`.
pub fn parse_annotation_marker(value: &Value) -> Option<AnnotationMarker> {
    let record = value.as_object()?;
    let id = record.get("id")?.as_str()?;
    if !annotation_validators::reference_id(id) {
        return None;
    }
    let ordinal = record.get("ordinal")?.as_i64()?;
    if !(1..=1_000_000).contains(&ordinal) {
        return None;
    }
    Some(AnnotationMarker { id: id.to_string(), ordinal, locate: record.get("locate")?.as_bool()? })
}

/// `annotationValidators.retainedAssets`: an array of reference ids.
pub fn parse_annotation_retained_assets(value: &Value) -> Option<Vec<String>> {
    let items = value.as_array()?;
    if items.len() > 100_000 {
        return None;
    }
    let mut retained = Vec::with_capacity(items.len());
    for item in items {
        let id = item.as_str()?;
        if !annotation_validators::reference_id(id) {
            return None;
        }
        retained.push(id.to_string());
    }
    Some(retained)
}

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserReceiptReadRequest {
    pub session_id: String,
    pub receipt_id: String,
}

pub fn parse_browser_receipt_read_request(value: &Value) -> Option<BrowserReceiptReadRequest> {
    let (session_id, receipt_id) = parse_browser_receipt_read(value)?;
    Some(BrowserReceiptReadRequest { session_id, receipt_id })
}

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserReceiptCopyRequest {
    pub source_id: String,
    pub target_id: String,
}

pub fn parse_browser_receipt_copy_request(value: &Value) -> Option<BrowserReceiptCopyRequest> {
    let (source_id, target_id) = parse_browser_receipt_copy(value)?;
    Some(BrowserReceiptCopyRequest { source_id, target_id })
}

// ---------------------------------------------------------------------------
// Overlay payload validators (shared/browser-overlay.ts).
// ---------------------------------------------------------------------------

/// `Id`: 1..=128 of `[A-Za-z0-9:_.-]`.
pub fn is_browser_overlay_id(value: &Value) -> bool {
    value
        .as_str()
        .map(|text| {
            let units = text.encode_utf16().count();
            (1..=BROWSER_OVERLAY_ID_MAX).contains(&units)
                && text.chars().all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, ':' | '_' | '.' | '-'))
        })
        .unwrap_or(false)
}

/// `asBrowserOverlayMenuId`.
pub fn as_browser_overlay_menu_id(value: &Value) -> Option<String> {
    is_browser_overlay_id(value).then(|| value.as_str().unwrap_or_default().to_string())
}

/// `asBrowserOverlayMenuRequest`: `BrowserOverlayMenuRequestSchema.Parse`
/// followed by the anchor, width, footer and item id checks.
pub fn as_browser_overlay_menu_request(value: &Value) -> Option<Value> {
    let record = value.as_object()?;
    if !is_browser_overlay_id(record.get("menuId")?) {
        return None;
    }
    let anchor = as_browser_bounds(record.get("anchor")?)?;
    let placement = match record.get("placement") {
        None => None,
        Some(item) => Some(match item.as_str()? {
            placement @ ("bottom-start" | "bottom-end" | "top-start" | "top-end") => placement.to_string(),
            _ => return None,
        }),
    };
    let initial_focus = match record.get("initialFocus") {
        None => None,
        Some(item) => Some(match item.as_str()? {
            focus @ ("none" | "first-item") => focus.to_string(),
            _ => return None,
        }),
    };
    let offset = match record.get("offset") {
        None => None,
        Some(item) => {
            let number = item.as_f64().filter(|number| number.is_finite())?;
            if !(-16.0..=32.0).contains(&number) {
                return None;
            }
            Some(number)
        }
    };
    let width = match record.get("width") {
        None => None,
        Some(item) => {
            let number = item.as_f64().filter(|number| number.is_finite())?;
            if number < 180.0 {
                return None;
            }
            Some(number)
        }
    };
    let max_height = match record.get("maxHeight") {
        None => None,
        Some(item) => {
            let number = item.as_f64()?;
            if number.fract() != 0.0 || !(1.0..=4096.0).contains(&number) {
                return None;
            }
            Some(number)
        }
    };
    let items = record.get("items")?.as_array()?;
    if items.len() > BROWSER_OVERLAY_ITEMS_MAX {
        return None;
    }
    let footer_start = match record.get("footerStart") {
        None => None,
        Some(item) => {
            let number = item.as_f64()?;
            if number.fract() != 0.0 || number < 0.0 {
                return None;
            }
            Some(number as usize)
        }
    };
    let query = match record.get("query") {
        None => None,
        Some(item) => {
            let text = item.as_str()?;
            if text.encode_utf16().count() > 1024 {
                return None;
            }
            Some(text.to_string())
        }
    };
    if let Some(width) = width {
        let cap = 640.0f64.max(if record.get("preserveFocus").and_then(Value::as_bool) == Some(true) {
            anchor.width.ceil()
        } else {
            0.0
        });
        if width > cap {
            return None;
        }
    }
    if let Some(footer_start) = footer_start {
        if footer_start > items.len() {
            return None;
        }
    }
    let model_menu = record.get("modelMenu").cloned();
    let mut ids = std::collections::HashSet::new();
    for item in items {
        for id in overlay_item_ids(item)? {
            if !ids.insert(id) {
                return None;
            }
        }
    }
    let all_separators = items
        .iter()
        .all(|item| item.get("kind").and_then(Value::as_str) == Some("separator"));
    if model_menu.is_none() && all_separators {
        return None;
    }
    let mut out = serde_json::Map::new();
    out.insert("menuId".into(), record["menuId"].clone());
    out.insert("anchor".into(), json!(anchor));
    out.insert("items".into(), Value::Array(items.clone()));
    out.insert("placement".into(), json!(placement.unwrap_or_else(|| "bottom-end".to_string())));
    out.insert("offset".into(), json!(offset.unwrap_or(4.0).round()));
    out.insert("width".into(), json!(width.unwrap_or(220.0).round()));
    if let Some(model_menu) = model_menu {
        out.insert("modelMenu".into(), model_menu);
    }
    if let Some(max_height) = max_height {
        out.insert("maxHeight".into(), json!(max_height));
    }
    if record.get("refresh").and_then(Value::as_bool) == Some(true) {
        out.insert("refresh".into(), json!(true));
    }
    if let Some(initial_focus) = initial_focus {
        out.insert("initialFocus".into(), json!(initial_focus));
    }
    if record.get("autoWidth").and_then(Value::as_bool) == Some(true) {
        out.insert("autoWidth".into(), json!(true));
    }
    if record.get("preserveFocus").and_then(Value::as_bool) == Some(true) {
        out.insert("preserveFocus".into(), json!(true));
    }
    if record.get("submitOnCtrlEnter").and_then(Value::as_bool) == Some(true) {
        out.insert("submitOnCtrlEnter".into(), json!(true));
    }
    if let Some(footer_start) = footer_start {
        out.insert("footerStart".into(), json!(footer_start));
    }
    if let Some(query) = query {
        if !query.is_empty() {
            out.insert("query".into(), json!(query));
        }
    }
    Some(Value::Object(out))
}

/// The ids one menu item contributes to the uniqueness check; `None` when the
/// item itself fails its schema.
fn overlay_item_ids(item: &Value) -> Option<Vec<String>> {
    let record = item.as_object()?;
    let kind = record.get("kind").and_then(Value::as_str)?;
    let id = |value: Option<&Value>| -> Option<String> {
        let text = value?.as_str()?;
        is_browser_overlay_id(&Value::String(text.to_string())).then(|| text.to_string())
    };
    match kind {
        "separator" => Some(Vec::new()),
        "section" | "note" => {
            let item_id = id(record.get("id"))?;
            record.get("label")?.as_str()?;
            Some(vec![item_id])
        }
        "choices" => {
            let item_id = id(record.get("id"))?;
            record.get("label")?.as_str()?;
            record.get("value")?.as_str()?;
            let options = record.get("options")?.as_array()?;
            if options.is_empty() || options.len() > 8 {
                return None;
            }
            let mut ids = vec![item_id];
            for option in options {
                let option = option.as_object()?;
                ids.push(id(option.get("id"))?);
                option.get("label")?.as_str()?;
            }
            if let Some(notice) = record.get("notice") {
                let notice = notice.as_object()?;
                ids.push(id(notice.get("action"))?);
            }
            Some(ids)
        }
        "zoom" => {
            let mut ids = Vec::new();
            for key in ["id", "decreaseAction", "increaseAction", "resetAction"] {
                ids.push(id(record.get(key))?);
            }
            Some(ids)
        }
        "item" => {
            let mut ids = vec![id(record.get("id"))?];
            if let Some(actions) = record.get("actions") {
                for action in actions.as_array()? {
                    ids.push(id(action.as_object()?.get("id"))?);
                }
            }
            Some(ids)
        }
        _ => None,
    }
}

/// `asBrowserOverlayDialogRequest`: `DialogInput.Parse` then the normalized
/// dialog request (variant, flags, rounded viewport).
pub fn as_browser_overlay_dialog_request(value: &Value) -> Option<Value> {
    let record = value.as_object()?;
    if !is_browser_overlay_id(record.get("dialogId")?) {
        return None;
    }
    let title = record.get("title")?.as_str()?;
    if title.encode_utf16().count() > 256 {
        return None;
    }
    for key in ["confirmLabel", "cancelLabel", "closeLabel"] {
        let text = record.get(key)?.as_str()?;
        if text.is_empty() || text.encode_utf16().count() > 128 {
            return None;
        }
    }
    let message = match record.get("message") {
        None => None,
        Some(item) => {
            let text = item.as_str()?;
            if text.encode_utf16().count() > 4096 {
                return None;
            }
            Some(text.to_string())
        }
    };
    let anchor = match record.get("anchor") {
        None => None,
        Some(item) => Some(as_browser_bounds(item)?),
    };
    let boundary = match record.get("boundary") {
        None => None,
        Some(item) => Some(as_browser_bounds(item)?),
    };
    let placement_source = match record.get("placementSource") {
        None => None,
        Some(item) => Some(match item.as_str()? {
            source @ ("page" | "anchor") => source.to_string(),
            _ => return None,
        }),
    };
    let viewport = match record.get("viewport") {
        None => None,
        Some(item) => {
            let viewport = item.as_object()?;
            let width = viewport.get("width")?.as_f64()?;
            let height = viewport.get("height")?.as_f64()?;
            if !width.is_finite() || !height.is_finite() || !(1.0..=16384.0).contains(&width) || !(1.0..=16384.0).contains(&height) {
                return None;
            }
            Some((width.round(), height.round()))
        }
    };
    let input = match record.get("input") {
        None => None,
        Some(item) => {
            let input = item.as_object()?;
            let label = input.get("label")?.as_str()?;
            if label.encode_utf16().count() > 256 {
                return None;
            }
            let value = input.get("value")?.as_str()?;
            if value.encode_utf16().count() > BROWSER_OVERLAY_TEXT_MAX {
                return None;
            }
            let placeholder = match input.get("placeholder") {
                None => None,
                Some(item) => {
                    let text = item.as_str()?;
                    if text.encode_utf16().count() > 256 {
                        return None;
                    }
                    Some(text.to_string())
                }
            };
            Some(json!({
                "label": label,
                "value": value,
                "placeholder": placeholder,
                "readOnly": input.get("readOnly").and_then(Value::as_bool),
                "singleLine": input.get("singleLine").and_then(Value::as_bool),
            }))
        }
    };
    let checkbox = match record.get("checkbox") {
        None => None,
        Some(item) => {
            let checkbox = item.as_object()?;
            let label = checkbox.get("label")?.as_str()?;
            if label.encode_utf16().count() > 256 {
                return None;
            }
            Some(json!({
                "label": label,
                "checked": checkbox.get("checked")?.as_bool()?,
                "disabled": checkbox.get("disabled").and_then(Value::as_bool),
            }))
        }
    };
    let auxiliary = match record.get("auxiliary") {
        None => None,
        Some(item) => {
            let auxiliary = item.as_object()?;
            let label = auxiliary.get("label")?.as_str()?;
            if label.encode_utf16().count() > 256 {
                return None;
            }
            Some(json!({ "label": label, "disabled": auxiliary.get("disabled").and_then(Value::as_bool) }))
        }
    };
    let agent = match record.get("agent") {
        None => None,
        Some(item) => {
            let agent = item.as_object()?;
            let label = agent.get("label")?.as_str()?;
            if !is_browser_overlay_id(&Value::String(label.to_string())) {
                return None;
            }
            let hint = agent.get("hint")?.as_str()?;
            if hint.encode_utf16().count() > 512 {
                return None;
            }
            let chosen = agent.get("chosen").and_then(Value::as_bool) == Some(true);
            Some(json!({ "label": label, "hint": hint, "chosen": chosen }))
        }
    };
    let files = match record.get("files") {
        None => None,
        Some(item) => {
            let files = item.as_array()?;
            if files.len() > 32 {
                return None;
            }
            let mut out = Vec::with_capacity(files.len());
            for file in files {
                let text = file.as_str()?;
                if text.encode_utf16().count() > 4096 {
                    return None;
                }
                out.push(text.to_string());
            }
            Some(out)
        }
    };
    let variant = if record.get("variant").and_then(Value::as_str) == Some("primary") { "primary" } else { "danger" };
    let initial_focus = match record.get("initialFocus") {
        None => None,
        Some(item) => Some(match item.as_str()? {
            focus @ ("confirm" | "cancel") => focus.to_string(),
            _ => return None,
        }),
    };
    let mut out = serde_json::Map::new();
    if let Some(item) = record.get("preserveFocus") {
        out.insert("preserveFocus".into(), item.clone());
    }
    if let Some(item) = record.get("dismissible") {
        out.insert("dismissible".into(), item.clone());
    }
    out.insert("dialogId".into(), record["dialogId"].clone());
    out.insert("title".into(), record["title"].clone());
    out.insert("confirmLabel".into(), record["confirmLabel"].clone());
    out.insert("cancelLabel".into(), record["cancelLabel"].clone());
    out.insert("closeLabel".into(), record["closeLabel"].clone());
    if let Some(anchor) = anchor {
        out.insert("anchor".into(), json!(anchor));
    }
    if let Some(boundary) = boundary {
        out.insert("boundary".into(), json!(boundary));
    }
    if let Some(annotation) = record.get("annotation") {
        out.insert("annotation".into(), annotation.clone());
    }
    if let Some(placement_source) = placement_source {
        out.insert("placementSource".into(), json!(placement_source));
    }
    if let Some(message) = message {
        out.insert("message".into(), json!(message));
    }
    if let Some(input) = input {
        out.insert("input".into(), input);
    }
    if let Some(checkbox) = checkbox {
        out.insert("checkbox".into(), checkbox);
    }
    if let Some(preview) = record.get("preview") {
        let preview = preview.as_object()?;
        out.insert("preview".into(), json!({ "src": preview.get("src")?, "alt": preview.get("alt")? }));
    }
    if let Some(auxiliary) = auxiliary {
        out.insert("auxiliary".into(), auxiliary);
    }
    if let Some(agent) = agent {
        out.insert("agent".into(), agent);
    }
    if record.get("singleAction").and_then(Value::as_bool) == Some(true) {
        out.insert("singleAction".into(), json!(true));
    }
    if let Some(files) = files {
        out.insert("files".into(), json!(files));
    }
    out.insert("variant".into(), json!(variant));
    if record.get("loading").and_then(Value::as_bool) == Some(true) {
        out.insert("loading".into(), json!(true));
    }
    if let Some(initial_focus) = initial_focus {
        out.insert("initialFocus".into(), json!(initial_focus));
    }
    if let Some((width, height)) = viewport {
        out.insert("viewport".into(), json!({ "width": width, "height": height }));
    }
    Some(Value::Object(out))
}

/// `IPC.browserOverlayFormAction`: `FormAction.Parse`.
pub fn parse_browser_overlay_form_action(value: &Value) -> Option<Value> {
    let record = value.as_object()?;
    let request_id = record.get("requestId")?;
    if !is_browser_request_id(request_id) {
        return None;
    }
    let action = record.get("action")?.as_str()?;
    if !matches!(action, "confirm" | "cancel" | "auxiliary") {
        return None;
    }
    if let Some(value) = record.get("value") {
        let text = value.as_str()?;
        if text.encode_utf16().count() > BROWSER_OVERLAY_TEXT_MAX {
            return None;
        }
    }
    if let Some(checked) = record.get("checked") {
        if !checked.is_boolean() {
            return None;
        }
    }
    let mut out = serde_json::Map::new();
    out.insert("requestId".into(), request_id.clone());
    out.insert("action".into(), json!(action));
    if let Some(value) = record.get("value") {
        out.insert("value".into(), value.clone());
    }
    if let Some(checked) = record.get("checked") {
        out.insert("checked".into(), checked.clone());
    }
    Some(Value::Object(out))
}

/// `IPC.browserOverlayDialogClose` / `IPC.browserOverlayDialogDismiss`: an id.
pub fn parse_browser_overlay_dialog_id(value: &Value) -> Option<String> {
    as_browser_overlay_menu_id(value)
}
