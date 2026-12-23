//! Ported from apps/desktop/src/main/ipc/ipc-channels.ts (241 lines).
//! Channel names are protocol data: every value is the exact TS string.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

pub const THEME: &str = "kimi:theme";
pub const OPENEXTERNAL: &str = "kimi:open-external";
pub const WRITECLIPBOARDTEXT: &str = "kimi:write-clipboard-text";
pub const FAILURETOAST: &str = "kimi:failure-toast";
pub const SERVERCREDENTIAL: &str = "kimi:server-credential";
pub const DIALOGOPEN: &str = "kimi:dialog-open";
pub const DIALOGSAVE: &str = "kimi:dialog-save";
pub const OPENINLIST: &str = "kimi:open-in-list";
pub const OPENINAPP: &str = "kimi:open-in";
pub const ISFULLSCREEN: &str = "kimi:is-fullscreen";
pub const SETFULLSCREEN: &str = "kimi:set-fullscreen";
pub const MSYS2STATUS: &str = "kimi:msys2-status";
pub const MSYS2INSTALL: &str = "kimi:msys2-install";
pub const MSYS2SKIP: &str = "kimi:msys2-skip";
pub const MENUACTION: &str = "kimi:menu-action";
pub const MENUPOPUP: &str = "kimi:menu-popup";
pub const SHORTCUT: &str = "kimi:shortcut";
pub const FULLSCREENCHANGED: &str = "kimi:fullscreen-changed";
pub const UPDATESTATUS: &str = "kimi:update-status";
pub const UPDATEGETSTATUS: &str = "kimi:update-get-status";
pub const UPDATECHECK: &str = "kimi:update-check";
pub const UPDATEDOWNLOAD: &str = "kimi:update-download";
pub const UPDATEINSTALL: &str = "kimi:update-install";
pub const UPDATEGETAUTODOWNLOAD: &str = "kimi:update-get-auto-download";
pub const UPDATESETAUTODOWNLOAD: &str = "kimi:update-set-auto-download";
pub const REMOTECONTROLRESTORESTATEGET: &str = "kimi:remote-control-restore-state-get";
pub const REMOTECONTROLRESTORESTATESET: &str = "kimi:remote-control-restore-state-set";
pub const REMOTECONTROLRESTOREFINISHED: &str = "kimi:remote-control-restore-finished";
pub const CANARYGETINFO: &str = "kimi:canary-get-info";
pub const CANARYIMPORTSTABLESETTINGS: &str = "kimi:canary-import-stable-settings";
pub const PRPREVIEWGETSTATE: &str = "kimi:pr-preview-get-state";
pub const PRPREVIEWCHECKUPDATE: &str = "kimi:pr-preview-check-update";
pub const PRPREVIEWSTART: &str = "kimi:pr-preview-start";
pub const PRPREVIEWCANCEL: &str = "kimi:pr-preview-cancel";
pub const PRPREVIEWEXIT: &str = "kimi:pr-preview-exit";
pub const PRPREVIEWDISMISSROLLBACK: &str = "kimi:pr-preview-dismiss-rollback";
pub const PRPREVIEWPROGRESS: &str = "kimi:pr-preview-progress";
pub const PRPREVIEWSTATE: &str = "kimi:pr-preview-state";
pub const RUNTIMEENVIRONMENTGETSTATE: &str = "kimi:runtime-environment-get-state";
pub const RUNTIMEENVIRONMENTSAVE: &str = "kimi:runtime-environment-save";
pub const TRAYATTENTION: &str = "kimi:tray-attention";
pub const TRAYSELECTSESSION: &str = "kimi:tray-select-session";
pub const DOCKICONCHOICE: &str = "kimi:dock-icon-choice";
pub const LOCALE: &str = "kimi:locale";
pub const MENUSHORTCUT: &str = "kimi:menu-shortcut";
pub const MENUSUSPEND: &str = "kimi:menu-suspend";
pub const MENUTERMINALFOCUS: &str = "kimi:menu-terminal-focus";
pub const GLOBALSHORTCUT: &str = "kimi:global-shortcut";
pub const GLOBALSHORTCUTSUSPEND: &str = "kimi:global-shortcut-suspend";
pub const SETONBOARDED: &str = "kimi:set-onboarded";
pub const QUITCONFIRM: &str = "kimi:quit-confirm";
pub const QUITCONFIRMCANCEL: &str = "kimi:quit-confirm-cancel";
pub const QUITCONFIRMRESPONSE: &str = "kimi:quit-confirm-response";
pub const VIBRANCY: &str = "kimi:vibrancy";
pub const GETVIBRANCY: &str = "kimi:get-vibrancy";
pub const PREVENTSYSTEMSLEEP: &str = "kimi:prevent-system-sleep";
pub const GETPREVENTSYSTEMSLEEP: &str = "kimi:get-prevent-system-sleep";
pub const PREVENTSLEEPSTATE: &str = "kimi:prevent-sleep-state";
pub const SETPREVENTLIDSLEEP: &str = "kimi:set-prevent-lid-sleep";
pub const LINUXNATIVETITLEBAR: &str = "kimi:linux-native-titlebar";
pub const SHOWWINDOW: &str = "kimi:show-window";
pub const HIDEWINDOW: &str = "kimi:hide-window";
pub const SELECTIONCONTEXTMENU: &str = "kimi:selection-context-menu";
pub const RENDERERLOG: &str = "kimi:renderer-log";
pub const STARTUPMILESTONE: &str = "kimi:startup-milestone";
pub const JUMPLIST: &str = "kimi:jump-list";
pub const LAUNCHACTION: &str = "kimi:launch-action";
pub const DEEPLINKAUTH: &str = "kimi:deep-link-auth";
pub const TRACK: &str = "kimi:track";
pub const PROVIDERMODELSFETCH: &str = "kimi:provider-models-fetch";
pub const TERMINALINSPECT: &str = "kimi:terminal-inspect";
pub const TERMINALCREATE: &str = "kimi:terminal-create";
pub const TERMINALINPUT: &str = "kimi:terminal-input";
pub const TERMINALRESIZE: &str = "kimi:terminal-resize";
pub const TERMINALCLOSE: &str = "kimi:terminal-close";
pub const TERMINALOUTPUT: &str = "kimi:terminal-output";
pub const TERMINALEXIT: &str = "kimi:terminal-exit";
pub const BROWSERGETSESSIONS: &str = "kimi:browser-get-sessions";
pub const BROWSERSAVESESSIONS: &str = "kimi:browser-save-sessions";
pub const BROWSERSUSPEND: &str = "kimi:browser-suspend";
pub const BROWSERGETSTATE: &str = "kimi:browser-get-state";
pub const BROWSERCLONE: &str = "kimi:browser-clone";
pub const BROWSERTABCOMMAND: &str = "kimi:browser-tab-command";
pub const BROWSERNAVIGATE: &str = "kimi:browser-navigate";
pub const BROWSEROPENLOCALFILE: &str = "kimi:browser-open-local-file";
pub const BROWSERLOCALPAGESALLOWED: &str = "kimi:browser-local-pages-allowed";
pub const BROWSERBACK: &str = "kimi:browser-back";
pub const BROWSERFORWARD: &str = "kimi:browser-forward";
pub const BROWSERRELOAD: &str = "kimi:browser-reload";
pub const BROWSERFIND: &str = "kimi:browser-find";
pub const BROWSERSTOPFIND: &str = "kimi:browser-stop-find";
pub const BROWSERPRINT: &str = "kimi:browser-print";
pub const BROWSERZOOM: &str = "kimi:browser-zoom";
pub const BROWSERTOGGLEDEVICEMODE: &str = "kimi:browser-toggle-device-mode";
pub const BROWSERSETDEVICEMODE: &str = "kimi:browser-set-device-mode";
pub const BROWSERCAPTURESCREENSHOT: &str = "kimi:browser-capture-screenshot";
pub const BROWSERGETDATA: &str = "kimi:browser-get-data";
pub const BROWSERUPDATEPREFERENCES: &str = "kimi:browser-update-preferences";
pub const BROWSERCHOOSEAGENTDOWNLOADDIRECTORY: &str = "kimi:browser-choose-agent-download-directory";
pub const BROWSERCHECKDOWNLOADSACCESS: &str = "kimi:browser-check-downloads-access";
pub const BROWSERCLEARHISTORY: &str = "kimi:browser-clear-history";
pub const BROWSERCLEARDOWNLOADS: &str = "kimi:browser-clear-downloads";
pub const BROWSEROPENDOWNLOAD: &str = "kimi:browser-open-download";
pub const BROWSERGETDOWNLOADS: &str = "kimi:browser-get-downloads";
pub const BROWSERREMOVEDOWNLOAD: &str = "kimi:browser-remove-download";
pub const BROWSERWATCHDOWNLOADS: &str = "kimi:browser-watch-downloads";
pub const BROWSERDOWNLOADS: &str = "kimi:browser-downloads";
pub const BROWSERCLOSE: &str = "kimi:browser-close";
pub const BROWSERCLEARDATA: &str = "kimi:browser-clear-data";
pub const BROWSERPICKANNOTATION: &str = "kimi:browser-pick-annotation";
pub const BROWSERCANCELANNOTATIONPICK: &str = "kimi:browser-cancel-annotation-pick";
pub const BROWSERCOMPLETEANNOTATIONCAPTURE: &str = "kimi:browser-complete-annotation-capture";
pub const BROWSERCOLLECTANNOTATIONASSETS: &str = "kimi:browser-collect-annotation-assets";
pub const BROWSERREADANNOTATIONASSET: &str = "kimi:browser-read-annotation-asset";
pub const BROWSERREADRECEIPT: &str = "kimi:browser-read-receipt";
pub const BROWSERDELETERECEIPTS: &str = "kimi:browser-delete-receipts";
pub const BROWSERCOPYRECEIPTS: &str = "kimi:browser-copy-receipts";
pub const BROWSERSHOWANNOTATION: &str = "kimi:browser-show-annotation";
pub const BROWSERHIDEANNOTATION: &str = "kimi:browser-hide-annotation";
pub const BROWSERSETBOUNDS: &str = "kimi:browser-set-bounds";
pub const BROWSERSETOCCLUDED: &str = "kimi:browser-set-occluded";
pub const BROWSERSETFOCUSEMULATION: &str = "kimi:browser-set-focus-emulation";
pub const BROWSERCONTROLREADY: &str = "kimi:browser-control-ready";
pub const BROWSERCONTROLSURFACE: &str = "kimi:browser-control-surface";
pub const BROWSERCONTROLPOINTER: &str = "kimi:browser-control-pointer";
pub const BROWSERCONTROLACTIVITY: &str = "kimi:browser-control-activity";
pub const BROWSERCONTROLRESIZING: &str = "kimi:browser-control-resizing";
pub const BROWSERCONTROLTAKEOVER: &str = "kimi:browser-control-takeover";
pub const BROWSERCONTROLDIALOGS: &str = "kimi:browser-control-dialogs";
pub const BROWSERCONTROLDOWNLOAD: &str = "kimi:browser-control-download";
pub const BROWSERCONTROLOWNERSHIP: &str = "kimi:browser-control-ownership";
pub const BROWSERSETCONTROLS: &str = "kimi:browser-set-controls";
pub const BROWSERSETVISIBLE: &str = "kimi:browser-set-visible";
pub const BROWSERSTATE: &str = "kimi:browser-state";
pub const BROWSERANNOTATIONREQUESTED: &str = "kimi:browser-annotation-requested";
pub const BROWSEROPENLINKREQUESTED: &str = "kimi:browser-open-link-requested";
pub const BROWSERCLOSEREQUESTED: &str = "kimi:browser-close-requested";
pub const BROWSERGETPERMISSIONREQUESTS: &str = "kimi:browser-get-permission-requests";
pub const BROWSERRESOLVEPERMISSIONREQUEST: &str = "kimi:browser-resolve-permission-request";
pub const BROWSERPERMISSIONREQUESTS: &str = "kimi:browser-permission-requests";
pub const BROWSERGETPAGEDIALOGS: &str = "kimi:browser-get-page-dialogs";
pub const BROWSERANSWERPAGEDIALOG: &str = "kimi:browser-answer-page-dialog";
pub const BROWSERPAGEDIALOGS: &str = "kimi:browser-page-dialogs";
pub const BROWSERGETSITES: &str = "kimi:browser-get-sites";
pub const BROWSERFOCUSCHROME: &str = "kimi:browser-focus-chrome";
pub const BROWSERGETSITE: &str = "kimi:browser-get-site";
pub const BROWSERSETSITEPERMISSION: &str = "kimi:browser-set-site-permission";
pub const BROWSERSETSITEAUTOPLAY: &str = "kimi:browser-set-site-autoplay";
pub const BROWSERSETSITESOUND: &str = "kimi:browser-set-site-sound";
pub const BROWSERCLEARSITEDATA: &str = "kimi:browser-clear-site-data";
pub const BROWSERGETSYSTEMPERMISSIONSTATES: &str = "kimi:browser-get-system-permission-states";
pub const BROWSEROPENSYSTEMPERMISSIONSETTINGS: &str = "kimi:browser-open-system-permission-settings";
pub const BROWSERAUTOMATIONUIREQUEST: &str = "kimi:browser-automation-ui-request";
pub const BROWSERAUTOMATIONUIRESPONSE: &str = "kimi:browser-automation-ui-response";
pub const BROWSEROVERLAYOPEN: &str = "kimi:browser-overlay-open";
pub const BROWSEROVERLAYCLOSE: &str = "kimi:browser-overlay-close";
pub const BROWSEROVERLAYACTION: &str = "kimi:browser-overlay-action";
pub const BROWSEROVERLAYFORMACTION: &str = "kimi:browser-overlay-form-action";
pub const BROWSEROVERLAYCLOSED: &str = "kimi:browser-overlay-closed";
pub const BROWSEROVERLAYREADY: &str = "kimi:browser-overlay-ready";
pub const BROWSEROVERLAYCONFIG: &str = "kimi:browser-overlay-config";
pub const BROWSEROVERLAYRENDERED: &str = "kimi:browser-overlay-rendered";
pub const BROWSEROVERLAYSHOWN: &str = "kimi:browser-overlay-shown";
pub const BROWSEROVERLAYHIDE: &str = "kimi:browser-overlay-hide";
pub const BROWSEROVERLAYHIDDEN: &str = "kimi:browser-overlay-hidden";
pub const BROWSEROVERLAYACTIVATE: &str = "kimi:browser-overlay-activate";
pub const BROWSEROVERLAYDISMISS: &str = "kimi:browser-overlay-dismiss";
pub const BROWSEROVERLAYDISMISSREQUEST: &str = "kimi:browser-overlay-dismiss-request";
pub const BROWSEROVERLAYFOCUS: &str = "kimi:browser-overlay-focus";
pub const BROWSEROVERLAYDIALOGOPEN: &str = "kimi:browser-overlay-dialog-open";
pub const BROWSEROVERLAYDIALOGCLOSE: &str = "kimi:browser-overlay-dialog-close";
pub const BROWSEROVERLAYDIALOGDISMISS: &str = "kimi:browser-overlay-dialog-dismiss";
pub const BROWSEROVERLAYDIALOGACTION: &str = "kimi:browser-overlay-dialog-action";
pub const BROWSEROVERLAYDIALOGCLOSED: &str = "kimi:browser-overlay-dialog-closed";
pub const BROWSEROVERLAYHOSTCONFIRM: &str = "kimi:browser-overlay-host-confirm";
pub const BROWSEROVERLAYHOSTCONFIRMREQUEST: &str = "kimi:browser-overlay-host-confirm-request";
pub const BROWSEROVERLAYHOSTCONFIRMRESULT: &str = "kimi:browser-overlay-host-confirm-result";
pub const SCREENSHOTCAPTURE: &str = "kimi:screenshot-capture";
pub const SCREENSHOTCANCEL: &str = "kimi:screenshot-cancel";
pub const SCREENSHOTHOTKEY: &str = "kimi:screenshot-hotkey";
pub const SCREENSHOTHOTKEYRESULT: &str = "kimi:screenshot-hotkey-result";
pub const SCREENSHOTGUIDEGET: &str = "kimi:screenshot-guide-get";
pub const SCREENSHOTGUIDECHANGED: &str = "kimi:screenshot-guide-changed";
pub const SCREENSHOTGUIDEACTION: &str = "kimi:screenshot-guide-action";
pub const SHOTLOADED: &str = "kimi:shot-loaded";
pub const SHOTSETCONTEXT: &str = "kimi:shot-set-context";
pub const SHOTWINDOWCANDIDATES: &str = "kimi:shot-window-candidates";
pub const SHOTFAILED: &str = "kimi:shot-failed";
pub const SHOTACTION: &str = "kimi:shot-action";
pub const SHOTCOPYCOLOR: &str = "kimi:shot-copy-color";
pub const SHOTREADY: &str = "kimi:shot-ready";
pub const SHOTEDITTEXT: &str = "kimi:shot-edit-text";
pub const SHOTCANCEL: &str = "kimi:shot-cancel";
pub const SHOTBANDSTART: &str = "kimi:shot-band-start";
pub const SHOTBANDEND: &str = "kimi:shot-band-end";
pub const SHOTPREVIEWENABLED: &str = "kimi:shot-preview-enabled";
pub const SHOTCLEARSELECTION: &str = "kimi:shot-clear-selection";
pub const SHOTPOINTERENTER: &str = "kimi:shot-pointer-enter";
pub const SHOTPOINTERLEAVE: &str = "kimi:shot-pointer-leave";
pub const SHOTPINCLOSE: &str = "kimi:shot-pin-close";
pub const SHOTPINREADY: &str = "kimi:shot-pin-ready";
pub const SHOTPINRESIZEEDGE: &str = "kimi:shot-pin-resize-edge";
pub const SHOTPINRESIZE: &str = "kimi:shot-pin-resize";
pub const SHOTPINMOVE: &str = "kimi:shot-pin-move";

/// Every channel in TS declaration order.
pub const ALL: [(&str, &str); 204] = [
    ("theme", THEME),
    ("openExternal", OPENEXTERNAL),
    ("writeClipboardText", WRITECLIPBOARDTEXT),
    ("failureToast", FAILURETOAST),
    ("serverCredential", SERVERCREDENTIAL),
    ("dialogOpen", DIALOGOPEN),
    ("dialogSave", DIALOGSAVE),
    ("openInList", OPENINLIST),
    ("openInApp", OPENINAPP),
    ("isFullscreen", ISFULLSCREEN),
    ("setFullscreen", SETFULLSCREEN),
    ("msys2Status", MSYS2STATUS),
    ("msys2Install", MSYS2INSTALL),
    ("msys2Skip", MSYS2SKIP),
    ("menuAction", MENUACTION),
    ("menuPopup", MENUPOPUP),
    ("shortcut", SHORTCUT),
    ("fullscreenChanged", FULLSCREENCHANGED),
    ("updateStatus", UPDATESTATUS),
    ("updateGetStatus", UPDATEGETSTATUS),
    ("updateCheck", UPDATECHECK),
    ("updateDownload", UPDATEDOWNLOAD),
    ("updateInstall", UPDATEINSTALL),
    ("updateGetAutoDownload", UPDATEGETAUTODOWNLOAD),
    ("updateSetAutoDownload", UPDATESETAUTODOWNLOAD),
    ("remoteControlRestoreStateGet", REMOTECONTROLRESTORESTATEGET),
    ("remoteControlRestoreStateSet", REMOTECONTROLRESTORESTATESET),
    ("remoteControlRestoreFinished", REMOTECONTROLRESTOREFINISHED),
    ("canaryGetInfo", CANARYGETINFO),
    ("canaryImportStableSettings", CANARYIMPORTSTABLESETTINGS),
    ("prPreviewGetState", PRPREVIEWGETSTATE),
    ("prPreviewCheckUpdate", PRPREVIEWCHECKUPDATE),
    ("prPreviewStart", PRPREVIEWSTART),
    ("prPreviewCancel", PRPREVIEWCANCEL),
    ("prPreviewExit", PRPREVIEWEXIT),
    ("prPreviewDismissRollback", PRPREVIEWDISMISSROLLBACK),
    ("prPreviewProgress", PRPREVIEWPROGRESS),
    ("prPreviewState", PRPREVIEWSTATE),
    ("runtimeEnvironmentGetState", RUNTIMEENVIRONMENTGETSTATE),
    ("runtimeEnvironmentSave", RUNTIMEENVIRONMENTSAVE),
    ("trayAttention", TRAYATTENTION),
    ("traySelectSession", TRAYSELECTSESSION),
    ("dockIconChoice", DOCKICONCHOICE),
    ("locale", LOCALE),
    ("menuShortcut", MENUSHORTCUT),
    ("menuSuspend", MENUSUSPEND),
    ("menuTerminalFocus", MENUTERMINALFOCUS),
    ("globalShortcut", GLOBALSHORTCUT),
    ("globalShortcutSuspend", GLOBALSHORTCUTSUSPEND),
    ("setOnboarded", SETONBOARDED),
    ("quitConfirm", QUITCONFIRM),
    ("quitConfirmCancel", QUITCONFIRMCANCEL),
    ("quitConfirmResponse", QUITCONFIRMRESPONSE),
    ("vibrancy", VIBRANCY),
    ("getVibrancy", GETVIBRANCY),
    ("preventSystemSleep", PREVENTSYSTEMSLEEP),
    ("getPreventSystemSleep", GETPREVENTSYSTEMSLEEP),
    ("preventSleepState", PREVENTSLEEPSTATE),
    ("setPreventLidSleep", SETPREVENTLIDSLEEP),
    ("linuxNativeTitleBar", LINUXNATIVETITLEBAR),
    ("showWindow", SHOWWINDOW),
    ("hideWindow", HIDEWINDOW),
    ("selectionContextMenu", SELECTIONCONTEXTMENU),
    ("rendererLog", RENDERERLOG),
    ("startupMilestone", STARTUPMILESTONE),
    ("jumpList", JUMPLIST),
    ("launchAction", LAUNCHACTION),
    ("deepLinkAuth", DEEPLINKAUTH),
    ("track", TRACK),
    ("providerModelsFetch", PROVIDERMODELSFETCH),
    ("terminalInspect", TERMINALINSPECT),
    ("terminalCreate", TERMINALCREATE),
    ("terminalInput", TERMINALINPUT),
    ("terminalResize", TERMINALRESIZE),
    ("terminalClose", TERMINALCLOSE),
    ("terminalOutput", TERMINALOUTPUT),
    ("terminalExit", TERMINALEXIT),
    ("browserGetSessions", BROWSERGETSESSIONS),
    ("browserSaveSessions", BROWSERSAVESESSIONS),
    ("browserSuspend", BROWSERSUSPEND),
    ("browserGetState", BROWSERGETSTATE),
    ("browserClone", BROWSERCLONE),
    ("browserTabCommand", BROWSERTABCOMMAND),
    ("browserNavigate", BROWSERNAVIGATE),
    ("browserOpenLocalFile", BROWSEROPENLOCALFILE),
    ("browserLocalPagesAllowed", BROWSERLOCALPAGESALLOWED),
    ("browserBack", BROWSERBACK),
    ("browserForward", BROWSERFORWARD),
    ("browserReload", BROWSERRELOAD),
    ("browserFind", BROWSERFIND),
    ("browserStopFind", BROWSERSTOPFIND),
    ("browserPrint", BROWSERPRINT),
    ("browserZoom", BROWSERZOOM),
    ("browserToggleDeviceMode", BROWSERTOGGLEDEVICEMODE),
    ("browserSetDeviceMode", BROWSERSETDEVICEMODE),
    ("browserCaptureScreenshot", BROWSERCAPTURESCREENSHOT),
    ("browserGetData", BROWSERGETDATA),
    ("browserUpdatePreferences", BROWSERUPDATEPREFERENCES),
    ("browserChooseAgentDownloadDirectory", BROWSERCHOOSEAGENTDOWNLOADDIRECTORY),
    ("browserCheckDownloadsAccess", BROWSERCHECKDOWNLOADSACCESS),
    ("browserClearHistory", BROWSERCLEARHISTORY),
    ("browserClearDownloads", BROWSERCLEARDOWNLOADS),
    ("browserOpenDownload", BROWSEROPENDOWNLOAD),
    ("browserGetDownloads", BROWSERGETDOWNLOADS),
    ("browserRemoveDownload", BROWSERREMOVEDOWNLOAD),
    ("browserWatchDownloads", BROWSERWATCHDOWNLOADS),
    ("browserDownloads", BROWSERDOWNLOADS),
    ("browserClose", BROWSERCLOSE),
    ("browserClearData", BROWSERCLEARDATA),
    ("browserPickAnnotation", BROWSERPICKANNOTATION),
    ("browserCancelAnnotationPick", BROWSERCANCELANNOTATIONPICK),
    ("browserCompleteAnnotationCapture", BROWSERCOMPLETEANNOTATIONCAPTURE),
    ("browserCollectAnnotationAssets", BROWSERCOLLECTANNOTATIONASSETS),
    ("browserReadAnnotationAsset", BROWSERREADANNOTATIONASSET),
    ("browserReadReceipt", BROWSERREADRECEIPT),
    ("browserDeleteReceipts", BROWSERDELETERECEIPTS),
    ("browserCopyReceipts", BROWSERCOPYRECEIPTS),
    ("browserShowAnnotation", BROWSERSHOWANNOTATION),
    ("browserHideAnnotation", BROWSERHIDEANNOTATION),
    ("browserSetBounds", BROWSERSETBOUNDS),
    ("browserSetOccluded", BROWSERSETOCCLUDED),
    ("browserSetFocusEmulation", BROWSERSETFOCUSEMULATION),
    ("browserControlReady", BROWSERCONTROLREADY),
    ("browserControlSurface", BROWSERCONTROLSURFACE),
    ("browserControlPointer", BROWSERCONTROLPOINTER),
    ("browserControlActivity", BROWSERCONTROLACTIVITY),
    ("browserControlResizing", BROWSERCONTROLRESIZING),
    ("browserControlTakeover", BROWSERCONTROLTAKEOVER),
    ("browserControlDialogs", BROWSERCONTROLDIALOGS),
    ("browserControlDownload", BROWSERCONTROLDOWNLOAD),
    ("browserControlOwnership", BROWSERCONTROLOWNERSHIP),
    ("browserSetControls", BROWSERSETCONTROLS),
    ("browserSetVisible", BROWSERSETVISIBLE),
    ("browserState", BROWSERSTATE),
    ("browserAnnotationRequested", BROWSERANNOTATIONREQUESTED),
    ("browserOpenLinkRequested", BROWSEROPENLINKREQUESTED),
    ("browserCloseRequested", BROWSERCLOSEREQUESTED),
    ("browserGetPermissionRequests", BROWSERGETPERMISSIONREQUESTS),
    ("browserResolvePermissionRequest", BROWSERRESOLVEPERMISSIONREQUEST),
    ("browserPermissionRequests", BROWSERPERMISSIONREQUESTS),
    ("browserGetPageDialogs", BROWSERGETPAGEDIALOGS),
    ("browserAnswerPageDialog", BROWSERANSWERPAGEDIALOG),
    ("browserPageDialogs", BROWSERPAGEDIALOGS),
    ("browserGetSites", BROWSERGETSITES),
    ("browserFocusChrome", BROWSERFOCUSCHROME),
    ("browserGetSite", BROWSERGETSITE),
    ("browserSetSitePermission", BROWSERSETSITEPERMISSION),
    ("browserSetSiteAutoplay", BROWSERSETSITEAUTOPLAY),
    ("browserSetSiteSound", BROWSERSETSITESOUND),
    ("browserClearSiteData", BROWSERCLEARSITEDATA),
    ("browserGetSystemPermissionStates", BROWSERGETSYSTEMPERMISSIONSTATES),
    ("browserOpenSystemPermissionSettings", BROWSEROPENSYSTEMPERMISSIONSETTINGS),
    ("browserAutomationUiRequest", BROWSERAUTOMATIONUIREQUEST),
    ("browserAutomationUiResponse", BROWSERAUTOMATIONUIRESPONSE),
    ("browserOverlayOpen", BROWSEROVERLAYOPEN),
    ("browserOverlayClose", BROWSEROVERLAYCLOSE),
    ("browserOverlayAction", BROWSEROVERLAYACTION),
    ("browserOverlayFormAction", BROWSEROVERLAYFORMACTION),
    ("browserOverlayClosed", BROWSEROVERLAYCLOSED),
    ("browserOverlayReady", BROWSEROVERLAYREADY),
    ("browserOverlayConfig", BROWSEROVERLAYCONFIG),
    ("browserOverlayRendered", BROWSEROVERLAYRENDERED),
    ("browserOverlayShown", BROWSEROVERLAYSHOWN),
    ("browserOverlayHide", BROWSEROVERLAYHIDE),
    ("browserOverlayHidden", BROWSEROVERLAYHIDDEN),
    ("browserOverlayActivate", BROWSEROVERLAYACTIVATE),
    ("browserOverlayDismiss", BROWSEROVERLAYDISMISS),
    ("browserOverlayDismissRequest", BROWSEROVERLAYDISMISSREQUEST),
    ("browserOverlayFocus", BROWSEROVERLAYFOCUS),
    ("browserOverlayDialogOpen", BROWSEROVERLAYDIALOGOPEN),
    ("browserOverlayDialogClose", BROWSEROVERLAYDIALOGCLOSE),
    ("browserOverlayDialogDismiss", BROWSEROVERLAYDIALOGDISMISS),
    ("browserOverlayDialogAction", BROWSEROVERLAYDIALOGACTION),
    ("browserOverlayDialogClosed", BROWSEROVERLAYDIALOGCLOSED),
    ("browserOverlayHostConfirm", BROWSEROVERLAYHOSTCONFIRM),
    ("browserOverlayHostConfirmRequest", BROWSEROVERLAYHOSTCONFIRMREQUEST),
    ("browserOverlayHostConfirmResult", BROWSEROVERLAYHOSTCONFIRMRESULT),
    ("screenshotCapture", SCREENSHOTCAPTURE),
    ("screenshotCancel", SCREENSHOTCANCEL),
    ("screenshotHotkey", SCREENSHOTHOTKEY),
    ("screenshotHotkeyResult", SCREENSHOTHOTKEYRESULT),
    ("screenshotGuideGet", SCREENSHOTGUIDEGET),
    ("screenshotGuideChanged", SCREENSHOTGUIDECHANGED),
    ("screenshotGuideAction", SCREENSHOTGUIDEACTION),
    ("shotLoaded", SHOTLOADED),
    ("shotSetContext", SHOTSETCONTEXT),
    ("shotWindowCandidates", SHOTWINDOWCANDIDATES),
    ("shotFailed", SHOTFAILED),
    ("shotAction", SHOTACTION),
    ("shotCopyColor", SHOTCOPYCOLOR),
    ("shotReady", SHOTREADY),
    ("shotEditText", SHOTEDITTEXT),
    ("shotCancel", SHOTCANCEL),
    ("shotBandStart", SHOTBANDSTART),
    ("shotBandEnd", SHOTBANDEND),
    ("shotPreviewEnabled", SHOTPREVIEWENABLED),
    ("shotClearSelection", SHOTCLEARSELECTION),
    ("shotPointerEnter", SHOTPOINTERENTER),
    ("shotPointerLeave", SHOTPOINTERLEAVE),
    ("shotPinClose", SHOTPINCLOSE),
    ("shotPinReady", SHOTPINREADY),
    ("shotPinResizeEdge", SHOTPINRESIZEEDGE),
    ("shotPinResize", SHOTPINRESIZE),
    ("shotPinMove", SHOTPINMOVE),
];

/// Reverse lookup by TS key (the IPC object property name).
pub fn channel(key: &str) -> Option<&'static str> {
    ALL.iter().find(|(name, _)| *name == key).map(|(_, value)| *value)
}

pub fn ipc_channels_self_checks() -> Result<(), String> {
    if ALL.len() != 204 { return Err(format!("channel count: {}", ALL.len())); }
    if THEME != "kimi:theme" || SCREENSHOTCAPTURE != "kimi:screenshot-capture" { return Err("spot values".into()); }
    if channel("browserOverlayConfig") != Some("kimi:browser-overlay-config") { return Err("lookup".into()); }
    if channel("nope").is_some() { return Err("unknown lookup".into()); }
    Ok(())
}
