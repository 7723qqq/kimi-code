//! Desktop root entity: state fields, constructor, event loop and dispatcher
//! (apps/desktop/src/renderer/App.vue).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;
use std::collections::{HashMap, HashSet};
use crate::conversation;
use crate::formatTokens;
use crate::i18n;
use crate::promptId;
use crate::api::*;
use crate::prelude::*;
use crate::prelude::*;
use crate::prelude::*;
use crate::pathEncoding::*;
use crate::apps::desktop::src::renderer::components::browser::BrowserControlBridge::BrowserControlRuntime;
use crate::apps::desktop::src::renderer::composables::useDesktopAnnouncement::DesktopAnnouncementController;
use crate::packages::app_composer::src::transcript::mentionTooltip::LinkCardMode;
use portable_pty::{native_pty_system, CommandBuilder, MasterPty, PtySize};

use crate::prelude::*;

#[allow(dead_code)]
pub struct Desktop {
    pub cmd_tx: DesktopCommandSender,
    pub backend_process: Arc<DesktopBackendProcessHandle>,
    pub msg_rx: Receiver<BackendMsg>,
    pub input: Entity<TextareaState>,
    pub _input_sub: Subscription,
    pub rename_input: Entity<TextareaState>,
    pub _rename_sub: Subscription,
    pub find_input: Entity<TextareaState>,
    pub _find_sub: Subscription,
    pub feedback_input: Entity<TextareaState>,
    pub _feedback_sub: Subscription,
    pub search_input: Entity<TextareaState>,
    pub _search_sub: Subscription,
    pub help_input: Entity<TextareaState>,
    pub _help_sub: Subscription,
    pub sessions: Vec<SessionRow>,
    pub selected: Option<String>,
    pub session_events: SessionEventStore,
    pub session_event_selection: Option<(String, String)>,
    pub lines: Vec<TurnLine>,
    pub status: String,
    pub backend: String,
    pub pending: Option<ApprovalInfo>,
    pub scroll: ScrollHandle,
    pub view: Value,
    pub loaded: bool,
    pub side_tab: SideTab,
    pub has_input_text: bool,
    pub expanded: std::collections::HashSet<String>,
    pub sidebar_width: f32,
    pub sidebar_collapsed: bool,
    pub viewport_w: f32,
    pub show_mobile_switcher: bool,
    pub show_mobile_settings: bool,
    pub mobile_settings_view: String,
    pub mobile_switcher_flat: bool,
    pub sheet_drag: Option<(f32, f32, std::time::Instant, f32)>,
    pub sheet_drag_offset: f32,
    pub mobile_collapsed: std::collections::HashSet<String>,
    pub mobile_expanded_groups: std::collections::HashSet<String>,
    pub mobile_menu_for: Option<String>,
    pub mobile_ws_input: Entity<TextareaState>,
    pub _mobile_ws_sub: Subscription,
    pub dragging_sidebar: bool,
    pub panel_open: bool,
    pub panel_expanded: bool,
    pub preview_width: f32,
    pub dragging_panel: bool,
    pub term_panel_height: f32,
    pub dragging_terminal: bool,
    pub terminal_resize_focus: FocusHandle,
    pub fixture_open: bool,
    pub fixture_approval: bool,
    pub fixture_done: bool,
    pub grow_cfg: (usize, usize),
    pub is_running: bool,
    pub starting: bool,
    pub perm_mode: String,
    pub perm_sticky: String,
    pub perm_sticky_at_ms: i64,
    pub perm_daemon_default: Option<String>,
    pub perm_daemon_default_at_ms: i64,
    pub perm_daemon_default_seen: bool,
    pub perm_observed_daemon_default: Option<Option<String>>,
    pub perm_run_started_at_ms: i64,
    pub perm_draft_pick: Option<String>,
    pub perm_draft_generation: u64,
    pub perm_explicit: std::collections::HashMap<String, String>,
    pub perm_explicit_seq: std::collections::HashMap<String, u64>,
    pub perm_explicit_write_seq: u64,
    pub perm_sticky_seq: u64,
    pub perm_modes: std::collections::HashMap<String, String>,
    pub perm_settings_write_stamps: Vec<(u64, i64, String)>,
    pub perm_settings_write_seq: u64,
    pub perm_settings_write_pending: Option<u64>,
    pub perm_teardown_gen: std::collections::HashMap<String, u64>,
    pub perm_teardown_order: Vec<String>,
    pub perm_submit_prep_in_flight: std::collections::HashMap<String, u64>,
    pub pinned: Vec<String>,
    pub ui_pref: UiPrefSync,
    pub ui_pref_loading: bool,
    pub ui_pref_buffered: Vec<(i64, serde_json::Map<String, Value>)>,
    pub ui_pref_patch_inflight: bool,
    pub unread: std::collections::HashMap<String, bool>,
    pub last_seen: std::collections::HashMap<String, String>,
    pub open_apps: Vec<String>,
    pub collapsed_groups: std::collections::HashSet<String>,
    pub expanded_groups: std::collections::HashSet<String>,
    pub sessions_section_collapsed: bool,
    pub show_session_menu: bool,
    pub renaming: bool,
    pub dev_mode: bool,
    pub at_bottom: bool,
    pub pill_new: bool,
    pub find_open: bool,
    pub find_query: String,
    pub goal_text: Option<String>,
    pub goal_judge: Option<Value>,
    pub cc_effort_descs: Option<Value>,
    pub cc_model_switch: Option<Value>,
    pub cc_cache_hint: Option<Value>,
    pub cc_cache_at: Option<std::time::Instant>,
    pub cc_cache_fetching: bool,
    pub cc_config_models: Value,
    pub cc_default_model: String,
    pub cc_fetch_claimed: bool,
    pub ms_pending: Option<MsPending>,
    pub ch_state: Option<ChState>,
    pub ch_payload: Option<(String, Vec<UploadedFile>, Vec<(String, String, String)>)>,
    pub ch_last_activity_ms: Option<i64>,
    pub ch_activity_session: String,
    pub ch_prompted_activity: Option<i64>,
    pub ch_resume_checked: Vec<String>,
    pub ch_bypass_once: bool,
    pub pending_after_compact: Option<PendingAfterCompact>,
    pub wl_pending: Option<WlPending>,
    pub fu_pending: Option<(String, std::time::Instant)>,
    pub update_status: UpdateStatus,
    pub update_check_pending: bool,
    pub update_check_message: Option<String>,
    pub update_dialog_open: bool,
    pub update_install_confirm: bool,
    pub update_auto_download: bool,
    pub update_skipped_version: Option<String>,
    pub update_notes_scroll: ScrollHandle,
    pub todo_items: Vec<(String, String)>,
    pub ctx_tokens: u64,
    pub ctx_max: u64,
    pub ctx_from_usage: bool,
    pub compacting: bool,
    pub list_mode_flat: bool,
    pub show_view_menu: bool,
    pub highlight_ws: Option<String>,
    pub pending_locate_ws: Option<String>,
    pub sessions_scroll: ScrollHandle,
    pub search_open: bool,
    pub search_query: String,
    pub search_selected: usize,
    pub help_open: bool,
    pub help_query: String,
    pub help_reset_pending: bool,
    pub find_pos: Option<usize>,
    pub show_openin_menu: bool,
    pub panel_page: PanelPage,
    pub panel_tabs: Vec<PanelTab>,
    pub panel_active_tab: Option<usize>,
    pub panel_file_payloads: std::collections::HashMap<String, FilePanelPayload>,
    pub panel_agent_payloads: std::collections::HashMap<String, Option<String>>,
    pub panel_compaction_payloads: std::collections::HashMap<String, Option<(String, String)>>,
    pub panel_side_payloads: std::collections::HashMap<String, SidePanelPayload>,
    pub panel_snapshots: std::collections::HashMap<String, PanelSnapshot>,
    pub panel_tab_drop_ix: Option<usize>,
    pub panel_ctx_menu: Option<usize>,
    pub panel_add_open: bool,
    pub files_root: Option<PathBuf>,
    pub files_root_owner: Option<String>,
    pub files_children: std::collections::HashMap<PathBuf, Vec<FileEntry>>,
    pub files_expanded: std::collections::HashSet<PathBuf>,
    pub files_scroll: ScrollHandle,
    pub preview_scroll: ScrollHandle,
    pub preview_path: Option<PathBuf>,
    pub preview_kind: Option<PreviewKind>,
    pub fixture_terminal: bool,
    pub fixture_files: bool,
    pub fixture_browser: bool,
    pub fixture_changes: bool,
    pub fixture_context: bool,
    pub fixture_settings: bool,
    pub fixture_screenshot: bool,
    pub fixture_superagent: bool,
    pub fixture_echo_done: bool,
    pub terminal_focused: bool,
    pub term_tx: Sender<BackendMsg>,
    pub term_grid: Option<Arc<std::sync::Mutex<Term<TermEventProxy>>>>,
    pub term_dims_shared: Arc<std::sync::Mutex<(u16, u16)>>,
    pub term_master: Option<Box<dyn MasterPty + Send>>,
    pub term_writer: Option<Arc<std::sync::Mutex<Box<dyn Write + Send>>>>,
    pub term_child: Option<Box<dyn portable_pty::ChildKiller + Send + Sync>>,
    pub term_live: Arc<AtomicBool>,
    pub term_owner: Option<String>,
    pub term_dims: (u16, u16),
    pub term_lines: Vec<TerminalRow>,
    pub term_exited: Option<String>,
    pub term_tabs: Vec<u64>,
    pub term_active_tab_id: u64,
    pub term_next_tab_id: u64,
    pub term_tab_store: std::collections::HashMap<u64, TermTabSnapshot>,
    pub term_tab_shells: std::collections::HashMap<u64, String>,
    pub term_tab_cwds: std::collections::HashMap<u64, String>,
    pub term_tab_pids: std::collections::HashMap<u64, u32>,
    pub term_tab_ssh: std::collections::HashMap<u64, TermSshTarget>,
    pub term_pid: Option<u32>,
    pub term_close_pending: Option<u64>,
    pub term_close_confirm: Option<(u64, String)>,
    pub term_inspect_inflight: bool,
    pub term_activity_last: Option<std::time::Instant>,
    pub term_buckets: std::collections::HashMap<String, (Vec<u64>, u64, u64)>,
    pub term_bucket_key: String,
    pub term_bucket_clock: u64,
    pub dock_h: std::rc::Rc<std::cell::Cell<f32>>,
    pub queued_prompts: Vec<QueuedRow>,
    pub approving: bool,
    pub approval_minimized: bool,
    pub approval_feedback_open: bool,
    pub approval_expanded: bool,
    pub approval_browser_details: bool,
    pub approval_pending: String,
    pub question_other: Entity<TextareaState>,
    pub _question_other_sub: Subscription,
    pub question_step: usize,
    pub question_minimized: bool,
    pub question_highlight: usize,
    pub question_answers: std::collections::HashMap<String, QuestionAnswerState>,
    pub question_iid: String,
    pub question_other_qid: String,
    pub question_other_texts: std::collections::HashMap<String, String>,
    pub question_other_pending: Option<String>,
    pub question_busy: String,
    pub goal_queue_editing_id: Option<String>,
    pub goal_queue_objective_in: Entity<TextareaState>,
    pub _goal_queue_objective_sub: Subscription,
    pub goal_queue_criterion_in: Entity<TextareaState>,
    pub _goal_queue_criterion_sub: Subscription,
    pub ws_home_openin_open: bool,
    pub show_attach_menu: bool,
    pub show_perm_menu: bool,
    pub show_model_menu: bool,
    pub titlebar_menu_open: Option<usize>,
    pub models: Vec<ModelInfo>,
    pub models_loaded: bool,
    pub auth_signed_in: Option<bool>,
    pub gate_dialog: Option<&'static str>,
    pub onboarded: bool,
    pub onboarding_step: u8,
    pub quit_confirm_pending: bool,
    pub quit_dont_ask: bool,
    pub pending_deep_link: Option<String>,
    pub pending_launch: Option<(bool, Option<String>)>,
    pub native_launch_ready: bool,
    pub pr_preview_modal: crate::apps::desktop::src::renderer::components::PrPreviewModal::PrPreviewModalState,
    pub pr_preview_bridge: crate::apps::desktop::src::renderer::composables::usePrPreview::DesktopPrPreviewBridge,
    pub pr_preview_input: Entity<TextareaState>,
    pub _pr_preview_input_sub: Subscription,
    pub auth_is_free: bool,
    pub auth_nickname: String,
    pub auth_level_name: String,
    pub auth_avatar: String,
    pub auth_workspace_name: String,
    pub managed_workspaces: Vec<ManagedWorkspaceRow>,
    pub managed_workspaces_loaded: bool,
    pub managed_workspaces_loading: bool,
    pub managed_workspaces_error: Option<String>,
    pub managed_switching_key: Option<String>,
    pub managed_recent_keys: Vec<String>,
    pub user_menu_ws_expanded: bool,
    pub ws_menu_search: Entity<TextareaState>,
    pub _ws_menu_search_sub: Subscription,
    pub ws_mobile_search: Entity<TextareaState>,
    pub _ws_mobile_search_sub: Subscription,
    pub show_user_menu: bool,
    pub show_session_info: bool,
    pub side_quote: Option<String>,
    pub terminal_dock_right: bool,
    pub settings_search_in: Entity<TextareaState>,
    pub model_search_in: Entity<TextareaState>,
    pub _model_search_sub: Subscription,
    pub model_menu_state: ComposerModelMenuState,
    pub model_menu_scroll: ScrollHandle,
    pub model_recent_ids: Vec<String>,
    pub _model_menu_sub: Subscription,
    pub preview_search_in: Entity<TextareaState>,
    pub _preview_search_sub: Subscription,
    pub preview_match_ix: usize,
    pub context_search_in: Entity<TextareaState>,
    pub _context_search_sub: Subscription,
    pub context_trace: crate::apps::desktop::src::renderer::inspector::context_panel::ContextTraceState,
    pub _context_trace_sub: Subscription,
    pub preview_goline_in: Entity<TextareaState>,
    pub _preview_goline_sub: Subscription,
    pub removed_queue_backup: Option<QueueRecovery>,
    pub queue_action_seq: u64,
    pub queue_action_pending: Option<QueueActionRequest>,
    pub queue_editor: Option<QueueEditor>,
    pub activity_follow: bool,
    pub recent_models: Vec<String>,
    pub peek_quote: Option<String>,
    pub peek_replies: Vec<(String, String)>,
    pub peek_input: Entity<TextareaState>,
    pub _peek_input_sub: Subscription,
    pub browser_vp_width: Option<f32>,
    pub browser_vp_dragging: bool,
    pub browser_vp_drag_origin: Option<(f32, f32)>,
    pub user_menu_submenu: bool,
    pub user_menu_usage: crate::apps::desktop::src::renderer::components::UserMenu::UserMenuState,
    pub _settings_search_sub: Subscription,
    pub composer_expanded: bool,
    pub clear_input_pending: bool,
    pub loading_older: bool,
    pub older_anchor: Option<(f32, f32, u32)>,
    pub transcript_line_child: Vec<Option<usize>>,
    pub transcript: crate::packages::app_components::src::chat::TranscriptList::NativeTranscriptState,
    pub transcript_selection: crate::packages::app_components::src::chat::SelectionActionBubble::SharedNativeSelection,
    pub transcript_selection_focus: FocusHandle,
    pub transcript_comment_input: Entity<TextareaState>,
    pub _transcript_comment_sub: Subscription,
    pub transcript_fold_hidden: std::collections::HashSet<usize>,
    pub transcript_pending_scroll: Option<usize>,
    pub browser_input: Entity<TextareaState>,
    pub _browser_input_sub: Subscription,
    pub browser_device_width_in: Entity<TextareaState>,
    pub _browser_device_width_sub: Subscription,
    pub browser_device_height_in: Entity<TextareaState>,
    pub _browser_device_height_sub: Subscription,
    pub browser_device_background: String,
    pub browser_device_last_responsive_width: i64,
    pub browser_device_last_responsive_height: i64,
    pub browser_device_last_responsive_orientation: String,
    pub browser_host_bounds: (f64, f64),
    pub browser_address_selected: i64,
    pub browser_input_pending_value: Option<String>,
    pub browser_device_dims_pending: Option<(String, String)>,
    pub browser_downloads_seen: bool,
    pub browser_site_error: String,
    pub browser_site_clear_pending_origin: Option<String>,
    pub browser_site_clear_origin: Option<String>,
    pub browser_rename_input: Entity<TextareaState>,
    pub _browser_rename_sub: Subscription,
    pub browser_ctx_menu: Option<usize>,
    pub browser_rename_for: Option<usize>,
    pub _browser_native_lifecycle: NativeBrowserLifecycle,
    pub browser_view: Option<Entity<WebView>>,
    pub browser_tabs: Vec<BrowserTabState>,
    pub browser_active_tab: usize,
    pub browser_next_tab_seq: u64,
    pub bridge_req_rx: Receiver<BridgeReq>,
    pub bridge_eval_tx: Sender<(u64, String)>,
    pub bridge_eval_rx: Receiver<(u64, String)>,
    pub bridge_seq: u64,
    pub bridge_pending: Vec<BridgePendingOp>,
    pub input_undo_stack: Vec<String>,
    pub input_redo_stack: Vec<String>,
    pub input_last_value: String,
    pub composer_editor: crate::packages::app_composer::src::runtime::createEditor::DesktopComposerEditor,
    pub composer_editor_scope: String,
    pub composer_editor_input: String,
    pub bridge_visual_snaps:
        std::collections::HashMap<String, (String, f32, f32, f32, f32, f32, u64, i64, f32, f32, i64, i64)>,
    pub bridge_win_origin: (f32, f32, f32),
    pub bridge_controlled_tab: Option<String>,
    pub bridge_controlled_session: Option<String>,
    pub bridge_elem_refs: std::collections::HashMap<String, std::collections::HashMap<String, String>>,
    pub bridge_elem_cache:
        std::collections::HashMap<String, (String, Vec<Value>, bool, String, u64)>,
    pub bridge_text_cache: std::collections::HashMap<String, (String, u64, Vec<Value>, bool, i64, String)>,
    pub browser_url: String,
    pub browser_error: Option<String>,
    pub browser_overlay_rx: Receiver<BrowserOverlayActionMsg>,
    pub browser_control: BrowserControlRuntime,
    pub announcement: DesktopAnnouncementController,
    pub announcement_evaluated: bool,
    pub announcement_fetch_pending: bool,
    pub announcement_muted: bool,
    pub link_card_entry_id: Option<u64>,
    pub link_card_hidden_id: Option<u64>,
    pub link_card_mode: LinkCardMode,
    pub link_card_label_in: Entity<TextareaState>,
    pub link_card_href_in: Entity<TextareaState>,
    pub _link_card_label_sub: Subscription,
    pub _link_card_href_sub: Subscription,
    pub browser_overlay_handle: Option<AnyWindowHandle>,
    pub browser_overlay_main_handle: Option<AnyWindowHandle>,
    pub browser_overlay_was_active: bool,
    pub browser_overlay_main_rect: Option<(f32, f32, f32, f32)>,
    pub browser_find_input: Entity<TextareaState>,
    pub _browser_find_sub: Subscription,
    pub browser_find_open: bool,
    pub browser_find_focus_pending: bool,
    pub browser_clear_pending: bool,
    pub browser_dialogs: Vec<PendingPageDialog>,
    pub browser_annotation_picking: Option<(String, String)>,
    pub browser_annotation_queue: Vec<BrowserAnnotationPickMsg>,
    pub browser_annotation_pending: Option<BrowserAnnotationPending>,
    pub browser_annotation_edit_pending: Option<String>,
    pub browser_captures: Vec<BrowserCaptureData>,
    pub browser_references: Vec<BrowserReferenceData>,
    pub browser_capture_uploads: std::collections::HashMap<String, String>,
    pub browser_annotation_marked: Vec<String>,
    pub browser_annotation_draft_base: Option<String>,
    pub browser_annotation_discard_pending: Option<BrowserAnnotationDiscardPending>,
    pub changes: Vec<ChangeRow>,
    pub changes_root: String,
    pub changes_loading: bool,
    pub changes_error: Option<String>,
    pub change_diff_path: String,
    pub change_diff_text: String,
    pub change_diff_loading: bool,
    pub diff_wrap: bool,
    pub changes_tree_mode: bool,
    pub changes_collapsed_dirs: std::collections::HashSet<String>,
    pub changes_scroll: ScrollHandle,
    pub change_diff_scroll: ScrollHandle,
    pub pending_attachments: Vec<UploadedFile>,
    pub uploads_in_flight: usize,
    pub attachment_scope_key: String,
    pub attachment_generation: u64,
    pub screenshot_upload_origin: Option<AttachmentOrigin>,
    pub dock_panel: Option<String>,
    pub tasks_by_session: std::collections::HashMap<String, std::collections::HashMap<String, Vec<TaskRow>>>,
    pub task_outputs: std::collections::HashMap<(String, String, String), TaskOutputEntry>,
    pub pending_task_cancellations: std::collections::HashSet<String>,
    pub pending_task_detachments: std::collections::HashSet<String>,
    pub dock_task_open: Option<String>,
    pub agent_panel_watched: Option<(String, String)>,
    pub goal_status: Option<String>,
    pub goal_criterion: Option<String>,
    pub goal_optimize: crate::packages::app_components::src::chat::dock::GoalOptimizeDialog::GoalOptimizeState,
    pub goal_active_since: Option<std::time::Instant>,
    pub goal_editing: bool,
    pub dock_goal_confirm: bool,
    pub dock_scroll: ScrollHandle,
    pub goal_edit_in: Entity<TextareaState>,
    pub _goal_edit_sub: Subscription,
    pub goal_opt_other_in: Entity<TextareaState>,
    pub _goal_opt_other_sub: Subscription,
    pub goal_opt_active_other_qid: Option<String>,
    pub last_prompt_id: Option<String>,
    pub last_prompt_session: Option<String>,
    pub input_refill_pending: Option<String>,
    pub side_agent: Option<String>,
    pub side_session: Option<String>,
    pub side_opening_for: Option<String>,
    pub side_last_failed_text: String,
    pub side_running: bool,
    pub side_sending: bool,
    pub side_inflight_attachments: Vec<UploadedFile>,
    pub side_inflight_skills: Vec<(String, String, String)>,
    pub side_user_closed: Option<String>,
    pub side_lines_cache: Vec<TurnLine>,
    pub side_lines_key: u64,
    pub agent_lines_cache: Vec<TurnLine>,
    pub agent_lines_key: (String, u64),
    pub side_close_pending: bool,
    pub side_snapshots: std::collections::HashMap<String, Vec<(String, Value, String)>>,
    pub side_chat_drafts: std::collections::HashMap<String, (String, Vec<UploadedFile>)>,
    pub side_esc_armed_until: Option<(String, std::time::Instant)>,
    pub side_active_ix: usize,
    pub side_view: Value,
    pub side_loaded: bool,
    pub side_error: Option<String>,
    pub side_clear_pending: bool,
    pub side_input: Entity<TextareaState>,
    pub _side_input_sub: Subscription,
    pub side_scroll: ScrollHandle,
    pub agents: Vec<String>,
    pub agent_views: std::collections::HashMap<String, Value>,
    pub agent_loaded: std::collections::HashSet<String>,
    pub view_agent: String,
    pub context_session: Option<String>,
    pub sidebar_multi: bool,
    pub sidebar_selected: std::collections::HashSet<String>,
    pub sidebar_delete_pending: Vec<String>,
    pub preview_wrap: bool,
    pub preview_image_fit: bool,
    pub context_page: usize,
    pub context_loading: bool,
    pub context_error: Option<String>,
    pub context_summary: Option<Value>,
    pub context_items: Vec<ContextItemRow>,
    pub context_tools: Vec<ContextItemRow>,
    pub context_total: i64,
    pub context_has_more: bool,
    pub context_loading_more: bool,
    pub context_auto_dirty: bool,
    pub context_filter_roles: Vec<String>,
    pub context_tools_open: bool,
    pub goals: Vec<GoalRow>,
    pub goal_input: Entity<TextareaState>,
    pub _goal_input_sub: Subscription,
    pub goal_clear_pending: bool,
    pub goal_draft_backup: Option<String>,
    pub goal_completed_pending: bool,
    pub goal_promotion_requested: bool,
    pub goal_promoting_id: Option<String>,
    pub goal_promote_confirm_id: Option<String>,
    pub compact_sent_at: Option<std::time::Instant>,
    pub compact_input: Entity<TextareaState>,
    pub _compact_input_sub: Subscription,
    pub context_scroll: ScrollHandle,
    pub settings_section: String,
    pub settings_data: std::collections::HashMap<String, Value>,
    pub settings_loading: bool,
    pub settings_fetch_failed: Vec<String>,
    pub settings_btn_counter: std::cell::Cell<u64>,
    pub settings_error: Option<String>,
    pub settings_scroll: ScrollHandle,
    pub provider_id_in: Entity<TextareaState>,
    pub _provider_id_sub: Subscription,
    pub provider_name_in: Entity<TextareaState>,
    pub _provider_name_sub: Subscription,
    pub provider_type_in: Entity<TextareaState>,
    pub _provider_type_sub: Subscription,
    pub provider_url_in: Entity<TextareaState>,
    pub _provider_url_sub: Subscription,
    pub provider_key_in: Entity<TextareaState>,
    pub _provider_key_sub: Subscription,
    pub provider_models_in: Entity<TextareaState>,
    pub provider_models_gen: u64,
    pub _provider_models_sub: Subscription,
    pub provider_key_env_in: Entity<TextareaState>,
    pub _provider_key_env_sub: Subscription,
    pub provider_default_model_in: Entity<TextareaState>,
    pub _provider_default_model_sub: Subscription,
    pub provider_headers_in: Entity<TextareaState>,
    pub _provider_headers_sub: Subscription,
    pub provider_env_in: Entity<TextareaState>,
    pub _provider_env_sub: Subscription,
    pub provider_models_json_in: Entity<TextareaState>,
    pub _provider_models_json_sub: Subscription,
    pub provider_maxctx_in: Entity<TextareaState>,
    pub _provider_maxctx_sub: Subscription,
    pub registry_url_in: Entity<TextareaState>,
    pub _registry_url_sub: Subscription,
    pub registry_key_in: Entity<TextareaState>,
    pub _registry_key_sub: Subscription,
    pub catalog_base_url_in: Entity<TextareaState>,
    pub catalog_search_in: Entity<TextareaState>,
    pub _catalog_search_sub: Subscription,
    pub plugin_search_in: Entity<TextareaState>,
    pub browser_dl_query_in: Entity<TextareaState>,
    pub _browser_dl_query_sub: Subscription,
    pub browser_hist_query_in: Entity<TextareaState>,
    pub _browser_hist_query_sub: Subscription,
    pub browser_site_query_in: Entity<TextareaState>,
    pub browser_ua_preset_name_in: Entity<TextareaState>,
    pub _browser_ua_preset_name_sub: Subscription,
    pub _browser_site_query_sub: Subscription,
    pub browser_site_selected: Option<String>,
    pub browser_site_clear_confirm: bool,
    pub _plugin_search_sub: Subscription,
    pub provider_delete_confirm: Option<String>,
    pub host_delete_confirm: Option<String>,
    pub host_editing: Option<String>,
    pub host_edit_enabled: bool,
    pub host_test_failed: bool,
    pub host_testing: bool,
    pub host_test_failure: String,
    pub host_test_reason: String,
    pub host_test_hint: String,
    pub host_test_detail: String,
    pub host_test_copied: bool,
    pub host_detail_copied: bool,
    pub host_save_pending: bool,
    pub host_display_names: Vec<(String, String)>,
    pub wt_batch_mode: bool,
    pub wt_selected: Vec<String>,
    pub wt_collapsed: Vec<String>,
    pub wt_confirm_paths: Vec<String>,
    pub wt_m_inspect: Option<Value>,
    pub wt_m_delete_branch: bool,
    pub wt_failed: Vec<(String, String)>,
    pub host_identity_in: Entity<TextareaState>,
    pub _host_identity_sub: Subscription,
    pub host_remote_bin_in: Entity<TextareaState>,
    pub _host_remote_bin_sub: Subscription,
    pub mcp_editing: Option<String>,
    pub mcp_transport: String,
    pub _catalog_base_url_sub: Subscription,
    pub catalog_import_for: Option<String>,
    pub provider_detail_for: Option<String>,
    pub provider_extra_prefill: Vec<(Entity<TextareaState>, String)>,
    pub plugin_source_in: Entity<TextareaState>,
    pub remote_alias_in: Entity<TextareaState>,
    pub _remote_alias_sub: Subscription,
    pub remote_rename_target: Option<String>,
    pub ticket_answer_in: Entity<TextareaState>,
    pub _ticket_answer_sub: Subscription,
    pub _plugin_source_sub: Subscription,
    pub plugin_market_source_in: Entity<TextareaState>,
    pub _plugin_market_source_sub: Subscription,
    pub plugin_market_source: Option<String>,
    pub plugin_custom_install_pending: bool,
    pub plugin_slash_toggle_pending: Option<(String, bool)>,
    pub logout_slash_pending: bool,
    pub plugin_authorize_pending: Option<String>,
    pub plugin_remove_pending: Option<String>,
    pub plugin_trust_pending: Option<String>,
    pub plugin_custom_trust_pending: bool,
    pub plugin_webbridge_guide_dismissed: bool,
    pub workspace_root_in: Entity<TextareaState>,
    pub _workspace_root_sub: Subscription,
    pub config_json_in: Entity<TextareaState>,
    pub _config_json_sub: Subscription,
    pub config_prefill_pending: Option<String>,
    pub session_warnings: Vec<String>,
    pub warning_notices: Vec<WarningNotice>,
    pub shown_session_warning_keys: std::collections::HashMap<String, std::collections::HashSet<String>>,
    pub config_warning_keys: std::collections::HashSet<String>,
    pub operations: Vec<OperationRow>,
    pub operations_session: Option<String>,
    pub prediction: Option<String>,
    pub prediction_for: Option<i64>,
    pub prompt_optimize: crate::packages::app_components::src::composer::prompt_optimize_dialog::PromptOptimizeState,
    pub input_history: Vec<String>,
    pub input_history_idx: Option<usize>,
    pub input_history_draft: Option<String>,
    pub input_history_recall: bool,
    pub esc_armed_until: Option<std::time::Instant>,
    pub cron_tasks: Vec<CronRow>,
    pub cron_session: Option<String>,
    pub cron_in: Entity<TextareaState>,
    pub _cron_in_sub: Subscription,
    pub cron_prompt_in: Entity<TextareaState>,
    pub _cron_prompt_sub: Subscription,
    pub cron_clear_pending: bool,
    pub cron_draft_backup: Option<(String, String)>,
    pub slash_open: bool,
    pub slash_selected: usize,
    pub slash_query_prev: String,
    pub mention_selected: usize,
    pub mention_dismissed: Option<String>,
    pub mention_dismissed_start: Option<usize>,
    pub slash_dismissed_start: Option<usize>,
    pub goal_armed: bool,
    pub logout_pending: bool,
    pub mode_confirm: Option<ModeConfirm>,
    pub workspace_trust: WorkspaceTrustState,
    pub trust_gate_open: bool,
    pub slash_keep_draft: bool,
    pub preview_memory: std::collections::HashMap<String, (std::path::PathBuf, PreviewKind)>,
    pub thinking_started_at: Option<std::time::Instant>,
    pub undo_selector_open: bool,
    pub undo_query: String,
    pub undo_cursor: usize,
    pub undo_query_in: Entity<TextareaState>,
    pub _undo_query_sub: Subscription,
    pub fb_popover: Option<(String, String)>,
    pub fb_reasons: Vec<String>,
    pub fb_include_session: bool,
    pub fb_detail_in: Entity<TextareaState>,
    pub _fb_detail_sub: Subscription,
    pub login_flow: Option<Value>,
    pub login_flow_started: Option<std::time::Instant>,
    pub login_copied: bool,
    pub login_region_support: Option<String>,
    pub login_region_probe_started: bool,
    pub login_active_region: Option<String>,
    pub login_auto_blocked: bool,
    pub login_poll_failures: u32,
    pub login_poll_inflight: bool,
    pub login_poll_error: bool,
    pub login_start_inflight: bool,
    pub login_start_with_region: bool,
    pub login_start_cancelled: bool,
    pub login_next_poll_at: Option<std::time::Instant>,
    pub login_last_tick: i64,
    pub login_success_deadline: Option<std::time::Instant>,
    pub membership_revoked_open: bool,
    pub wt_listing_meta: Option<(String, String, String)>,
    pub wt_base_in: Entity<TextareaState>,
    pub _wt_base_sub: Subscription,
    pub wt_branch_in: Entity<TextareaState>,
    pub _wt_branch_sub: Subscription,
    pub wt_pending_removal: Option<Value>,
    pub wt_discard_all: bool,
    pub wt_force: bool,
    pub lock_blocked: bool,
    pub occupied_pending: Option<OccupiedPending>,
    pub occupied_backup: Option<OccupiedDraftBackup>,
    pub spec_data: Option<Value>,
    pub env_data: Option<Value>,
    pub children: Vec<ChildRow>,
    pub import_candidates: Vec<ImportCand>,
    pub worktrees_ws: Option<String>,
    pub worktrees: Vec<WorktreeRow>,
    pub worktree_name_in: Entity<TextareaState>,
    pub _worktree_name_sub: Subscription,
    pub turn_changes: Vec<TurnChangeRow>,
    pub turn_changes_unrecorded: bool,
    pub turn_files: std::collections::HashMap<i64, Vec<TurnChangeRow>>,
    pub turn_files_requested: std::collections::HashSet<i64>,
    pub turn_files_session: Option<String>,
    pub toc_open: bool,
    pub toc_active_line: Option<usize>,
    pub toc_hover_ix: Option<usize>,
    pub toc_scroll: ScrollHandle,
    pub turn_hist_in: Entity<TextareaState>,
    pub _turn_hist_sub: Subscription,
    pub turn_hist_number: i64,
    pub workspace_root_pending: Option<String>,
    pub media_cache: std::collections::HashMap<String, String>,
    pub media_fetching: std::collections::HashSet<String>,
    pub media_failed: std::collections::HashSet<String>,
    pub media_viewer: Option<(Vec<String>, usize)>,
    pub media_ctx_menu: Option<(f32, f32)>,
    pub root_window: Option<gpui_kit::AnyWindowHandle>,
    pub root_focus: FocusHandle,
    pub _root_focus_in_sub: Subscription,
    pub _root_blur_sub: Subscription,
    pub window_focused: bool,
    pub swarm_on: bool,
    pub wt_env_worktree: bool,
    pub wt_branches_root: String,
    pub wt_branches: Option<Value>,
    pub wt_branch_pick: Option<String>,
    pub wt_include_local: bool,
    pub wt_use_remote: bool,
    pub wt_block_open: bool,
    pub wt_block_key: String,
    pub wt_card_busy: Option<String>,
    pub wt_card_output_open: bool,
    pub wt_card_key: String,
    pub wt_delete_branch: bool,
    pub wt_inspect: Option<Value>,
    pub wt_inspect_path: String,
    pub tower_on: bool,
    pub screenshot_active: bool,
    pub screenshot_drag: Option<(f32, f32, f32, f32)>,
    pub shot_frame_pending: bool,
    pub shot_frame: Option<ShotFrameState>,
    pub shot_frame_scale: f32,
    pub shot_phase_edit: bool,
    pub shot_sel: Option<(f32, f32, f32, f32)>,
    pub shot_pointer: Option<(f32, f32)>,
    pub shot_candidates: Vec<ShotWindowCandidate>,
    pub shot_drag_candidate: Option<(f32, f32, f32, f32)>,
    pub shot_origin: (i32, i32),
    pub shot_tool: ShotTool,
    pub shot_line_arrow: bool,
    pub shot_shape_ellipse: bool,
    pub shot_selected: Option<u64>,
    pub shot_style: ShotStyle,
    pub shot_annotations: Vec<ShotAnnotation>,
    pub shot_history: Vec<Vec<ShotAnnotation>>,
    pub shot_history_ix: usize,
    pub shot_next_id: u64,
    pub shot_drawing: Option<ShotDrawing>,
    pub shot_dragging_ann: Option<u64>,
    pub shot_moving_sel: Option<((f32, f32), (f32, f32, f32, f32))>,
    pub shot_resizing_sel: Option<(String, (f32, f32), (f32, f32, f32, f32), f32, bool, bool)>,
    pub shot_space: bool,
    pub shot_busy: bool,
    pub shot_message: String,
    pub shot_armed: Option<ShotAction>,
    pub shot_reselect_armed: bool,
    pub shot_loupe_hex: bool,
    pub shot_loupe_shift_armed: bool,
    pub shot_loupe_copied: bool,
    pub shot_loupe_pinned: bool,
    pub shot_loupe_pos: (f32, f32),
    pub shot_preview_rev: u64,
    pub shot_wheel_acc: f32,
    pub shot_wheel_last: std::time::Instant,
    pub shot_comment_in: Entity<TextareaState>,
    pub shot_text_in: Entity<TextareaState>,
    pub shot_text_editing: Option<u64>,
    pub shot_text_pos: (f32, f32),
    pub shot_manipulating: bool,
    pub shot_alt_down: bool,
    pub shot_shift_down: bool,
    pub shot_viewport: (f32, f32),
    pub super_snapshot: Option<Value>,
    pub super_attentions: Vec<String>,
    pub super_events_started: bool,
    pub rating: Option<RatingPhase>,
    pub rating_gen: u64,
    pub hello_data: Option<Value>,
    pub tower_data: Option<Value>,
    pub hello_in: Entity<TextareaState>,
    pub _hello_sub: Subscription,
    pub space_name_in: Entity<TextareaState>,
    pub space_goal_in: Entity<TextareaState>,
    pub _space_goal_sub: Subscription,
    pub space_projects_in: Entity<TextareaState>,
    pub _space_projects_sub: Subscription,
    pub space_context_in: Entity<TextareaState>,
    pub _space_context_sub: Subscription,
    pub space_editing: Option<String>,
    pub space_context_revision: String,
    pub super_ticket_detail: Option<Value>,
    pub super_evals: Option<Value>,
    pub super_eval_decision: String,
    pub super_unavailable: bool,
    pub super_seen_attention: std::collections::HashSet<String>,
    pub ws_skills_ws: Option<String>,
    pub ws_skills: Vec<WsSkillRow>,
    pub ws_config_dirs: Vec<String>,
    pub ws_adddir_in: Entity<TextareaState>,
    pub ws_menu_for: Option<String>,
    pub shortcut_overrides: std::collections::HashMap<String, Option<String>>,
    pub _ws_adddir_sub: Subscription,
    pub host_fill_pending: Option<String>,
    pub _space_name_sub: Subscription,
    pub pending_skills: Vec<(String, String, String)>,
    pub pending_inline_pills: Vec<InlinePillEntry>,
    pub input_paste_rewrite_pending: Option<(String, usize)>,
    pub pasted_rewrite_guard: bool,
    pub input_drafts: std::collections::HashMap<String, (String, Vec<UploadedFile>, Vec<(String, String, String)>, Vec<InlinePillEntry>)>,
    pub draft_scope_seen: String,
    pub pending_delete_id: Option<String>,
    pub move_for: Option<String>,
    pub last_feedback_id: Option<i64>,
    pub feedback_include_session: bool,
    pub feedback_category: String,
    pub native_feedback: NativeFeedbackState,
    pub active_prediction_id: Option<String>,
    pub active_prediction_session: Option<String>,
    pub prediction_accept_pending: bool,
    pub context_detail: Option<Value>,
    pub context_detail_id: String,
    pub context_detail_source: bool,
    pub context_json_open: std::collections::HashMap<String, bool>,
    pub context_json_expand: std::collections::HashSet<String>,
    pub context_last_nav: Option<std::time::Instant>,
    pub context_nav_pending: Option<usize>,
    pub session_mcp: Vec<SessionMcpRow>,
    pub session_mcp_detail: Option<Value>,
    pub feedback_file_in: Entity<TextareaState>,
    pub fonts_in: Entity<TextareaState>,
    pub _fonts_sub: Subscription,
    pub agent_default_model_in: Entity<TextareaState>,
    pub _agent_default_model_sub: Subscription,
    pub secondary_model_in: Entity<TextareaState>,
    pub _secondary_model_sub: Subscription,
    pub secondary_effort_in: Entity<TextareaState>,
    pub _secondary_effort_sub: Subscription,
    pub secondary_settings: Option<crate::apps::desktop::src::renderer::components::settings::settings_dialog::SecondarySettingsUi>,
    pub secondary_search_in: Entity<TextareaState>,
    pub _secondary_search_sub: Subscription,
    pub advisor_model_in: Entity<TextareaState>,
    pub _advisor_model_sub: Subscription,
    pub advisor_effort_in: Entity<TextareaState>,
    pub secondary_clear_pending: bool,
    pub _advisor_effort_sub: Subscription,
    pub browser_ua_in: Entity<TextareaState>,
    pub _browser_ua_sub: Subscription,
    pub browser_ua_mode: String,
    pub browser_section: String,
    pub shortcut_search_in: Entity<TextareaState>,
    pub _shortcut_search_sub: Subscription,
    pub shortcut_edit_in: Entity<TextareaState>,
    pub _shortcut_edit_sub: Subscription,
    pub shortcut_edit_for: Option<String>,
    pub shortcut_recording: bool,
    pub agent_prefill_pending: Vec<(Entity<TextareaState>, String)>,
    pub files_search_hits: Vec<(String, String, String)>,
    pub files_grep_hits: Vec<(String, i64, String)>,
    pub files_grep_mode: bool,
    pub files_search_in: Entity<TextareaState>,
    pub _files_search_sub: Subscription,
    pub files_mkdir_in: Entity<TextareaState>,
    pub _files_mkdir_sub: Subscription,
    pub files_mkdir_open: bool,
    pub files_show_hidden: bool,
    pub git_branch: String,
    pub git_ahead: i64,
    pub git_behind: i64,
    pub git_additions: i64,
    pub git_deletions: i64,
    pub git_pr_label: String,
    pub git_pr_url: String,
    pub turn_diff: Option<(i64, String)>,
    pub turn_diff_start: String,
    pub turn_diff_rows: Vec<(u8, String)>,
    pub turn_diff_ready: bool,
    pub turn_diff_path: String,
    pub turn_diff_end: String,
    pub agent_panel_id: Option<String>,
    pub agent_prompt_expanded_for: Option<(String, String)>,
    pub bash_copied_for: Option<(String, String, std::time::Instant)>,
    pub compaction_panel: Option<(String, String)>,
    pub preview_text: String,
    pub preview_truncated: Option<(u64, u64)>,
    pub fs_browse: Option<Value>,
    pub fs_home_recent: Vec<String>,
    pub agents_md_text: Option<String>,
    pub agents_md_dirty: bool,
    pub tool_draft_enabled: Option<Vec<String>>,
    pub tool_draft_disabled: Option<Vec<String>>,
    pub tool_draft_seed: String,
    pub tool_draft_dirty: bool,
    pub tool_draft_enabled_undefined: bool,
    pub tool_draft_discard_pending: bool,
    pub agents_md_etag: String,
    pub agents_md_line_ending: String,
    pub agents_md_discard_pending: bool,
    pub agents_md_in: Entity<TextareaState>,
    pub _agents_md_sub: Subscription,
    pub notify_enabled: bool,
    pub running_send_steer: bool,
    pub running_tip_seen: bool,
    pub running_tip_visible: bool,
    pub window_mode_pref: String,
    pub window_mode_applied: Option<String>,
    pub prevent_sleep_mode: String,
    pub host_tested_for: Option<String>,
    pub remote_conflict: Option<Value>,
    pub remote_restore_pref: bool,
    pub last_remote_enabled: bool,
    pub fonts_target: Option<String>,
    pub version_clicks: u32,
    pub version_last_click: std::time::Instant,
    pub runtime_env_open: bool,
    pub plugin_detail_entry: Option<Value>,
    pub plugin_updates: Vec<Value>,
    pub plugin_updates_busy: bool,
    pub plugin_info: Option<Value>,
    pub plugin_info_busy: Option<String>,
    pub archive_query_in: Entity<TextareaState>,
    pub _archive_query_sub: Subscription,
    pub archive_ws_filter: String,
    pub archive_sort: String,
    pub archive_delete_confirm: Option<String>,
    pub session_admin_status: String,
    pub session_admin_selected: Vec<String>,
    pub session_admin_confirm: Option<String>,
    pub session_admin_receipt: Option<String>,
    pub session_admin_live: crate::packages::app_client::src::client::useSessionAdmin::SessionAdminLiveState,
    pub session_admin_workspace_query: Entity<TextareaState>,
    pub _session_admin_workspace_query_sub: Subscription,
    pub session_admin_from: Entity<TextareaState>,
    pub _session_admin_from_sub: Subscription,
    pub session_admin_to: Entity<TextareaState>,
    pub _session_admin_to_sub: Subscription,
    pub github_token_in: Entity<TextareaState>,
    pub _github_token_sub: Subscription,
    pub runtime_home_in: Entity<TextareaState>,
    pub _runtime_home_sub: Subscription,
    pub runtime_oauth_in: Entity<TextareaState>,
    pub _runtime_oauth_sub: Subscription,
    pub runtime_base_in: Entity<TextareaState>,
    pub _runtime_base_sub: Subscription,
    pub runtime_relay_in: Entity<TextareaState>,
    pub _runtime_relay_sub: Subscription,
    pub runtime_env_invalid: Option<String>,
    pub optimizer_timeout_in: Entity<TextareaState>,
    pub _optimizer_timeout_sub: Subscription,
    pub optimizer_effort_in: Entity<TextareaState>,
    pub _optimizer_effort_sub: Subscription,
    pub lab_beta_confirm: bool,
    pub theme_scheme: String,
    pub ui_locale: String,
    pub client_locale: Arc<std::sync::RwLock<String>>,
    pub client_api: Option<Arc<crate::packages::app_core::src::api::daemon::client::DaemonKimiWebApi>>,
    pub client_root: crate::packages::app_client::src::client::useKimiWebClient::ClientHookRegistry,
    pub pipeline_input_generation: u64,
    pub dock_icon_choice: String,
    pub pending_compact: Option<PendingCompact>,
    pub local_queue_by_session: std::collections::HashMap<String, Vec<LocalQueuedPrompt>>,
    pub local_queue_counter: u64,
    pub local_queue_flush_in_flight: Option<String>,
    pub local_queue_retry_at: Option<std::time::Instant>,
    pub auto_compacted_at: Option<std::time::Instant>,
    pub last_compaction_key: Option<String>,
    pub side_pending_text: Option<String>,
    pub spec_on: bool,
    pub hello_on: bool,
    pub meta_show_version: bool,
    pub tower_status_pending: bool,
    pub meta_info: Option<Value>,
    pub plugin_commands: Vec<(String, String, String)>,
    pub _feedback_file_sub: Subscription,
    pub composer_skills: Vec<(String, String)>,
    pub mention_query: Option<String>,
    pub mention_results: Vec<String>,
    pub mention_gen: u64,
    pub mention_for: String,
    pub provider_editing: Option<String>,
    pub provider_edit_had_key: bool,
    pub provider_edit_had_headers: bool,
    pub provider_edit_had_env: bool,
    pub provider_edit_had_default: bool,
    pub provider_prefill_pending: Option<(String, String, String, String, String)>,
    pub provider_clear_pending: bool,
    pub host_target_in: Entity<TextareaState>,
    pub _host_target_sub: Subscription,
    pub host_name_in: Entity<TextareaState>,
    pub _host_name_sub: Subscription,
    pub mcp_name_in: Entity<TextareaState>,
    pub _mcp_name_sub: Subscription,
    pub mcp_target_in: Entity<TextareaState>,
    pub _mcp_target_sub: Subscription,
    pub feedback_in: Entity<TextareaState>,
    pub _feedback_sub2: Subscription,
    pub mcp_flow_id: Option<String>,
    pub plugin_preview: Option<Value>,
}

impl Drop for Desktop {
    fn drop(&mut self) {
        self.composer_editor.destroy();
        crate::packages::app_client::src::client::useKimiWebClient::release(&mut self.client_root);
        if let Some(api) = self.client_api.take() { crate::packages::app_client::src::client::api::release_desktop_client_api(&api); }
    }
}

impl Desktop {
    fn feedback_host_for(&self, session_id: Option<&str>) -> Option<String> {
        session_id.and_then(|session_id| self.sessions.iter().find(|session| session.id == session_id))
            .map(|session| session.host_id.clone()).filter(|host| !host.is_empty())
    }

    pub fn native_turn_feedback_target(&self, turn_id: &str, reply_id: &str) -> Option<NativeFeedbackTarget> {
        Some(NativeFeedbackTarget::Turn { session_id: self.selected.clone()?, turn_id: turn_id.into(), reply_id: reply_id.into() })
    }

    fn native_feedback_failed(&mut self, request: &NativeFeedbackRequest, previous_cancelled: bool, error: String) {
        let stale_receipt = matches!(error.as_str(), "Feedback update context has expired" | "Feedback account changed" | "Feedback session owner changed");
        if self.native_feedback.failed(request, previous_cancelled || stale_receipt, error.clone()) {
            let restored_different_rating = self.native_feedback.entry(&request.target).and_then(|entry| entry.active_rating.as_deref())
                .is_some_and(|rating| rating != request.rating);
            if restored_different_rating && self.native_feedback.popover.as_ref() == Some(&request.target) {
                self.native_feedback.popover = None;
                self.fb_popover = None;
            }
            self.push_operation_failure("submitFeedback", &error, request.target.session_id().map(str::to_string), None, None);
        }
    }

    pub fn submit_native_global_feedback(&mut self, content: String, include_session: bool, category: String) {
        let session = self.selected.clone();
        let host = self.feedback_host_for(session.as_deref());
        let Some(request) = self.native_feedback.begin_global(session, host) else { return; };
        self.last_feedback_id = None;
        if let Err(error) = self.cmd_tx.send(UiCmd::SubmitFeedback(request.clone(), content, include_session, category)) {
            self.native_feedback_failed(&request, false, error.to_string());
        }
    }

    pub fn submit_native_turn_feedback(&mut self, turn_id: String, reply_id: String, rating: &str) {
        let Some(target) = self.native_turn_feedback_target(&turn_id, &reply_id) else { return; };
        let retry = self.native_feedback.popover.as_ref() == Some(&target)
            && self.native_feedback.entry(&target).is_some_and(|entry| entry.error.is_some() && entry.feedback_id.is_none());
        let host = self.feedback_host_for(target.session_id());
        let Some(request) = self.native_feedback.begin_turn(target.clone(), rating, host) else { return; };
        let cancel_only = matches!(request.action, NativeFeedbackAction::Rating { cancel_only: true, .. });
        if rating == "down" && !cancel_only {
            self.native_feedback.popover = Some(target);
            self.fb_popover = Some((turn_id, reply_id));
            if !retry {
                self.fb_reasons.clear();
                self.fb_include_session = false;
                self.agent_prefill_pending.push((self.fb_detail_in.clone(), String::new()));
            }
        } else {
            self.native_feedback.popover = None;
            self.fb_popover = None;
            self.fb_reasons.clear();
        }
        if let Err(error) = self.cmd_tx.send(UiCmd::TurnFeedback(request.clone())) {
            self.native_feedback_failed(&request, false, error.to_string());
        }
    }

    pub fn submit_native_feedback_details(&mut self, body: Value) {
        let Some(target) = self.native_feedback.popover.clone().filter(|target| target.session_id() == self.selected.as_deref()) else { return; };
        let Some(request) = self.native_feedback.begin_details(&target, body) else { return; };
        if let Err(error) = self.cmd_tx.send(UiCmd::TurnFeedback(request.clone())) {
            self.native_feedback_failed(&request, false, error.to_string());
        }
    }

    pub fn synchronize_native_composer(&mut self, input: &str) -> Result<(), String> {
        use crate::packages::app_composer::src::features::attachment::entry::{AttachmentEntry, AttachmentKind};
        use crate::packages::app_composer::src::model::snapshot::ComposerDocumentSnapshot;
        use crate::packages::app_composer::src::runtime::createEditor::text_to_doc_node;
        let origin = self.upload_origin();
        let scope = origin.scope_key();
        let scope_changed = self.composer_editor_scope != scope;
        let wire = crate::packages::app_composer::src::model::wire_codec::expand_inline_pills(input, &self.pending_inline_pills);
        let entries: Vec<_> = self.pending_attachments.iter().map(|file| {
            let kind = if file.media_type.starts_with("image/") { AttachmentKind::Image } else if file.media_type.starts_with("video/") { AttachmentKind::Video } else { AttachmentKind::File };
            let mut entry = AttachmentEntry::new(&file.id, &file.origin.media_key(&file.id), kind, &file.name);
            entry.file_id = Some(file.id.strip_prefix("s:").unwrap_or(&file.id).to_string());
            entry.session_id = file.id.starts_with("s:").then(|| file.origin.session_id.clone()).flatten();
            entry.media_type = Some(file.media_type.clone());
            entry.size = Some(file.size as f64);
            if self.browser_captures.iter().any(|capture| capture.screenshot.as_ref().is_some_and(|screenshot| screenshot.attachment_id == file.id)) { entry.purpose = Some("browser-screenshot".into()); }
            entry
        }).collect();
        let mut references = Vec::new();
        for reference in &self.browser_references {
            let mut value = json!({ "id": reference.id, "captureId": reference.capture_id });
            if let Some(comment) = &reference.comment { value["comment"] = json!(comment); }
            if let Some(include) = reference.include_screenshot { value["includeScreenshot"] = json!(include); }
            references.push(crate::packages::app_core::src::browserReference::parseBrowserReference(&value).ok_or_else(|| format!("Invalid browser reference {}", reference.id))?);
        }
        let mut captures = Vec::new();
        for capture in &self.browser_captures {
            captures.push(crate::packages::app_core::src::browserReference::parseBrowserCapture(&capture.to_wire_json()).ok_or_else(|| format!("Invalid browser capture {}", capture.id))?);
        }
        let order = entries.iter().map(|entry| entry.att_id.clone()).collect();
        let snapshot = ComposerDocumentSnapshot::new(text_to_doc_node(&wire, &entries), entries, order, references, captures);
        let signature = snapshot.to_json().to_string();
        if scope_changed {
            if !self.composer_editor_scope.is_empty() { self.composer_editor.stash_state(&self.composer_editor_scope); }
            let restored = self.composer_editor.restore_state(&scope);
            if !restored || self.composer_editor.get_snapshot().to_json() != snapshot.to_json() {
                self.composer_editor.set_snapshot(&snapshot).map_err(str::to_string)?;
            }
            self.composer_editor_scope = scope;
            self.composer_editor_input = signature;
        } else if signature != self.composer_editor_input {
            self.composer_editor.synchronize_native_snapshot(&snapshot).map_err(str::to_string)?;
            self.composer_editor_input = signature;
        }
        Ok(())
    }

    pub fn native_composer_snapshot(&mut self, cx: &mut Context<Self>) -> Result<crate::packages::app_composer::src::model::snapshot::ComposerDocumentSnapshot, String> {
        let input = self.input.read(cx).value().to_string();
        self.synchronize_native_composer(&input)?;
        Ok(self.composer_editor.get_snapshot())
    }

    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        #[cfg(windows)]
        spawn_global_hotkeys_once();
        spawn_tray_once();
        let root_focus = cx.focus_handle();
        let terminal_resize_focus = cx.focus_handle();
        window.focus(&root_focus, cx);
        window.on_window_should_close(cx, |window, cx| {
            #[cfg(windows)]
            if tray_hide_on_close() {
                let wb_bounds = match window.window_bounds() {
                    gpui_kit::WindowBounds::Windowed(b)
                    | gpui_kit::WindowBounds::Maximized(b)
                    | gpui_kit::WindowBounds::Fullscreen(b) => b,
                };
                save_window_bounds(wb_bounds);
                tray_hide_main_window();
                return false;
            }
            let should_close = match window.root::<Desktop>() {
                Some(Some(entity)) => entity
                    .update(cx, |this, cx| {
                        if (this.is_running || this.last_remote_enabled)
                            && !this.quit_dont_ask
                        {
                            this.quit_confirm_pending = true;
                            cx.notify();
                            false
                        } else {
                            this.capture_panel_snapshot();
                            mark_clean_exit();
                            true
                        }
                    })
                    ,
                _ => true,
            };
            if should_close {
                let wb_bounds = match window.window_bounds() {
                    gpui_kit::WindowBounds::Windowed(b)
                    | gpui_kit::WindowBounds::Maximized(b)
                    | gpui_kit::WindowBounds::Fullscreen(b) => b,
                };
                save_window_bounds(wb_bounds);
                mark_clean_exit();
            }
            should_close
        });
        let _root_focus_in_sub = cx.on_focus_in(&root_focus, window, |this, _window, cx| {
            let gained = !this.window_focused;
            this.window_focused = true;
            clear_system_light_cache();
            if gained {
                this.poll_login_now(cx);
            }
            cx.notify();
        });
        let _root_blur_sub = cx.on_blur(&root_focus, window, |this, _window, cx| {
            this.window_focused = false;
            cx.notify();
        });
        let ui_state_snapshot = read_ui_state_value();
        let init_locale = initial_locale_with(&ui_state_snapshot);
        let (cmd_tx, cmd_rx) = channel::<UiCmd>();
        let cmd_tx = DesktopCommandSender::new(cmd_tx);
        let (msg_tx, msg_rx) = channel::<BackendMsg>();
        let (bridge_req_tx, bridge_req_rx) = channel::<BridgeReq>();
        let (bridge_eval_tx, bridge_eval_rx) = channel::<(u64, String)>();
        let (browser_overlay_tx, browser_overlay_rx) =
            channel::<BrowserOverlayActionMsg>();
        let _ = BROWSER_OVERLAY_SENDER.set(browser_overlay_tx);
        if let Some(dir) = electron_ui_state_path().and_then(|path| path.parent().map(Path::to_path_buf)) {
            crate::apps::desktop::src::main::browser::browser_sites::configure_browser_sites_user_data_dir(dir);
        }
        start_browser_bridge(bridge_req_tx);
        let term_tx = msg_tx.clone();
        let backend_process = start_desktop_backend_process(cmd_rx, msg_tx);
        let input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder(t(init_locale, "ph.composer"))
                .auto_grow(1, 10)
                .submit_on_enter(true)
        });
        let input_sub = cx.subscribe(&input, |this, _input, event, cx| {
            match event {
                InputEvent::Change => {
                    let mut value = this.input.read(cx).value().to_string();
                    if this.pasted_rewrite_guard {
                        this.pasted_rewrite_guard = false;
                    } else if !this.input_history_recall && value != this.input_last_value {
                        if let Some(clip) = cx.read_from_clipboard().and_then(|i| i.text()) {
                            let (pre, suf) = common_affix(&this.input_last_value, &value);
                            let inserted = &value[pre..value.len() - suf];
                            let normalized =
                                inserted.replace("\r\n", "\n").replace('\r', "\n");
                            if is_long_pasted_text(inserted)
                                && (inserted == clip.as_str() || normalized == clip)
                            {
                                let mut cleaned = String::with_capacity(pre + suf);
                                cleaned.push_str(&this.input_last_value[..pre]);
                                cleaned.push_str(
                                    &this.input_last_value[this.input_last_value.len() - suf..],
                                );
                                this.pending_inline_pills.push(InlinePillEntry {
                                    anchor: pre,
                                    kind: InlinePillKind::Pasted(normalized),
                                });
                                this.input_paste_rewrite_pending =
                                    Some((cleaned.clone(), pre));
                                value = cleaned;
                            }
                        }
                    }
                    if this.input_history_recall {
                        this.input_history_recall = false;
                    } else {
                        this.input_history_idx = None;
                        this.input_history_draft = None;
                    }
                    if value != this.input_last_value {
                        this.pipeline_input_generation = this.pipeline_input_generation.wrapping_add(1);
                        if !this.input_last_value.is_empty() || !this.input_undo_stack.is_empty() {
                            this.input_undo_stack.push(this.input_last_value.clone());
                            if this.input_undo_stack.len() > 100 {
                                this.input_undo_stack.remove(0);
                            }
                            this.input_redo_stack.clear();
                        }
                        this.input_last_value = value.clone();
                    }
                    let has = !value.is_empty();
                    let became_empty = this.has_input_text && !has;
                    if has && !this.prediction_input_empty(cx) {
                        this.prediction_accept_pending = false;
                    }
                    if this.has_input_text != has {
                        this.has_input_text = has;
                    }
                    if became_empty
                        && this.prediction.is_none()
                        && this.view_agent == "main"
                        && this.can_use_prompt_prediction(cx)
                    {
                        if let (Some(sid), Some(ordinal)) = (
                            this.selected.clone(),
                            this.view
                                .get("turns")
                                .and_then(Value::as_array)
                                .and_then(|t| t.last())
                                .and_then(|t| t.get("ordinal"))
                                .and_then(Value::as_i64),
                        ) {
                            if this.prediction_for != Some(ordinal) {
                                this.prediction_for = Some(ordinal);
                                if this.cmd_tx.send(UiCmd::PredictNext(sid, ordinal)).is_err() {
                                    this.prediction_for = None;
                                }
                            }
                        }
                    }
                    let token_start = value
                        .rfind(|c: char| c.is_whitespace())
                        .map(|i| i + value[i..].chars().next().map(|c| c.len_utf8()).unwrap_or(1))
                        .unwrap_or(0);
                    if let Some(ds) = this.slash_dismissed_start {
                        if !matches!(value.get(ds..), Some(s) if s.starts_with('/') || s.starts_with('、')) {
                            this.slash_dismissed_start = None;
                        }
                    }
                    if let Some(ds) = this.mention_dismissed_start {
                        if !matches!(value.get(ds..), Some(s) if s.starts_with('@') || s.starts_with('＠')) {
                            this.mention_dismissed_start = None;
                        }
                    }
                    let slash = (value[token_start..].starts_with('/')
                        || (token_start == 0 && value.starts_with('、')))
                        && this.slash_dismissed_start != Some(token_start);
                    if this.slash_open != slash {
                        this.slash_open = slash;
                    }
                    this.slash_selected = 0;
                    match trailing_mention(&value) {
                        Some((at, q)) => {
                            this.slash_open = false;
                            if this.mention_dismissed_start == Some(at) {
                                this.mention_query = None;
                            } else {
                                if this.mention_for != q {
                                    this.mention_for = q.clone();
                                    this.mention_selected = 0;
                                    let root = this.session_workspace_root();
                                    this.mention_gen += 1;
                                    let gen = this.mention_gen;
                                    if this
                                        .cmd_tx
                                        .send(UiCmd::MentionSuggest(root, q.clone(), gen))
                                        .is_err()
                                    {
                                        this.mention_results.clear();
                                    }
                                }
                                this.mention_query = Some(q);
                            }
                        }
                        None => {
                            this.mention_query = None;
                        }
                    }
                    if let Err(error) = this.synchronize_native_composer(&value) { this.status = error; }
                    cx.notify();
                }
                InputEvent::Focus => {
                    if this.terminal_focused {
                        this.terminal_focused = false;
                        cx.notify();
                    }
                }
                _ => {}
            }
        });
        let rename_input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(1, 1)
                .submit_on_enter(true)
        });
        let rename_sub = cx.subscribe(&rename_input, |this, _input, event, cx| {
            if matches!(event, InputEvent::PressEnter { shift: false, .. }) {
                this.commit_rename(cx);
            }
        });
        let find_input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder(t(init_locale, "ph.find"))
                .auto_grow(1, 1)
        });
        let find_sub = cx.subscribe(&find_input, |this, _input, event, cx| {
            match event {
                InputEvent::Change => {
                    let q = this.find_input.read(cx).value().to_string();
                    if this.find_query != q {
                        this.find_query = q;
                        this.find_pos = None;
                        cx.notify();
                    }
                }
                InputEvent::PressEnter { shift, .. } => {
                    this.find_advance(!shift, cx);
                }
                _ => {}
            }
        });
        let browser_find_input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder(t(init_locale, "browser.find.placeholder"))
                .auto_grow(1, 1)
        });
        let browser_find_sub = cx.subscribe(&browser_find_input, |this, _input, event, cx| {
            match event {
                InputEvent::Change => {
                    let q = this.browser_find_input.read(cx).value().to_string();
                    if q.is_empty() {
                        this.browser_stop_find(cx);
                    } else {
                        this.browser_run_find_query(true, false, cx);
                    }
                }
                InputEvent::PressEnter { shift, .. } => {
                    this.browser_run_find_query(!shift, true, cx);
                }
                _ => {}
            }
        });
        let feedback_input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder(t(init_locale, "ph.approve_feedback"))
                .auto_grow(3, 6)
        });
        let feedback_sub = cx.subscribe(&feedback_input, |_this, _input, event, _cx| {
            if matches!(event, InputEvent::Change) {}
        });
        let question_other = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder(t(init_locale, "question.otherPlaceholder"))
                .auto_grow(1, 3)
        });
        let question_other_sub = cx.subscribe(&question_other, |this, _input, event, cx| {
            if matches!(event, InputEvent::Change) && this.pending.as_ref().map(|p| p.kind.as_str()) == Some("question") {
                this.question_sync_other_typed(cx);
                cx.notify();
            }
        });
        let shot_comment_in = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder(t(init_locale, "shot.comment"))
                .auto_grow(1, 4)
        });
        let shot_text_in = cx.new(|cx| TextareaState::new(window, cx).auto_grow(1, 4));
        let search_input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder(t(init_locale, "ph.search_sessions"))
                .auto_grow(1, 1)
        });
        let search_sub = cx.subscribe(&search_input, |this, _input, event, cx| {
            match event {
                InputEvent::Change => {
                    let q = this.search_input.read(cx).value().to_string();
                    if this.search_query != q {
                        this.search_query = q;
                        this.search_selected = 0;
                        cx.notify();
                    }
                }
                InputEvent::PressEnter { shift: false, .. } => {
                    let items = this.search_items();
                    if let Some(item) = items.get(this.search_selected).cloned() {
                        this.activate_search_item(&item, cx);
                    }
                }
                _ => {}
            }
        });
        let mobile_ws_input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder(t(init_locale, "mobile.wsSearch"))
                .auto_grow(1, 1)
        });
        let mobile_ws_sub = cx.subscribe(&mobile_ws_input, |_this, _input, event, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        });
        let ws_menu_search = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder(t(init_locale, "account.search_workspaces"))
                .auto_grow(1, 1)
        });
        let ws_menu_search_sub = cx.subscribe(&ws_menu_search, |_this, _input, event, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        });
        let settings_search_in = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder(t(init_locale, "hdr.search"))
                .auto_grow(1, 1)
        });
        let settings_search_sub = cx.subscribe(&settings_search_in, |_this, _input, event, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        });
        let model_search_in = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder(t(init_locale, "status.searchModels"))
                .auto_grow(1, 1)
        });
        let model_search_sub = cx.subscribe(&model_search_in, |this, _input, event, cx| {
            if matches!(event, InputEvent::Change) {
                this.model_menu_state.active_key.clear();
                this.model_menu_state.detail_model_id = None;
                this.model_menu_state.providers_open = false;
                this.model_menu_state.efforts_open = false;
                this.model_menu_scroll.scroll_to_top_of_item(0);
                cx.notify();
            }
        });
        let model_menu_sub = cx.observe_in(&cx.entity(), window, |this, _entity, window, cx| {
            this.model_menu_sync(window, cx);
        });
        let preview_search_in = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder(t(init_locale, "hdr.search"))
                .auto_grow(1, 1)
        });
        let preview_search_sub = cx.subscribe(&preview_search_in, |this, _input, event, cx| {
            if matches!(event, InputEvent::Change) {
                this.preview_match_ix = 0;
                cx.notify();
            }
        });
        let context_search_in = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder(t(init_locale, "hdr.search"))
                .auto_grow(1, 1)
        });
        let context_search_sub = cx.subscribe(&context_search_in, |this, _input, event, cx| {
            if matches!(event, InputEvent::Change) {
                this.context_search_changed(cx);
            }
        });
        let context_trace_sub = cx.observe_in(&cx.entity(), window, |this, _entity, window, cx| {
            this.context_trace_sync(window, cx);
        });
        let preview_goline_in = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder(t(init_locale, "filePreview.goToLine"))
                .auto_grow(1, 1)
        });
        let preview_goline_sub = cx.subscribe(&preview_goline_in, |_this, _input, event, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        });
        let transcript_comment_input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder(t(init_locale, "selection.commentPlaceholder"))
                .auto_grow(1, 4)
        });
        let transcript_comment_sub = cx.subscribe(&transcript_comment_input, |this, _, event, cx| {
            if matches!(event, InputEvent::PressEnter { shift: false, .. }) {
                this.submit_transcript_comment(cx);
            }
            cx.notify();
        });
        let peek_input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder(if init_locale == Locale::Zh { "针对引用继续追问…" } else { "Ask a follow-up…" })
                .auto_grow(1, 3)
        });
        let peek_input_sub = cx.subscribe(&peek_input, |_this, _input, event, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        });
        let ws_mobile_search = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder(t(init_locale, "account.search_workspaces"))
                .auto_grow(1, 1)
        });
        let ws_mobile_search_sub = cx.subscribe(&ws_mobile_search, |_this, _input, event, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        });
        let help_input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder(t(init_locale, "settings.toolsDialogs.helpSearchPlaceholder"))
                .auto_grow(1, 1)
        });
        let help_sub = cx.subscribe(&help_input, |this, _input, event, cx| {
            if matches!(event, InputEvent::Change) {
                let q = this.help_input.read(cx).value().to_string();
                if this.help_query != q {
                    this.help_query = q;
                    cx.notify();
                }
            }
        });
        let browser_input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder(t(init_locale, "ph.browser_url"))
                .auto_grow(1, 1)
        });
        let browser_input_sub = cx.subscribe(&browser_input, |this, _input, event, cx| {
            match event {
                InputEvent::PressEnter { shift: false, .. } => this.browser_address_submit(cx),
                InputEvent::Change => {
                    this.browser_address_selected = -1;
                    cx.notify();
                }
                _ => {}
            }
        });
        let browser_device_width_in = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("393")
                .auto_grow(1, 1)
        });
        let browser_device_width_sub = cx.subscribe(&browser_device_width_in, |this, _input, event, cx| {
            if matches!(event, InputEvent::PressEnter { shift: false, .. }) {
                this.browser_device_commit_dimensions(cx);
            }
        });
        let browser_device_height_in = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("852")
                .auto_grow(1, 1)
        });
        let browser_device_height_sub = cx.subscribe(&browser_device_height_in, |this, _input, event, cx| {
            if matches!(event, InputEvent::PressEnter { shift: false, .. }) {
                this.browser_device_commit_dimensions(cx);
            }
        });
        let browser_rename_input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder(t(init_locale, "browser.tabMenu.automaticName"))
                .auto_grow(1, 1)
        });
        let browser_rename_sub = cx.subscribe(&browser_rename_input, |this, _input, event, cx| {
            if matches!(event, InputEvent::PressEnter { shift: false, .. }) {
                this.browser_commit_tab_rename(cx);
            }
        });
        let side_input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder(t(init_locale, "ph.sidechat"))
                .auto_grow(1, 4)
        });
        let side_input_sub = cx.subscribe(&side_input, |this, _input, event, cx| {
            match event {
                InputEvent::Change => cx.notify(),
                InputEvent::Focus => {
                    this.terminal_focused = false;
                    cx.notify();
                }
                _ => {}
            }
        });
        let goal_input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder(t(init_locale, "ph.goal"))
                .auto_grow(1, 3)
        });
        let goal_input_sub = cx.subscribe(&goal_input, |this, _input, event, cx| {
            if matches!(event, InputEvent::PressEnter { shift: false, .. }) {
                this.goal_add(cx);
            }
        });
        let compact_input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder(t(init_locale, "ph.compact"))
                .auto_grow(1, 2)
        });
        let compact_input_sub = cx.subscribe(&compact_input, |this, _input, event, cx| {
            if matches!(event, InputEvent::PressEnter { shift: false, .. }) {
                this.compact_now(cx, true);
            }
        });
        let provider_id_in = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("提供商 ID（如 my-provider）…")
                .auto_grow(1, 2)
        });
        let provider_id_sub = cx.subscribe(&provider_id_in, |_this, _input, event, _cx| {
            if matches!(event, InputEvent::Change) {}
        });
        let provider_name_in = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("显示名（可选）…")
                .auto_grow(1, 2)
        });
        let provider_name_sub = cx.subscribe(&provider_name_in, |_this, _input, event, _cx| {
            if matches!(event, InputEvent::Change) {}
        });
        let provider_type_in = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("类型（如 kimi / openai）…")
                .auto_grow(1, 2)
        });
        let provider_type_sub = cx.subscribe(&provider_type_in, |_this, _input, event, _cx| {
            if matches!(event, InputEvent::Change) {}
        });
        let provider_url_in = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("Base URL…")
                .auto_grow(1, 2)
        });
        let provider_url_sub = cx.subscribe(&provider_url_in, |_this, _input, event, _cx| {
            if matches!(event, InputEvent::Change) {}
        });
        let provider_key_in = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("API Key（可选）…")
                .auto_grow(1, 2)
        });
        let provider_key_sub = cx.subscribe(&provider_key_in, |_this, _input, event, _cx| {
            if matches!(event, InputEvent::Change) {}
        });
        let provider_models_in = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("模型列表（逗号分隔）…")
                .auto_grow(1, 2)
        });
        let provider_models_sub = cx.subscribe(&provider_models_in, |_this, _input, event, _cx| {
            if matches!(event, InputEvent::Change) {}
        });
        let provider_key_env_in = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("API Key 环境变量名（可选）…")
                .auto_grow(1, 2)
        });
        let provider_key_env_sub = cx.subscribe(&provider_key_env_in, |_this, _input, event, _cx| {
            if matches!(event, InputEvent::Change) {}
        });
        let provider_default_model_in = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("默认模型别名…")
                .auto_grow(1, 2)
        });
        let provider_default_model_sub = cx.subscribe(&provider_default_model_in, |_this, _input, event, _cx| {
            if matches!(event, InputEvent::Change) {}
        });
        let provider_headers_in = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("自定义请求头，每行 key=value（可选）…")
                .auto_grow(1, 2)
        });
        let provider_headers_sub = cx.subscribe(&provider_headers_in, |_this, _input, event, _cx| {
            if matches!(event, InputEvent::Change) {}
        });
        let provider_env_in = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("环境变量，每行 key=value（可选）…")
                .auto_grow(1, 2)
        });
        let provider_env_sub = cx.subscribe(&provider_env_in, |_this, _input, event, _cx| {
            if matches!(event, InputEvent::Change) {}
        });
        let provider_models_json_in = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("模型表 JSON 数组（高级，优先于逗号列表）…")
                .auto_grow(1, 2)
        });
        let provider_models_json_sub = cx.subscribe(&provider_models_json_in, |_this, _input, event, _cx| {
            if matches!(event, InputEvent::Change) {}
        });
        let provider_maxctx_in = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("默认最大上下文（如 128000）…")
                .auto_grow(1, 2)
        });
        let provider_maxctx_sub = cx.subscribe(&provider_maxctx_in, |_this, _input, event, _cx| {
            if matches!(event, InputEvent::Change) {}
        });
        let registry_url_in = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("模型注册表 URL（models.dev 目录）…")
                .auto_grow(1, 2)
        });
        let registry_url_sub = cx.subscribe(&registry_url_in, |_this, _input, event, _cx| {
            if matches!(event, InputEvent::Change) {}
        });
        let registry_key_in = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("注册表 API Key（可选）…")
                .auto_grow(1, 2)
        });
        let registry_key_sub = cx.subscribe(&registry_key_in, |_this, _input, event, _cx| {
            if matches!(event, InputEvent::Change) {}
        });
        let catalog_base_url_in = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("目录导入 Base URL…")
                .auto_grow(1, 2)
        });
        let catalog_base_url_sub = cx.subscribe(&catalog_base_url_in, |_this, _input, event, _cx| {
            if matches!(event, InputEvent::Change) {}
        });
        let catalog_search_in = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("搜索目录条目…")
                .auto_grow(1, 1)
        });
        let catalog_search_sub = cx.subscribe(&catalog_search_in, |this, _input, event, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
                let _ = this;
            }
        });
        let plugin_search_in = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("搜索插件…")
                .auto_grow(1, 1)
        });
        let plugin_search_sub = cx.subscribe(&plugin_search_in, |this, _input, event, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
                let _ = this;
            }
        });
        let browser_dl_query_in = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("搜索下载…")
                .auto_grow(1, 1)
        });
        let browser_dl_query_sub =
            cx.subscribe(&browser_dl_query_in, |this, _input, event, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                    let _ = this;
                }
            });
        let browser_hist_query_in = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("搜索历史…")
                .auto_grow(1, 1)
        });
        let browser_hist_query_sub =
            cx.subscribe(&browser_hist_query_in, |this, _input, event, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                    let _ = this;
                }
            });
        let browser_site_query_in = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("搜索站点…")
                .auto_grow(1, 1)
        });
        let browser_site_query_sub =
            cx.subscribe(&browser_site_query_in, |this, _input, event, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                    let _ = this;
                }
            });
        let browser_ua_preset_name_in = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("预设名称…")
                .auto_grow(1, 1)
        });
        let browser_ua_preset_name_sub =
            cx.subscribe(&browser_ua_preset_name_in, |_this, _input, event, _cx| {
                if matches!(event, InputEvent::Change) {}
            });
        let plugin_source_in = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("插件路径或 URL…")
                .auto_grow(1, 2)
        });
        let plugin_source_sub = cx.subscribe(&plugin_source_in, |_this, _input, event, _cx| {
            if matches!(event, InputEvent::Change) {}
        });
        let plugin_market_source_in = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("市场来源（URL 或文件路径，留空恢复默认）…")
                .auto_grow(1, 1)
        });
        let plugin_market_source_sub =
            cx.subscribe(&plugin_market_source_in, |_this, _input, event, _cx| {
                if matches!(event, InputEvent::Change) {}
            });
        let remote_alias_in = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("设备别名（点设备行重命名后填写）…")
                .auto_grow(1, 1)
        });
        let remote_alias_sub = cx.subscribe(&remote_alias_in, |_this, _input, event, _cx| {
            if matches!(event, InputEvent::Change) {}
        });
        let workspace_root_in = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("工作区根路径…")
                .auto_grow(1, 2)
        });
        let workspace_root_sub = cx.subscribe(&workspace_root_in, |_this, _input, event, _cx| {
            if matches!(event, InputEvent::Change) {}
        });
        let ws_adddir_in = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("要添加的额外目录路径…")
                .auto_grow(1, 1)
        });
        let ws_adddir_sub = cx.subscribe(&ws_adddir_in, |_this, _input, event, _cx| {
            if matches!(event, InputEvent::Change) {}
        });
        let config_json_in = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("配置 JSON（对象）…")
                .auto_grow(1, 2)
        });
        let config_json_sub = cx.subscribe(&config_json_in, |_this, _input, event, _cx| {
            if matches!(event, InputEvent::Change) {}
        });
        let cron_in = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("Cron 表达式，如 */30 * * * *")
                .auto_grow(1, 1)
        });
        let cron_in_sub = cx.subscribe(&cron_in, |_this, _input, event, _cx| {
            if matches!(event, InputEvent::Change) {}
        });
        let cron_prompt_in = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("定时提示词…")
                .auto_grow(1, 2)
        });
        let cron_prompt_sub = cx.subscribe(&cron_prompt_in, |this, _input, event, cx| {
            if matches!(event, InputEvent::PressEnter { shift: false, .. }) {
                this.cron_add(cx);
            }
        });
        let host_target_in = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("SSH 主机（如 user@host 或 host）…")
                .auto_grow(1, 1)
        });
        let host_target_sub = cx.subscribe(&host_target_in, |_this, _input, event, _cx| {
            if matches!(event, InputEvent::Change) {}
        });
        let host_name_in = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("主机名称（可选）…")
                .auto_grow(1, 1)
        });
        let host_name_sub = cx.subscribe(&host_name_in, |_this, _input, event, _cx| {
            if matches!(event, InputEvent::Change) {}
        });
        let host_identity_in = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("SSH 身份文件路径（可选）…")
                .auto_grow(1, 1)
        });
        let host_identity_sub = cx.subscribe(&host_identity_in, |_this, _input, event, _cx| {
            if matches!(event, InputEvent::Change) {}
        });
        let host_remote_bin_in = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("远端二进制路径（可选）…")
                .auto_grow(1, 1)
        });
        let host_remote_bin_sub = cx.subscribe(&host_remote_bin_in, |_this, _input, event, _cx| {
            if matches!(event, InputEvent::Change) {}
        });
        let mcp_name_in = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("MCP 服务器名称…")
                .auto_grow(1, 1)
        });
        let mcp_name_sub = cx.subscribe(&mcp_name_in, |_this, _input, event, _cx| {
            if matches!(event, InputEvent::Change) {}
        });
        let mcp_target_in = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("命令（如 npx -y server）或 URL…")
                .auto_grow(1, 2)
        });
        let mcp_target_sub = cx.subscribe(&mcp_target_in, |_this, _input, event, _cx| {
            if matches!(event, InputEvent::Change) {}
        });
        let feedback_in = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("反馈内容…")
                .auto_grow(2, 5)
        });
        let feedback_sub2 = cx.subscribe(&feedback_in, |_this, _input, event, _cx| {
            if matches!(event, InputEvent::Change) {}
        });
        let worktree_name_in = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder(t(init_locale, "wt.name_placeholder"))
                .auto_grow(1, 1)
        });
        let worktree_name_sub = cx.subscribe(&worktree_name_in, |_this, _input, event, _cx| {
            if matches!(event, InputEvent::Change) {}
        });
        let turn_hist_in = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("回合序号…")
                .auto_grow(1, 1)
        });
        let turn_hist_sub = cx.subscribe(&turn_hist_in, |this, _input, event, cx| {
            if matches!(event, InputEvent::PressEnter { shift: false, .. }) {
                this.turn_history_fetch(cx);
            }
        });
        let feedback_file_in = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("反馈附件本地文件路径…")
                .auto_grow(1, 1)
        });
        let feedback_file_sub = cx.subscribe(&feedback_file_in, |_this, _input, event, _cx| {
            if matches!(event, InputEvent::Change) {}
        });
        let undo_query_in = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder(t(init_locale, "undo.search"))
                .auto_grow(1, 1)
        });
        let undo_query_sub = cx.subscribe(&undo_query_in, |this, _input, event, cx| {
            match event {
                InputEvent::Change => {
                    let q = this.undo_query_in.read(cx).value().to_string();
                    if this.undo_query != q {
                        this.undo_query = q;
                        this.undo_cursor = 0;
                        cx.notify();
                    }
                }
                InputEvent::PressEnter { shift: false, .. } => {
                    if this.undo_selector_open {
                        let filtered = this.undo_filtered();
                        let sel = this
                            .undo_cursor
                            .min(filtered.len().saturating_sub(1));
                        if let Some(choice) = filtered.get(sel).cloned() {
                            this.undo_submit(choice, cx);
                        }
                    }
                }
                _ => {}
            }
        });
        let fb_detail_in = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder(t(init_locale, "fb.reason_other"))
                .auto_grow(1, 3)
        });
        let fb_detail_sub = cx.subscribe(&fb_detail_in, |_this, _input, event, _cx| {
            if matches!(event, InputEvent::Change) {}
        });
        let wt_base_in = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder(t(init_locale, "wt.base_placeholder"))
                .auto_grow(1, 1)
        });
        let wt_base_sub = cx.subscribe(&wt_base_in, |_this, _input, event, _cx| {
            if matches!(event, InputEvent::Change) {}
        });
        let wt_branch_in = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder(t(init_locale, "wt.branch_placeholder"))
                .auto_grow(1, 1)
        });
        let wt_branch_sub = cx.subscribe(&wt_branch_in, |_this, _input, event, _cx| {
            if matches!(event, InputEvent::Change) {}
        });
        let fonts_in = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("字体 JSON（可选）…")
                .auto_grow(1, 2)
        });
        let fonts_sub = cx.subscribe(&fonts_in, |_this, _input, event, _cx| {
            if matches!(event, InputEvent::Change) {}
        });
        let agent_default_model_in = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("默认模型别名…")
                .auto_grow(1, 1)
        });
        let agent_default_model_sub = cx.subscribe(&agent_default_model_in, |_this, _input, event, _cx| {
            if matches!(event, InputEvent::Change) {}
        });
        let secondary_model_in = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("辅助模型别名…")
                .auto_grow(1, 1)
        });
        let secondary_model_sub = cx.subscribe(&secondary_model_in, |_this, _input, event, _cx| {
            if matches!(event, InputEvent::Change) {}
        });
        let secondary_effort_in = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("辅助模型强度…")
                .auto_grow(1, 1)
        });
        let secondary_effort_sub = cx.subscribe(&secondary_effort_in, |_this, _input, event, _cx| {
            if matches!(event, InputEvent::Change) {}
        });
        let secondary_search_in = cx.new(|cx| {
            TextareaState::new(window, cx).placeholder(t(init_locale, "status.searchModels")).auto_grow(1, 1)
        });
        let secondary_search_sub = cx.subscribe(&secondary_search_in, |this, input, event, cx| {
            if matches!(event, InputEvent::Change) {
                let query = input.read(cx).value().to_string();
                if let Some(state) = this.secondary_settings.as_mut() {
                    state.active_key = state.filtered_groups(&query).iter()
                        .flat_map(|group| &group.options).next().map(|option| option.id.clone())
                        .unwrap_or_else(|| crate::packages::app_components::src::settings::SecondaryModelPicker::FOLLOW_ID.to_string());
                }
                cx.notify();
            }
        });
        let advisor_model_in = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("Advisor 模型别名…")
                .auto_grow(1, 1)
        });
        let advisor_model_sub = cx.subscribe(&advisor_model_in, |_this, _input, event, _cx| {
            if matches!(event, InputEvent::Change) {}
        });
        let advisor_effort_in = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("Advisor 思考强度…")
                .auto_grow(1, 1)
        });
        let advisor_effort_sub = cx.subscribe(&advisor_effort_in, |_this, _input, event, _cx| {
            if matches!(event, InputEvent::Change) {}
        });
        let browser_ua_in = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("自定义 User-Agent…")
                .auto_grow(1, 1)
        });
        let browser_ua_sub = cx.subscribe(&browser_ua_in, |_this, _input, event, _cx| {
            if matches!(event, InputEvent::Change) {}
        });
        let shortcut_search_in = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("搜索快捷键…")
                .auto_grow(1, 1)
        });
        let shortcut_search_sub = cx.subscribe(&shortcut_search_in, |this, _input, event, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
                let _ = this;
            }
        });
        let shortcut_edit_in = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("绑定，如 ctrl+shift+p…")
                .auto_grow(1, 1)
        });
        let shortcut_edit_sub = cx.subscribe(&shortcut_edit_in, |_this, _input, event, _cx| {
            if matches!(event, InputEvent::Change) {}
        });
        let ticket_answer_in = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("输入对工单的回答…")
                .auto_grow(1, 2)
        });
        let ticket_answer_sub = cx.subscribe(&ticket_answer_in, |_this, _input, event, _cx| {
            if matches!(event, InputEvent::Change) {}
        });
        let files_search_in = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("搜索文件或 grep 内容…")
                .auto_grow(1, 1)
        });
        let files_search_sub = cx.subscribe(&files_search_in, |this, _input, event, cx| {
            if matches!(event, InputEvent::PressEnter { shift: false, .. }) {
                let q = this.files_search_in.read(cx).value().trim().to_string();
                if q.is_empty() {
                    return;
                }
                if this.files_grep_mode {
                    if let Some(sid) = this.selected.clone() {
                        let _ = this.cmd_tx.send(UiCmd::FsGrep(sid, q));
                    }
                } else {
                    let root = this.session_workspace_root();
                    let _ = this.cmd_tx.send(UiCmd::FsSearch(root, q));
                }
                cx.notify();
            }
        });
        let files_mkdir_in = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("新目录相对路径…")
                .auto_grow(1, 1)
        });
        let files_mkdir_sub = cx.subscribe(&files_mkdir_in, |_this, _input, event, _cx| {
            if matches!(event, InputEvent::Change) {}
        });
        let agents_md_in = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("全局 AGENTS.md 内容…")
                .auto_grow(3, 10)
        });
        let agents_md_sub = cx.subscribe(&agents_md_in, |this, _input, event, _cx| {
            if matches!(event, InputEvent::Change) {
                this.agents_md_dirty = true;
            }
        });
        let archive_query_in = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("筛选已归档会话…")
                .auto_grow(1, 1)
        });
        let archive_query_sub = cx.subscribe(&archive_query_in, |this, _input, event, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
                let _ = this;
            }
        });
        let session_admin_workspace_query = cx.new(|cx| {
            TextareaState::new(window, cx).placeholder(t(init_locale, "admin.searchWorkspace")).auto_grow(1, 1)
        });
        let session_admin_workspace_query_sub = cx.subscribe(&session_admin_workspace_query, |_this, _input, event, cx| {
            if matches!(event, InputEvent::Change) { cx.notify(); }
        });
        let session_admin_from = cx.new(|cx| TextareaState::new(window, cx).placeholder("YYYY-MM-DD").auto_grow(1, 1));
        let session_admin_from_sub = cx.subscribe(&session_admin_from, |this, input, event, cx| {
            if matches!(event, InputEvent::Change) {
                let value = input.read(cx).value().trim().to_string();
                if this.session_admin_live.draft.updatedFrom != value {
                    this.session_admin_live.draft.updatedFrom = value;
                    this.session_admin_live.time_preset = String::new();
                }
                cx.notify();
            } else if matches!(event, InputEvent::PressEnter { shift: false, .. }) {
                this.session_admin_submit_on_enter(cx);
            }
        });
        let session_admin_to = cx.new(|cx| TextareaState::new(window, cx).placeholder("YYYY-MM-DD").auto_grow(1, 1));
        let session_admin_to_sub = cx.subscribe(&session_admin_to, |this, input, event, cx| {
            if matches!(event, InputEvent::Change) {
                let value = input.read(cx).value().trim().to_string();
                if this.session_admin_live.draft.updatedTo != value {
                    this.session_admin_live.draft.updatedTo = value;
                    this.session_admin_live.time_preset = String::new();
                }
                cx.notify();
            } else if matches!(event, InputEvent::PressEnter { shift: false, .. }) {
                this.session_admin_submit_on_enter(cx);
            }
        });
        let github_token_in = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("GitHub Token…")
                .auto_grow(1, 1)
        });
        let github_token_sub = cx.subscribe(&github_token_in, |_this, _input, event, _cx| {
            if matches!(event, InputEvent::Change) {}
        });
        let goal_edit_in = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("目标…")
                .auto_grow(1, 3)
        });
        let goal_edit_sub = cx.subscribe(&goal_edit_in, |_this, _input, event, _cx| {
            if matches!(event, InputEvent::Change) {}
        });
        let goal_opt_other_in = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder(t(init_locale, "question.otherPlaceholder"))
                .auto_grow(1, 3)
        });
        let goal_opt_other_sub = cx.subscribe(&goal_opt_other_in, |this, input, event, cx| {
            if matches!(event, InputEvent::Change) {
                let text = input.read(cx).value().to_string();
                let target_qid = this.goal_opt_active_other_qid.clone().or_else(|| {
                    this.goal_optimize
                        .question
                        .as_ref()
                        .and_then(|q| q.get("questions"))
                        .and_then(Value::as_array)
                        .and_then(|arr| {
                            arr.iter()
                                .find(|item| item.get("allowOther").and_then(Value::as_bool).unwrap_or(true))
                        })
                        .and_then(|item| item.get("id"))
                        .and_then(Value::as_str)
                        .map(str::to_string)
                });
                if let Some(qid) = target_qid {
                    this.goal_optimize.set_other_text(&qid, text);
                    cx.notify();
                }
            }
        });
        let goal_queue_objective_in = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder(t(init_locale, "ph.goal"))
                .auto_grow(4, 8)
        });
        let goal_queue_objective_sub =
            cx.subscribe(&goal_queue_objective_in, |this, _input, event, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            });
        let goal_queue_criterion_in = cx.new(|cx| TextareaState::new(window, cx).auto_grow(2, 6));
        let goal_queue_criterion_sub =
            cx.subscribe(&goal_queue_criterion_in, |this, _input, event, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            });
        let runtime_home_in = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("KIMI_CODE_HOME")
                .auto_grow(1, 1)
        });
        let runtime_home_sub = cx.subscribe(&runtime_home_in, |_this, _input, event, _cx| {
            if matches!(event, InputEvent::Change) {}
        });
        let runtime_oauth_in = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("https://oauth.example.com")
                .auto_grow(1, 1)
        });
        let runtime_oauth_sub = cx.subscribe(&runtime_oauth_in, |_this, _input, event, _cx| {
            if matches!(event, InputEvent::Change) {}
        });
        let runtime_base_in = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("https://api.example.com")
                .auto_grow(1, 1)
        });
        let runtime_base_sub = cx.subscribe(&runtime_base_in, |_this, _input, event, _cx| {
            if matches!(event, InputEvent::Change) {}
        });
        let runtime_relay_in = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("https://relay.example.com")
                .auto_grow(1, 1)
        });
        let runtime_relay_sub = cx.subscribe(&runtime_relay_in, |_this, _input, event, _cx| {
            if matches!(event, InputEvent::Change) {}
        });
        let optimizer_timeout_in = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("超时 ms (1000-120000)…")
                .auto_grow(1, 1)
        });
        let optimizer_timeout_sub = cx.subscribe(&optimizer_timeout_in, |_this, _input, event, _cx| {
            if matches!(event, InputEvent::Change) {}
        });
        let optimizer_effort_in = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("优化强度 off/low/medium/high…")
                .auto_grow(1, 1)
        });
        let optimizer_effort_sub = cx.subscribe(&optimizer_effort_in, |_this, _input, event, _cx| {
            if matches!(event, InputEvent::Change) {}
        });
        let hello_in = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("阶段（留空=下一步）…")
                .auto_grow(1, 1)
        });
        let hello_sub = cx.subscribe(&hello_in, |_this, _input, event, _cx| {
            if matches!(event, InputEvent::Change) {}
        });
        let space_name_in = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("空间名称…")
                .auto_grow(1, 1)
        });
        let space_name_sub = cx.subscribe(&space_name_in, |_this, _input, event, _cx| {
            if matches!(event, InputEvent::Change) {}
        });
        let space_goal_in = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("空间目标…")
                .auto_grow(1, 2)
        });
        let space_goal_sub = cx.subscribe(&space_goal_in, |_this, _input, event, _cx| {
            if matches!(event, InputEvent::Change) {}
        });
        let space_projects_in = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("项目路径（逗号分隔）…")
                .auto_grow(1, 2)
        });
        let space_projects_sub = cx.subscribe(&space_projects_in, |_this, _input, event, _cx| {
            if matches!(event, InputEvent::Change) {}
        });
        let space_context_in = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("空间上下文…")
                .auto_grow(2, 6)
        });
        let space_context_sub = cx.subscribe(&space_context_in, |_this, _input, event, _cx| {
            if matches!(event, InputEvent::Change) {}
        });
        // Build the webview here, not lazily in render: creating entities
        // while the window holds the App borrow panics in gpui-pre.
        let (browser_view, browser_error) =
            match build_browser_webview("tab-1", window, cx) {
                Ok(wv) => (Some(cx.new(|_| wv)), None),
                Err(e) => (None, Some(tr_fmt_named(initial_locale(), "浏览器初始化失败: {e}", &[("e", (e).to_string())]))),
            };
        let init_browser_view = browser_view.clone();
        let browser_url = String::new();
        let (pinned0, unread0, last_seen0, scheme0, locale0) = load_ui_state(&ui_state_snapshot);
        let dock_icon0 = ui_state_snapshot
            .get("dock_icon_choice")
            .and_then(Value::as_str)
            .filter(|v| *v == "light" || *v == "dark")
            .unwrap_or("light")
            .to_string();
        let electron_ui_snapshot = electron_ui_state_path()
            .and_then(|path| std::fs::read_to_string(path).ok())
            .and_then(|text| serde_json::from_str::<Value>(&text).ok())
            .unwrap_or_else(|| json!({}));
        let env_theme = match std::env::var("KIMI_DESKTOP_THEME") {
            Ok(v) if v.trim().eq_ignore_ascii_case("dark") => Some("dark".to_string()),
            Ok(v) if v.trim().eq_ignore_ascii_case("light") => Some("light".to_string()),
            _ => None,
        };
        let theme_scheme0 = if let Some(forced) = env_theme {
            forced
        } else if ["light", "dark", "system"].contains(&scheme0.as_str()) {
            scheme0.clone()
        } else {
            match electron_ui_snapshot.get("colorScheme").and_then(Value::as_str) {
                Some("light") => "light".to_string(),
                Some("dark") => "dark".to_string(),
                _ => "system".to_string(),
            }
        };
        let prefs0 = read_local_json_for_init();
        let preview_width0 = prefs0
            .get("previewWidth")
            .and_then(Value::as_f64)
            .filter(|v| *v > 0.0)
            .map(|v| v as f32)
            .unwrap_or(0.0);
        let term_panel_height0 = prefs0
            .get("kimi-web.terminal-panel-height")
            .and_then(Value::as_f64)
            .filter(|v| *v >= 120.0)
            .map(|v| v as f32)
            .unwrap_or(260.0);
        let notify_on0 = prefs0.get("notifyEnabled").and_then(Value::as_bool).unwrap_or(true);
        let running_steer0 = prefs0
            .get("runningSendMode")
            .and_then(Value::as_str)
            .map(|v| v != "queue")
            .unwrap_or(true);
        let running_tip_seen0 = prefs0.get("runningSendMode").is_some()
            || prefs0
                .get("runningSteerTipSeen")
                .and_then(Value::as_bool)
                .unwrap_or(false);
        let window_mode0 = prefs0
            .get("windowMode")
            .and_then(Value::as_str)
            .filter(|x| *x == "fullscreen" || *x == "windowed")
            .unwrap_or("windowed")
            .to_string();
        let prevent_sleep0_raw = match prefs0.get("preventSleep").and_then(Value::as_str) {
            Some(s) => s.to_string(),
            None => match electron_ui_snapshot.get("preventSystemSleep") {
                Some(Value::Bool(true)) => "prevent-app-suspension".to_string(),
                Some(v) => match v.as_str() {
                    Some(mode)
                        if ["allow-sleep", "prevent-app-suspension", "prevent-display-sleep"]
                            .contains(&mode) =>
                    {
                        mode.to_string()
                    }
                    _ => "allow-sleep".to_string(),
                },
                None => "allow-sleep".to_string(),
            },
        };
        let prevent_sleep0 = if [
            "allow-sleep",
            "prevent-app-suspension",
            "prevent-display-sleep",
        ]
        .contains(&prevent_sleep0_raw.as_str())
        {
            prevent_sleep0_raw
        } else {
            "allow-sleep".to_string()
        };
        apply_prevent_sleep(&prevent_sleep0);
        let remote_restore0 = match prefs0.get("remoteRestoreState").and_then(Value::as_bool) {
            Some(b) => b,
            None => {
                electron_ui_snapshot
                    .get("remoteControlRestoreEnabled")
                    .and_then(Value::as_bool)
                    == Some(true)
            }
        };
        let remote_was_enabled0 = ui_state_snapshot
            .get("remote_was_enabled")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let collapsed_groups0: std::collections::HashSet<String> = ui_state_snapshot.get("collapsed_groups").cloned().unwrap_or(Value::Null)
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|v| v.as_str().map(|x| x.to_string()))
                    .collect()
            })
            .unwrap_or_default();
        let expanded_groups0: std::collections::HashSet<String> = ui_state_snapshot.get("expanded_groups").cloned().unwrap_or(Value::Null)
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|v| v.as_str().map(|x| x.to_string()))
                    .collect()
            })
            .unwrap_or_default();
        let list_mode_flat0 = ui_state_snapshot.get("list_mode_flat").cloned().unwrap_or(Value::Null).as_bool().unwrap_or(false);
        let side_tab0 = match ui_state_snapshot.get("side_tab").cloned().unwrap_or(Value::Null).as_str() {
            Some("running") => SideTab::Running,
            Some("done") => SideTab::Done,
            Some("projects") => SideTab::Projects,
            _ => SideTab::Running,
        };
        let ui_locale0 = if locale0 == "en" || locale0 == "zh" {
            locale0.clone()
        } else if std::env::var("KIMI_LANG").map(|v| v.trim().to_lowercase().starts_with("zh")).unwrap_or(false)
            || std::env::var("LANG").map(|v| v.to_lowercase().contains("zh")).unwrap_or(false)
            || std::env::var("LANGUAGE").map(|v| v.to_lowercase().contains("zh")).unwrap_or(false)
        {
            "zh".to_string()
        } else {
            "en".to_string()
        };
        let shortcut_overrides0: std::collections::HashMap<String, Option<String>> =
            read_local_json("shortcut-overrides.json")
                .as_object()
                .map(|o| {
                    o.iter()
                        .map(|(k, v)| (k.clone(), v.as_str().map(|x| x.to_string())))
                        .collect()
                })
                .unwrap_or_default();
        let view_weak = cx.entity().downgrade();
        let tray_weak = cx.entity().downgrade();
        let instance_window = window.window_handle();
        let async_cx = cx.to_async();
        async_cx.spawn(async move |cx: &mut AsyncApp| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(80))
                    .await;
                let updated = view_weak.update(cx, |this, cx| {
                    this.drain(cx);
                });
                if updated.is_err() {
                    break;
                }
                if instance_window.update(cx, |_, window, cx| {
                    match crate::app::lifecycle::take_native_instance_focus() {
                        Ok(true) => {
                            window.activate_window();
                            cx.activate(true);
                        }
                        Ok(false) => {}
                        Err(error) => crate::diagnostics::log::warn(&error),
                    }
                }).is_err() {
                    break;
                }
            }
        })
        .detach();
        let tray_cx = cx.to_async();
        tray_cx
            .spawn(async move |cx: &mut AsyncApp| {
                loop {
                    cx.background_executor()
                        .timer(Duration::from_millis(400))
                        .await;
                    if tray_weak
                        .update(cx, |this, cx| {
                            this.tray_poll(cx);
                        })
                        .is_err()
                    {
                        break;
                    }
                }
            })
            .detach();
        let pr_preview_input = cx.new(|cx| TextareaState::new(window, cx)
            .placeholder(t(init_locale, "settings.prPreviewInputPlaceholder")).auto_grow(1, 1));
        let pr_preview_input_sub = cx.subscribe(&pr_preview_input, |this, input, event, cx| {
            match event {
                InputEvent::Change => {
                    let value = input.read(cx).value().to_string();
                    this.pr_preview_modal.set_pr_input(&value);
                    cx.notify();
                }
                InputEvent::PressEnter { shift: false, .. } => this.submit_native_pr_preview(cx),
                _ => {}
            }
        });
        let mut pr_preview_bridge = crate::apps::desktop::src::renderer::composables::usePrPreview::DesktopPrPreviewBridge::default();
        let pr_preview_initial_error = pr_preview_bridge.refresh_async().err();
        let link_card_label_in = cx.new(|cx| TextareaState::new(window, cx));
        let link_card_href_in = cx.new(|cx| TextareaState::new(window, cx));
        let _link_card_label_sub = cx.subscribe(&link_card_label_in, |_this, _, event, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        });
        let _link_card_href_sub = cx.subscribe(&link_card_href_in, |_this, _, event, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        });
        Desktop {
            cmd_tx,
            backend_process,
            msg_rx,
            input,
            _input_sub: input_sub,
            rename_input,
            _rename_sub: rename_sub,
            find_input,
            _find_sub: find_sub,
            feedback_input,
            _feedback_sub: feedback_sub,
            search_input,
            _search_sub: search_sub,
            help_input,
            _help_sub: help_sub,
            sessions: Vec::new(),
            selected: None,
            session_events: SessionEventStore::default(),
            session_event_selection: None,
            lines: Vec::new(),
            status: "启动后端…".into(),
            backend: String::new(),
            pending: None,
            scroll: ScrollHandle::default(),
            view: json!({ "turns": [], "hasMore": false }),
            loaded: false,
            side_tab: side_tab0,
            has_input_text: false,
            expanded: std::collections::HashSet::new(),
            sidebar_width: SIDEBAR_DEFAULT_W,
            sidebar_collapsed: false,
            viewport_w: 1280.0,
            show_mobile_switcher: false,
            show_mobile_settings: false,
            mobile_settings_view: "main".to_string(),
            mobile_switcher_flat: false,
            sheet_drag: None,
            sheet_drag_offset: 0.0,
            mobile_collapsed: std::collections::HashSet::new(),
            mobile_expanded_groups: std::collections::HashSet::new(),
            mobile_menu_for: None,
            mobile_ws_input,
            _mobile_ws_sub: mobile_ws_sub,
            dragging_sidebar: false,
            panel_open: fixture_enabled("KIMI_DESKTOP_FIXTURE_TERMINAL")
                || fixture_enabled("KIMI_DESKTOP_FIXTURE_FILES")
                || fixture_enabled("KIMI_DESKTOP_FIXTURE_BROWSER")
                || fixture_enabled("KIMI_DESKTOP_FIXTURE_CHANGES")
                || fixture_enabled("KIMI_DESKTOP_FIXTURE_CONTEXT")
                || fixture_enabled("KIMI_DESKTOP_FIXTURE_SETTINGS")
                || fixture_enabled("KIMI_DESKTOP_FIXTURE_SUPERAGENT"),
            panel_expanded: false,
            preview_width: preview_width0,
            dragging_panel: false,
            term_panel_height: term_panel_height0,
            dragging_terminal: false,
            terminal_resize_focus,
            fixture_open: fixture_enabled("KIMI_DESKTOP_FIXTURE_OPEN"),
            fixture_approval: fixture_enabled("KIMI_DESKTOP_FIXTURE_APPROVAL"),
            fixture_done: false,
            grow_cfg: (1, 10),
            is_running: false,
            starting: false,
            perm_mode: "manual".into(),
            perm_sticky: load_perm_sticky(&ui_state_snapshot),
            perm_sticky_at_ms: load_perm_sticky_at_ms(&ui_state_snapshot),
            perm_daemon_default: None,
            perm_daemon_default_at_ms: 0,
            perm_daemon_default_seen: false,
            perm_observed_daemon_default: load_perm_observed(&ui_state_snapshot),
            perm_run_started_at_ms: perm_now_ms(),
            perm_draft_pick: None,
            perm_draft_generation: 0,
            perm_explicit: std::collections::HashMap::new(),
            perm_explicit_seq: std::collections::HashMap::new(),
            perm_explicit_write_seq: 0,
            perm_sticky_seq: 0,
            perm_modes: load_perm_modes(&ui_state_snapshot),
            perm_settings_write_stamps: Vec::new(),
            perm_settings_write_seq: 0,
            perm_settings_write_pending: None,
            perm_teardown_gen: std::collections::HashMap::new(),
            perm_teardown_order: Vec::new(),
            perm_submit_prep_in_flight: std::collections::HashMap::new(),
            pinned: pinned0,
            ui_pref: UiPrefSync::bind(UI_PREF_EMBEDDED_SERVER_KEY.to_string()),
            ui_pref_loading: false,
            ui_pref_buffered: Vec::new(),
            ui_pref_patch_inflight: false,
            unread: unread0,
            last_seen: last_seen0,
            open_apps: Vec::new(),
            collapsed_groups: collapsed_groups0,
            expanded_groups: expanded_groups0,
            sessions_section_collapsed: ui_state_snapshot
                .get("sessions_section_collapsed")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            show_session_menu: false,
            renaming: false,
            dev_mode: fixture_enabled("KIMI_DESKTOP_DEV"),
            at_bottom: true,
            pill_new: false,
            find_open: false,
            find_query: String::new(),
            goal_text: None,
            goal_judge: None,
            cc_effort_descs: None,
            cc_model_switch: None,
            cc_cache_hint: None,
            cc_cache_at: None,
            cc_cache_fetching: false,
            cc_config_models: json!({}),
            cc_default_model: String::new(),
            cc_fetch_claimed: false,
            ms_pending: None,
            ch_state: None,
            ch_payload: None,
            ch_last_activity_ms: None,
            ch_activity_session: String::new(),
            ch_prompted_activity: None,
            ch_resume_checked: Vec::new(),
            ch_bypass_once: false,
            pending_after_compact: None,
            wl_pending: None,
            fu_pending: None,
            update_status: UpdateStatus::idle(),
            update_check_pending: false,
            update_check_message: None,
            update_dialog_open: false,
            update_install_confirm: false,
            update_auto_download: update_auto_download_enabled(),
            update_skipped_version: update_skipped_version(),
            update_notes_scroll: ScrollHandle::default(),
            todo_items: Vec::new(),
            ctx_tokens: 0,
            ctx_max: 0,
            ctx_from_usage: false,
            compacting: false,
            list_mode_flat: list_mode_flat0,
            show_view_menu: false,
            highlight_ws: None,
            pending_locate_ws: None,
            sessions_scroll: ScrollHandle::default(),
            search_open: false,
            search_query: String::new(),
            search_selected: 0,
            help_open: false,
            help_query: String::new(),
            help_reset_pending: false,
            find_pos: None,
            show_openin_menu: false,
            panel_page: if fixture_enabled("KIMI_DESKTOP_FIXTURE_SUPERAGENT")
                || fixture_enabled("KIMI_DESKTOP_FIXTURE_SETTINGS")
            {
                PanelPage::Settings
            } else if fixture_enabled("KIMI_DESKTOP_FIXTURE_CONTEXT") {
                PanelPage::Context
            } else if fixture_enabled("KIMI_DESKTOP_FIXTURE_CHANGES") {
                PanelPage::Changes
            } else if fixture_enabled("KIMI_DESKTOP_FIXTURE_BROWSER") {
                PanelPage::Browser
            } else if fixture_enabled("KIMI_DESKTOP_FIXTURE_FILES") {
                PanelPage::Files
            } else if fixture_enabled("KIMI_DESKTOP_FIXTURE_TERMINAL") {
                PanelPage::Terminal
            } else {
                PanelPage::Launcher
            },
            panel_tabs: Vec::new(),
            panel_active_tab: None,
            panel_file_payloads: std::collections::HashMap::new(),
            panel_agent_payloads: std::collections::HashMap::new(),
            panel_compaction_payloads: std::collections::HashMap::new(),
            panel_side_payloads: std::collections::HashMap::new(),
            panel_snapshots: std::collections::HashMap::new(),
            panel_tab_drop_ix: None,
            panel_ctx_menu: None,
            panel_add_open: false,
            files_root: None,
            files_root_owner: None,
            files_children: std::collections::HashMap::new(),
            files_expanded: std::collections::HashSet::new(),
            files_scroll: ScrollHandle::default(),
            preview_scroll: ScrollHandle::default(),
            preview_path: None,
            preview_kind: None,
            fixture_terminal: fixture_enabled("KIMI_DESKTOP_FIXTURE_TERMINAL"),
            fixture_files: fixture_enabled("KIMI_DESKTOP_FIXTURE_FILES"),
            fixture_browser: fixture_enabled("KIMI_DESKTOP_FIXTURE_BROWSER"),
            fixture_changes: fixture_enabled("KIMI_DESKTOP_FIXTURE_CHANGES"),
            fixture_context: fixture_enabled("KIMI_DESKTOP_FIXTURE_CONTEXT"),
            fixture_settings: fixture_enabled("KIMI_DESKTOP_FIXTURE_SETTINGS"),
            fixture_screenshot: fixture_enabled("KIMI_DESKTOP_FIXTURE_SCREENSHOT"),
            fixture_superagent: fixture_enabled("KIMI_DESKTOP_FIXTURE_SUPERAGENT"),
            fixture_echo_done: false,
            terminal_focused: false,
            term_tx,
            term_grid: None,
            term_dims_shared: Arc::new(std::sync::Mutex::new((0, 0))),
            term_master: None,
            term_writer: None,
            term_child: None,
            term_live: Arc::new(AtomicBool::new(false)),
            term_owner: None,
            term_dims: (0, 0),
            term_lines: Vec::new(),
            term_exited: None,
            term_tabs: vec![1],
            term_active_tab_id: 1,
            term_next_tab_id: 2,
            term_tab_store: std::collections::HashMap::new(),
            term_tab_shells: std::collections::HashMap::new(),
            term_tab_cwds: std::collections::HashMap::new(),
            term_tab_pids: std::collections::HashMap::new(),
            term_tab_ssh: std::collections::HashMap::new(),
            term_pid: None,
            term_close_pending: None,
            term_close_confirm: None,
            term_inspect_inflight: false,
            term_activity_last: None,
            term_buckets: std::collections::HashMap::new(),
            term_bucket_key: "__draft__".to_string(),
            term_bucket_clock: 0,
            dock_h: std::rc::Rc::new(std::cell::Cell::new(0.0)),
            queued_prompts: Vec::new(),
            approving: false,
            approval_minimized: false,
            approval_feedback_open: false,
            approval_expanded: false,
            approval_browser_details: false,
            approval_pending: String::new(),
            question_other,
            _question_other_sub: question_other_sub,
            question_step: 0,
            question_minimized: false,
            question_highlight: 0,
            question_answers: std::collections::HashMap::new(),
            question_iid: String::new(),
            question_other_qid: String::new(),
            question_other_texts: std::collections::HashMap::new(),
            question_other_pending: None,
            question_busy: String::new(),
            goal_queue_editing_id: None,
            goal_queue_objective_in,
            _goal_queue_objective_sub: goal_queue_objective_sub,
            goal_queue_criterion_in,
            _goal_queue_criterion_sub: goal_queue_criterion_sub,
            ws_home_openin_open: false,
            show_attach_menu: false,
            show_perm_menu: false,
            show_model_menu: false,
            titlebar_menu_open: None,
            models: Vec::new(),
            models_loaded: false,
            auth_signed_in: None,
            gate_dialog: None,
            onboarded: read_local_json("ui-state.json")
                .get("onboarded")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            onboarding_step: 0,
            quit_confirm_pending: false,
            quit_dont_ask: read_local_json_for_init()
                .get("quitDontAsk")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            pending_deep_link: deep_link_pending_slot()
                .lock()
                .ok()
                .and_then(|mut g| g.take()),
            pending_launch: launch_pending_slot()
                .lock()
                .ok()
                .and_then(|mut g| g.take())
                .filter(|(new_chat, workspace)| *new_chat || workspace.is_some()),
            native_launch_ready: false,
            pr_preview_modal: crate::apps::desktop::src::renderer::components::PrPreviewModal::PrPreviewModalState {
                error_message: pr_preview_initial_error,
                ..Default::default()
            },
            pr_preview_bridge,
            pr_preview_input,
            _pr_preview_input_sub: pr_preview_input_sub,
            auth_is_free: false,
            auth_nickname: String::new(),
            auth_level_name: String::new(),
            auth_avatar: String::new(),
            auth_workspace_name: String::new(),
            managed_workspaces: Vec::new(),
            managed_workspaces_loaded: false,
            managed_workspaces_loading: false,
            managed_workspaces_error: None,
            managed_switching_key: None,
            managed_recent_keys: managed_recent_keys_from_prefs(&prefs0),
            user_menu_ws_expanded: false,
            ws_menu_search,
            _ws_menu_search_sub: ws_menu_search_sub,
            ws_mobile_search,
            _ws_mobile_search_sub: ws_mobile_search_sub,
            show_user_menu: false,
            show_session_info: false,
            side_quote: None,
            terminal_dock_right: false,
            settings_search_in,
            model_search_in,
            _model_search_sub: model_search_sub,
            model_menu_state: ComposerModelMenuState::default(),
            model_menu_scroll: ScrollHandle::new(),
            model_recent_ids: composer_model_recent_ids(
                prefs0.get("recentModels")
                    .or_else(|| prefs0.get("kimi-web.recent-models"))
                    .unwrap_or(&Value::Null),
            ),
            _model_menu_sub: model_menu_sub,
            preview_search_in,
            _preview_search_sub: preview_search_sub,
            preview_match_ix: 0,
            context_search_in,
            _context_search_sub: context_search_sub,
            context_trace: Default::default(),
            _context_trace_sub: context_trace_sub,
            preview_goline_in,
            _preview_goline_sub: preview_goline_sub,
            removed_queue_backup: None,
            queue_action_seq: 0,
            queue_action_pending: None,
            queue_editor: None,
            activity_follow: true,
            recent_models: Vec::new(),
            peek_quote: None,
            peek_replies: Vec::new(),
            peek_input,
            _peek_input_sub: peek_input_sub,
            browser_vp_width: None,
            browser_vp_dragging: false,
            browser_vp_drag_origin: None,
            user_menu_submenu: false,
            user_menu_usage: Default::default(),
            _settings_search_sub: settings_search_sub,
            composer_expanded: false,
            clear_input_pending: false,
            loading_older: false,
            older_anchor: None,
            transcript_line_child: Vec::new(),
            transcript: Default::default(),
            transcript_selection: Default::default(),
            transcript_selection_focus: cx.focus_handle(),
            transcript_comment_input,
            _transcript_comment_sub: transcript_comment_sub,
            transcript_fold_hidden: std::collections::HashSet::new(),
            transcript_pending_scroll: None,
            browser_input,
            _browser_input_sub: browser_input_sub,
            browser_device_width_in,
            _browser_device_width_sub: browser_device_width_sub,
            browser_device_height_in,
            _browser_device_height_sub: browser_device_height_sub,
            browser_device_background: "auto".to_string(),
            browser_device_last_responsive_width: 393,
            browser_device_last_responsive_height: 852,
            browser_device_last_responsive_orientation: "portrait".to_string(),
            browser_host_bounds: (900.0, 700.0),
            browser_address_selected: -1,
            browser_input_pending_value: None,
            browser_device_dims_pending: None,
            browser_downloads_seen: false,
            browser_site_error: String::new(),
            browser_site_clear_pending_origin: None,
            browser_site_clear_origin: None,
            browser_rename_input,
            _browser_rename_sub: browser_rename_sub,
            browser_ctx_menu: None,
            browser_rename_for: None,
            _browser_native_lifecycle: NativeBrowserLifecycle,
            browser_tabs: vec![BrowserTabState {
                view: init_browser_view,
                url: String::new(),
                id: "tab-1".to_string(),
                generation: 0,
                title_cache: String::new(),
                custom_title: String::new(),
                favicon: None,
                loading: false,
                muted: false,
                zoom_factor: 1.0,
                device: None,
                emulate_focus: false,
                controlled: None,
            }],
            browser_active_tab: 0,
            browser_next_tab_seq: 2,
            bridge_req_rx,
            bridge_eval_tx,
            bridge_eval_rx,
            browser_overlay_rx,
            browser_control: BrowserControlRuntime::default(),
            announcement: DesktopAnnouncementController::new(),
            announcement_evaluated: false,
            announcement_fetch_pending: false,
            announcement_muted: true,
            link_card_entry_id: None,
            link_card_hidden_id: None,
            link_card_mode: LinkCardMode::View,
            link_card_label_in,
            link_card_href_in,
            _link_card_label_sub,
            _link_card_href_sub,
            browser_overlay_handle: None,
            browser_overlay_main_handle: None,
            browser_overlay_was_active: false,
            browser_overlay_main_rect: None,
            browser_find_input,
            _browser_find_sub: browser_find_sub,
            browser_find_open: false,
            browser_find_focus_pending: false,
            browser_clear_pending: false,
            browser_dialogs: Vec::new(),
            browser_annotation_picking: None,
            browser_annotation_queue: Vec::new(),
            browser_annotation_pending: None,
            browser_annotation_edit_pending: None,
            browser_captures: Vec::new(),
            browser_references: Vec::new(),
            browser_capture_uploads: std::collections::HashMap::new(),
            browser_annotation_marked: Vec::new(),
            browser_annotation_draft_base: None,
            browser_annotation_discard_pending: None,
            bridge_seq: 0,
            bridge_pending: Vec::new(),
            input_undo_stack: Vec::new(),
            input_redo_stack: Vec::new(),
            input_last_value: String::new(),
            composer_editor: crate::packages::app_composer::src::runtime::createEditor::DesktopComposerEditor::empty(1),
            composer_editor_scope: String::new(),
            composer_editor_input: String::new(),
            bridge_visual_snaps: std::collections::HashMap::new(),
            bridge_win_origin: (0.0, 0.0, 1.0),
            bridge_controlled_tab: None,
            bridge_controlled_session: None,
            bridge_elem_refs: std::collections::HashMap::new(),
            bridge_elem_cache: std::collections::HashMap::new(),
            bridge_text_cache: std::collections::HashMap::new(),
            browser_view,
            browser_url,
            browser_error,
            changes: Vec::new(),
            changes_root: String::new(),
            changes_loading: false,
            changes_error: None,
            change_diff_path: String::new(),
            change_diff_text: String::new(),
            change_diff_loading: false,
            diff_wrap: false,
            preview_wrap: false,
            preview_image_fit: true,
            sidebar_multi: false,
            sidebar_selected: std::collections::HashSet::new(),
            sidebar_delete_pending: Vec::new(),
            context_page: 0,
            changes_tree_mode: false,
            changes_collapsed_dirs: std::collections::HashSet::new(),
            changes_scroll: ScrollHandle::default(),
            change_diff_scroll: ScrollHandle::default(),
            pending_attachments: Vec::new(),
            uploads_in_flight: 0,
            attachment_scope_key: String::new(),
            attachment_generation: 0,
            screenshot_upload_origin: None,
            dock_panel: None,
            tasks_by_session: std::collections::HashMap::new(),
            task_outputs: std::collections::HashMap::new(),
            pending_task_cancellations: std::collections::HashSet::new(),
            pending_task_detachments: std::collections::HashSet::new(),
            dock_task_open: None,
            agent_panel_watched: None,
            goal_status: None,
            goal_criterion: None,
            goal_optimize: crate::packages::app_components::src::chat::dock::GoalOptimizeDialog::GoalOptimizeState::default(),
            goal_active_since: None,
            goal_editing: false,
            dock_goal_confirm: false,
            dock_scroll: ScrollHandle::default(),
            goal_edit_in,
            _goal_edit_sub: goal_edit_sub,
            goal_opt_other_in,
            _goal_opt_other_sub: goal_opt_other_sub,
            goal_opt_active_other_qid: None,
            last_prompt_id: None,
            last_prompt_session: None,
            input_refill_pending: None,
            side_agent: None,
            side_session: None,
            side_opening_for: None,
            side_last_failed_text: String::new(),
            side_running: false,
            side_sending: false,
            side_inflight_attachments: Vec::new(),
            side_inflight_skills: Vec::new(),
            side_user_closed: None,
            side_lines_cache: Vec::new(),
            side_lines_key: 0,
            agent_lines_cache: Vec::new(),
            agent_lines_key: (String::new(), 0),
            side_close_pending: false,
            side_snapshots: std::collections::HashMap::new(),
            side_chat_drafts: std::collections::HashMap::new(),
            side_esc_armed_until: None,
            side_active_ix: 0,
            side_view: json!({ "turns": [], "hasMore": false }),
            side_loaded: false,
            side_error: None,
            side_clear_pending: false,
            side_input,
            _side_input_sub: side_input_sub,
            side_scroll: ScrollHandle::default(),
            agents: vec!["main".to_string()],
            agent_views: std::collections::HashMap::new(),
            agent_loaded: std::collections::HashSet::new(),
            view_agent: "main".to_string(),
            context_session: None,
            context_loading: false,
            context_error: None,
            context_summary: None,
            context_items: Vec::new(),
            context_tools: Vec::new(),
            context_total: 0,
            context_has_more: false,
            context_loading_more: false,
            context_auto_dirty: false,
            context_filter_roles: Vec::new(),
            context_tools_open: false,
            goals: Vec::new(),
            goal_input,
            _goal_input_sub: goal_input_sub,
            goal_clear_pending: false,
            goal_draft_backup: None,
            goal_completed_pending: false,
            goal_promotion_requested: false,
            goal_promoting_id: None,
            goal_promote_confirm_id: None,
            compact_sent_at: None,
            compact_input,
            _compact_input_sub: compact_input_sub,
            context_scroll: ScrollHandle::default(),
            settings_section: if fixture_enabled("KIMI_DESKTOP_FIXTURE_SUPERAGENT") {
                "superagent".to_string()
            } else if fixture_enabled("KIMI_DESKTOP_FIXTURE_SETTINGS") {
                "general".to_string()
            } else {
                "account".to_string()
            },
            settings_data: std::collections::HashMap::new(),
            settings_loading: false,
            settings_fetch_failed: Vec::new(),
            settings_btn_counter: std::cell::Cell::new(0),
            settings_error: None,
            settings_scroll: ScrollHandle::default(),
            provider_id_in,
            _provider_id_sub: provider_id_sub,
            provider_name_in,
            _provider_name_sub: provider_name_sub,
            provider_type_in,
            _provider_type_sub: provider_type_sub,
            provider_url_in,
            _provider_url_sub: provider_url_sub,
            provider_key_in,
            _provider_key_sub: provider_key_sub,
            provider_models_in,
            provider_models_gen: 0,
            _provider_models_sub: provider_models_sub,
            provider_key_env_in,
            _provider_key_env_sub: provider_key_env_sub,
            provider_default_model_in,
            _provider_default_model_sub: provider_default_model_sub,
            provider_headers_in,
            _provider_headers_sub: provider_headers_sub,
            provider_env_in,
            _provider_env_sub: provider_env_sub,
            provider_models_json_in,
            _provider_models_json_sub: provider_models_json_sub,
            provider_maxctx_in,
            _provider_maxctx_sub: provider_maxctx_sub,
            registry_url_in,
            _registry_url_sub: registry_url_sub,
            registry_key_in,
            _registry_key_sub: registry_key_sub,
            catalog_base_url_in,
            _catalog_base_url_sub: catalog_base_url_sub,
            catalog_search_in,
            _catalog_search_sub: catalog_search_sub,
            plugin_search_in,
            _plugin_search_sub: plugin_search_sub,
            browser_dl_query_in,
            _browser_dl_query_sub: browser_dl_query_sub,
            browser_hist_query_in,
            _browser_hist_query_sub: browser_hist_query_sub,
            browser_site_query_in,
            _browser_site_query_sub: browser_site_query_sub,
            browser_ua_preset_name_in,
            _browser_ua_preset_name_sub: browser_ua_preset_name_sub,
            browser_site_selected: None,
            browser_site_clear_confirm: false,
            provider_delete_confirm: None,
            host_delete_confirm: None,
            host_editing: None,
            host_edit_enabled: true,
            host_test_failed: false,
            host_testing: false,
            host_test_failure: String::new(),
            host_test_reason: String::new(),
            host_test_hint: String::new(),
            host_test_detail: String::new(),
            host_test_copied: false,
            host_detail_copied: false,
            host_save_pending: false,
            host_display_names: Vec::new(),
            wt_batch_mode: false,
            wt_selected: Vec::new(),
            wt_collapsed: Vec::new(),
            wt_confirm_paths: Vec::new(),
            wt_m_inspect: None,
            wt_m_delete_branch: false,
            wt_failed: Vec::new(),
            host_identity_in,
            _host_identity_sub: host_identity_sub,
            host_remote_bin_in,
            _host_remote_bin_sub: host_remote_bin_sub,
            mcp_editing: None,
            mcp_transport: "stdio".to_string(),
            catalog_import_for: None,
            provider_detail_for: None,
            provider_extra_prefill: Vec::new(),
            plugin_source_in,
            remote_alias_in,
            _remote_alias_sub: remote_alias_sub,
            remote_rename_target: None,
            ticket_answer_in,
            _ticket_answer_sub: ticket_answer_sub,
            _plugin_source_sub: plugin_source_sub,
            plugin_market_source_in,
            _plugin_market_source_sub: plugin_market_source_sub,
            plugin_market_source: None,
            plugin_custom_install_pending: false,
            plugin_slash_toggle_pending: None,
            logout_slash_pending: false,
            plugin_authorize_pending: None,
            plugin_remove_pending: None,
            plugin_trust_pending: None,
            plugin_custom_trust_pending: false,
            plugin_webbridge_guide_dismissed: false,
            workspace_root_in,
            _workspace_root_sub: workspace_root_sub,
            config_json_in,
            _config_json_sub: config_json_sub,
            config_prefill_pending: None,
            session_warnings: Vec::new(),
            warning_notices: Vec::new(),
            shown_session_warning_keys: std::collections::HashMap::new(),
            config_warning_keys: std::collections::HashSet::new(),
            operations: Vec::new(),
            operations_session: None,
            prediction: None,
            prediction_for: None,
            prompt_optimize: Default::default(),
            input_history: Vec::new(),
            input_history_idx: None,
            input_history_draft: None,
            input_history_recall: false,
            esc_armed_until: None,
            cron_tasks: Vec::new(),
            cron_session: None,
            cron_in,
            _cron_in_sub: cron_in_sub,
            cron_prompt_in,
            _cron_prompt_sub: cron_prompt_sub,
            cron_clear_pending: false,
            cron_draft_backup: None,
            slash_open: false,
            slash_selected: 0,
            slash_query_prev: String::new(),
            mention_selected: 0,
            mention_dismissed: None,
            mention_dismissed_start: None,
            slash_dismissed_start: None,
            goal_armed: false,
            logout_pending: false,
            mode_confirm: None,
            workspace_trust: WorkspaceTrustState::default(),
            trust_gate_open: false,
            slash_keep_draft: false,
            preview_memory: std::collections::HashMap::new(),
            thinking_started_at: None,
            undo_selector_open: false,
            undo_query: String::new(),
            undo_cursor: 0,
            undo_query_in,
            _undo_query_sub: undo_query_sub,
            fb_popover: None,
            fb_reasons: Vec::new(),
            fb_include_session: false,
            fb_detail_in,
            _fb_detail_sub: fb_detail_sub,
            login_flow: None,
            login_flow_started: None,
            login_copied: false,
            login_region_support: None,
            login_region_probe_started: false,
            login_active_region: None,
            login_auto_blocked: false,
            login_poll_failures: 0,
            login_poll_inflight: false,
            login_poll_error: false,
            login_start_inflight: false,
            login_start_with_region: false,
            login_start_cancelled: false,
            login_next_poll_at: None,
            login_last_tick: -1,
            login_success_deadline: None,
            membership_revoked_open: false,
            wt_listing_meta: None,
            wt_base_in,
            _wt_base_sub: wt_base_sub,
            wt_branch_in,
            _wt_branch_sub: wt_branch_sub,
            wt_pending_removal: None,
            wt_discard_all: false,
            wt_force: false,
            lock_blocked: false,
            occupied_pending: None,
            occupied_backup: None,
            spec_data: None,
            env_data: None,
            children: Vec::new(),
            import_candidates: Vec::new(),
            worktrees_ws: None,
            worktrees: Vec::new(),
            worktree_name_in,
            _worktree_name_sub: worktree_name_sub,
            turn_changes: Vec::new(),
            turn_changes_unrecorded: false,
            turn_files: std::collections::HashMap::new(),
            turn_files_requested: std::collections::HashSet::new(),
            turn_files_session: None,
            toc_open: false,
            toc_active_line: None,
            toc_hover_ix: None,
            toc_scroll: ScrollHandle::default(),
            turn_hist_in,
            _turn_hist_sub: turn_hist_sub,
            turn_hist_number: 0,
            workspace_root_pending: None,
            media_cache: std::collections::HashMap::new(),
            media_fetching: std::collections::HashSet::new(),
            media_failed: std::collections::HashSet::new(),
            media_viewer: None,
            media_ctx_menu: None,
            root_window: Some(window.window_handle()),
            root_focus,
            _root_focus_in_sub,
            _root_blur_sub,
            window_focused: true,
            swarm_on: false,
            wt_env_worktree: false,
            wt_branches_root: String::new(),
            wt_branches: None,
            wt_branch_pick: None,
            wt_include_local: false,
            wt_use_remote: false,
            wt_block_open: true,
            wt_block_key: String::new(),
            wt_card_busy: None,
            wt_card_output_open: false,
            wt_card_key: String::new(),
            wt_delete_branch: false,
            wt_inspect: None,
            wt_inspect_path: String::new(),
            tower_on: false,
            screenshot_active: false,
            screenshot_drag: None,
            shot_frame_pending: false,
            shot_frame: None,
            shot_frame_scale: 1.0,
            shot_phase_edit: false,
            shot_sel: None,
            shot_pointer: None,
            shot_candidates: Vec::new(),
            shot_drag_candidate: None,
            shot_origin: (0, 0),
            shot_tool: ShotTool::Select,
            shot_line_arrow: true,
            shot_shape_ellipse: false,
            shot_selected: None,
            shot_style: ShotStyle::default(),
            shot_annotations: Vec::new(),
            shot_history: vec![Vec::new()],
            shot_history_ix: 0,
            shot_next_id: 1,
            shot_drawing: None,
            shot_dragging_ann: None,
            shot_moving_sel: None,
            shot_resizing_sel: None,
            shot_space: false,
            shot_busy: false,
            shot_message: String::new(),
            shot_armed: None,
            shot_reselect_armed: false,
            shot_loupe_hex: true,
            shot_loupe_shift_armed: false,
            shot_loupe_copied: false,
            shot_loupe_pinned: false,
            shot_loupe_pos: (0.0, 0.0),
            shot_preview_rev: 0,
            shot_wheel_acc: 0.0,
            shot_wheel_last: std::time::Instant::now(),
            shot_comment_in,
            shot_text_in,
            shot_text_editing: None,
            shot_text_pos: (0.0, 0.0),
            shot_manipulating: false,
            shot_alt_down: false,
            shot_shift_down: false,
            shot_viewport: (0.0, 0.0),
            super_snapshot: None,
            super_attentions: Vec::new(),
            super_events_started: false,
            rating: None,
            rating_gen: 0,
            hello_data: None,
            tower_data: None,
            hello_in,
            _hello_sub: hello_sub,
            space_name_in,
            _space_name_sub: space_name_sub,
            space_goal_in,
            _space_goal_sub: space_goal_sub,
            space_projects_in,
            _space_projects_sub: space_projects_sub,
            space_context_in,
            _space_context_sub: space_context_sub,
            space_editing: None,
            space_context_revision: String::new(),
            super_ticket_detail: None,
            super_evals: None,
            super_eval_decision: "all".to_string(),
            super_unavailable: false,
            super_seen_attention: std::collections::HashSet::new(),
            ws_skills_ws: None,
            ws_skills: Vec::new(),
            ws_config_dirs: Vec::new(),
            ws_adddir_in,
            ws_menu_for: None,
            shortcut_overrides: shortcut_overrides0,
            _ws_adddir_sub: ws_adddir_sub,
            host_fill_pending: None,
            pending_skills: Vec::new(),
            pending_inline_pills: Vec::new(),
            input_paste_rewrite_pending: None,
            pasted_rewrite_guard: false,
            input_drafts: std::collections::HashMap::new(),
            draft_scope_seen: String::new(),
            pending_delete_id: None,
            move_for: None,
            last_feedback_id: None,
            feedback_include_session: false,
            feedback_category: "bug".to_string(),
            native_feedback: NativeFeedbackState::default(),
            active_prediction_id: None,
            active_prediction_session: None,
            prediction_accept_pending: false,
            context_detail: None,
            context_detail_id: String::new(),
            context_detail_source: false,
            context_json_open: std::collections::HashMap::new(),
            context_json_expand: std::collections::HashSet::new(),
            context_last_nav: None,
            context_nav_pending: None,
            session_mcp: Vec::new(),
            session_mcp_detail: None,
            feedback_file_in,
            _feedback_file_sub: feedback_file_sub,
            fonts_in,
            _fonts_sub: fonts_sub,
            agent_default_model_in,
            _agent_default_model_sub: agent_default_model_sub,
            secondary_model_in,
            _secondary_model_sub: secondary_model_sub,
            secondary_effort_in,
            _secondary_effort_sub: secondary_effort_sub,
            secondary_settings: None,
            secondary_search_in,
            _secondary_search_sub: secondary_search_sub,
            advisor_model_in,
            _advisor_model_sub: advisor_model_sub,
            advisor_effort_in,
            _advisor_effort_sub: advisor_effort_sub,
            secondary_clear_pending: false,
            browser_ua_in,
            _browser_ua_sub: browser_ua_sub,
            browser_ua_mode: "default".to_string(),
            browser_section: "settings".to_string(),
            shortcut_search_in,
            _shortcut_search_sub: shortcut_search_sub,
            shortcut_edit_in,
            _shortcut_edit_sub: shortcut_edit_sub,
            shortcut_edit_for: None,
            shortcut_recording: false,
            agent_prefill_pending: Vec::new(),
            files_search_hits: Vec::new(),
            files_grep_hits: Vec::new(),
            files_grep_mode: false,
            files_search_in,
            _files_search_sub: files_search_sub,
            files_mkdir_in,
            _files_mkdir_sub: files_mkdir_sub,
            files_mkdir_open: false,
            files_show_hidden: false,
            git_branch: String::new(),
            git_ahead: 0,
            git_behind: 0,
            git_additions: 0,
            git_deletions: 0,
            git_pr_label: String::new(),
            git_pr_url: String::new(),
            turn_diff: None,
            turn_diff_start: String::new(),
            turn_diff_rows: Vec::new(),
            turn_diff_ready: false,
            turn_diff_path: String::new(),
            turn_diff_end: String::new(),
            agent_panel_id: None,
            agent_prompt_expanded_for: None,
            bash_copied_for: None,
            compaction_panel: None,
            preview_text: String::new(),
            preview_truncated: None,
            fs_browse: None,
            fs_home_recent: Vec::new(),
            agents_md_text: None,
            agents_md_dirty: false,
            tool_draft_enabled: None,
            tool_draft_disabled: None,
            tool_draft_seed: String::new(),
            tool_draft_dirty: false,
            tool_draft_enabled_undefined: false,
            tool_draft_discard_pending: false,
            agents_md_etag: String::new(),
            agents_md_line_ending: "\n".to_string(),
            agents_md_discard_pending: false,
            agents_md_in,
            _agents_md_sub: agents_md_sub,
            notify_enabled: notify_on0,
            running_send_steer: running_steer0,
            running_tip_seen: running_tip_seen0,
            running_tip_visible: false,
            window_mode_pref: window_mode0,
            window_mode_applied: None,
            prevent_sleep_mode: prevent_sleep0.clone(),
            host_tested_for: None,
            remote_conflict: None,
            remote_restore_pref: remote_restore0,
            last_remote_enabled: remote_was_enabled0,
            fonts_target: None,
            version_clicks: 0,
            version_last_click: std::time::Instant::now(),
            runtime_env_open: false,
            plugin_detail_entry: None,
            plugin_updates: Vec::new(),
            plugin_updates_busy: false,
            plugin_info: None,
            plugin_info_busy: None,
            archive_query_in,
            _archive_query_sub: archive_query_sub,
            archive_ws_filter: "all".to_string(),
            archive_sort: "archived-desc".to_string(),
            archive_delete_confirm: None,
            session_admin_status: "all".to_string(),
            session_admin_selected: Vec::new(),
            session_admin_confirm: None,
            session_admin_receipt: None,
            session_admin_live: Default::default(),
            session_admin_workspace_query,
            _session_admin_workspace_query_sub: session_admin_workspace_query_sub,
            session_admin_from,
            _session_admin_from_sub: session_admin_from_sub,
            session_admin_to,
            _session_admin_to_sub: session_admin_to_sub,
            github_token_in,
            _github_token_sub: github_token_sub,
            runtime_home_in,
            _runtime_home_sub: runtime_home_sub,
            runtime_oauth_in,
            _runtime_oauth_sub: runtime_oauth_sub,
            runtime_base_in,
            _runtime_base_sub: runtime_base_sub,
            runtime_relay_in,
            _runtime_relay_sub: runtime_relay_sub,
            runtime_env_invalid: None,
            optimizer_timeout_in,
            _optimizer_timeout_sub: optimizer_timeout_sub,
            optimizer_effort_in,
            _optimizer_effort_sub: optimizer_effort_sub,
            lab_beta_confirm: false,
            theme_scheme: theme_scheme0,
            client_locale: Arc::new(std::sync::RwLock::new(ui_locale0.clone())),
            ui_locale: ui_locale0,
            client_api: None,
            client_root: Default::default(),
            pipeline_input_generation: 0,
            dock_icon_choice: dock_icon0,
            pending_compact: None,
            local_queue_by_session: std::collections::HashMap::new(),
            local_queue_counter: 0,
            local_queue_flush_in_flight: None,
            local_queue_retry_at: None,
            auto_compacted_at: None,
            last_compaction_key: None,
            side_pending_text: None,
            spec_on: false,
            hello_on: false,
            meta_show_version: false,
            tower_status_pending: false,
            meta_info: None,
            plugin_commands: Vec::new(),
            composer_skills: Vec::new(),
            mention_query: None,
            mention_results: Vec::new(),
            mention_gen: 0,
            mention_for: String::new(),
            provider_editing: None,
            provider_edit_had_key: false,
            provider_edit_had_headers: false,
            provider_edit_had_env: false,
            provider_edit_had_default: false,
            provider_prefill_pending: None,
            provider_clear_pending: false,
            host_target_in,
            _host_target_sub: host_target_sub,
            host_name_in,
            _host_name_sub: host_name_sub,
            mcp_name_in,
            _mcp_name_sub: mcp_name_sub,
            mcp_target_in,
            _mcp_target_sub: mcp_target_sub,
            feedback_in,
            _feedback_sub2: feedback_sub2,
            mcp_flow_id: None,
            plugin_preview: None,
        }
    }

    pub fn attachment_origin(&self) -> AttachmentOrigin {
        let side = self.panel_open && self.panel_page == PanelPage::SideChat;
        let session_id = if side { self.side_session.clone() } else { self.selected.clone() };
        let row = session_id.as_ref().and_then(|id| self.sessions.iter().find(|row| &row.id == id));
        AttachmentOrigin {
            session_id,
            workspace_root: row.map(|row| if row.workspace_root.is_empty() { row.cwd.clone() } else { row.workspace_root.clone() }).unwrap_or_else(workspace_root),
            host_id: row.map(|row| row.host_id.clone()).filter(|host| !host.is_empty()),
            channel: if side { format!("side:{}", self.side_agent.as_deref().unwrap_or_default()) } else { format!("main:{}", self.view_agent) },
            generation: self.attachment_generation,
        }
    }

    pub fn upload_origin(&mut self) -> AttachmentOrigin {
        let key = self.attachment_origin().scope_key();
        if key != self.attachment_scope_key {
            if !self.attachment_scope_key.is_empty() {
                self.pending_attachments.retain(|file| file.origin.scope_key() == key);
                self.browser_capture_uploads.clear();
            }
            self.attachment_generation = self.attachment_generation.wrapping_add(1);
            self.attachment_scope_key = key;
            self.uploads_in_flight = 0;
        }
        self.attachment_origin()
    }

    pub fn enqueue_attachment_upload(&mut self, path: String) {
        let origin = self.upload_origin();
        if self.cmd_tx.send(UiCmd::UploadFile(path, origin)).is_ok() {
            self.uploads_in_flight += 1;
        }
    }

    pub fn attachment_uploads_ready(&mut self, cx: &mut Context<Self>) -> bool {
        self.upload_origin();
        if self.uploads_in_flight == 0 { return true; }
        self.status = t(self.locale(), "composer.uploading").to_string();
        cx.notify();
        false
    }

    pub fn session_workspace_root(&self) -> String {
        if let Some(id) = &self.selected {
            if let Some(row) = self.sessions.iter().find(|s| &s.id == id) {
                if row.wt_is_worktree() {
                    let path = row.wt_path();
                    if !path.is_empty() {
                        return path;
                    }
                }
                if !row.workspace_root.is_empty() {
                    return row.workspace_root.clone();
                }
                if !row.cwd.is_empty() {
                    return row.cwd.clone();
                }
            }
        }
        workspace_root()
    }

    pub fn start_pending_compact(
        &mut self,
        kind: &str,
        sid: &str,
        from_model: &str,
        to_model: &str,
        cx: &mut Context<Self>,
    ) {
        let pre_ids: Vec<String> = self
            .lines
            .iter()
            .filter(|l| l.system_kind == "compaction")
            .map(|l| l.turn_id.clone())
            .collect();
        self.pending_after_compact = Some(PendingAfterCompact {
            kind: kind.to_string(),
            session_id: sid.to_string(),
            from_model: from_model.to_string(),
            to_model: to_model.to_string(),
            deadline: std::time::Instant::now() + std::time::Duration::from_secs(600),
            pre_compact_ids: pre_ids,
        });
        let _ = self
            .cmd_tx
            .send(UiCmd::CompactSession(sid.to_string(), String::new()));
        cx.notify();
    }

    pub fn close_current_session_to_empty(&mut self) {
        let _ = self.cmd_tx.send(UiCmd::ClearSession);
        self.attachment_generation = self.attachment_generation.wrapping_add(1);
        self.uploads_in_flight = 0;
        self.cancel_prompt_optimization();
        self.selected = None;
        self.lines = Vec::new();
        self.view = json!({ "turns": [], "hasMore": false });
        self.loaded = false;
        self.pending = None;
        self.is_running = false;
        self.starting = false;
        self.agents = vec!["main".to_string()];
        self.agent_views.clear();
        self.agent_loaded.clear();
        self.view_agent = "main".to_string();
        self.last_prompt_id = None;
        self.last_prompt_session = None;
        self.prediction = None;
        self.rating = None;
        self.goal_judge = None;
    }

    pub fn meta_home_dir(&self) -> String {
        if let Some(home) = self
            .meta_info
            .as_ref()
            .and_then(|m| m.get("home_dir"))
            .and_then(Value::as_str)
        {
            if !home.is_empty() {
                return home.to_string();
            }
        }
        kimi_home().to_string_lossy().replace('\\', "/")
    }

    pub fn apply_side_frame(&mut self, frame: Value, cx: &mut Context<Self>) {
        let ty = frame
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        match ty.as_str() {
            "turns" => {
                let page = json!({
                    "turns": frame.get("turns").cloned().unwrap_or_else(|| json!([])),
                    "has_more": frame.get("has_more").cloned().unwrap_or_else(|| json!(false))
                });
                match conversation::merge_latest_page(self.side_view.clone(), page) {
                    Ok(view) => {
                        self.side_view = view;
                        self.side_loaded = true;
                    }
                    Err(e) => {
                        self.side_error = Some(tr_fmt_named(self.locale(), "侧边记录归并失败: {e}", &[("e", (e).to_string())]));
                    }
                }
            }
            "turn.started" | "turn.ended" | "turn.updated" | "item.started" | "item.ended"
            | "item.updated" | "item.delta" | "item.removed" | "turns.removed" => {
                if self.side_loaded {
                    match conversation::apply_conversation_frame(
                        self.side_view.clone(),
                        frame.clone(),
                    ) {
                        Ok(out) => {
                            if !conversation::is_undefined(&out) {
                                self.side_view = out;
                            }
                        }
                        Err(e) => {
                            self.side_error = Some(tr_fmt_named(self.locale(), "侧边帧应用失败: {e}", &[("e", (e).to_string())]));
                        }
                    }
                }
                if ty == "turn.ended" {
                    if let (Some(s), Some(a)) =
                        (self.side_session.clone(), self.side_agent.clone())
                    {
                        let _ = self.cmd_tx.send(UiCmd::SideChatRefresh(s, a));
                    }
                }
            }
            _ => {}
        }
        cx.notify();
    }

    pub fn current_plan_mode(&self) -> bool {
        let Some(id) = self.selected.as_ref() else {
            return false;
        };
        self.sessions
            .iter()
            .find(|s| &s.id == id)
            .map(|s| s.plan_mode)
            .unwrap_or(false)
    }

    pub fn is_mobile_width(&self) -> bool {
        self.viewport_w <= MOBILE_MAX_W
    }

    pub fn open_settings_section(&mut self, section: &str, cx: &mut Context<Self>) {
        if self.is_mobile_width() {
            self.show_mobile_settings = true;
            self.show_mobile_switcher = false;
            if self.auth_signed_in == Some(true) && self.managed_switching_key.is_none() {
                let _ = self.cmd_tx.send(UiCmd::FetchUserInfo);
                self.managed_workspaces_loading = true;
                let _ = self.cmd_tx.send(UiCmd::FetchManagedWorkspaces);
            }
            self.mobile_settings_view = match section {
                "providers" | "plugins" | "mcp" => section.to_string(),
                _ => "main".to_string(),
            };
            self.settings_section = section.to_string();
            if self.panel_page == PanelPage::Settings {
                self.panel_open = false;
            }
            self.show_session_menu = false;
            cx.notify();
            return;
        }
        self.show_mobile_settings = false;
        self.panel_open = true;
        self.panel_page = PanelPage::Settings;
        self.settings_section = section.to_string();
        self.settings_error = None;
        self.settings_fetch_failed.retain(|s| s != section);
        self.show_session_menu = false;
        cx.notify();
    }

    pub fn open_context_panel(&mut self, cx: &mut Context<Self>) {
        self.panel_open = true;
        self.panel_page = PanelPage::Context;
        self.show_session_menu = false;
        cx.notify();
    }

    pub fn persist_modes(&mut self) {
        if let Some(id) = self.selected.clone() {
            let _ = self.cmd_tx.send(UiCmd::SetModes(
                id,
                Some(self.swarm_on),
                Some(self.tower_on),
            ));
        }
    }

    pub fn assign_turn_ids(&mut self) {
        let mut map: std::collections::HashMap<String, String> = std::collections::HashMap::new();
        if let Some(turns) = self.view.get("turns").and_then(Value::as_array) {
            for turn in turns {
                let tid = turn.get("turn_id").and_then(Value::as_str).unwrap_or("");
                if let Some(items) = turn.get("items").and_then(Value::as_array) {
                    for item in items {
                        if let Some(iid) = item.get("item_id").and_then(Value::as_str) {
                            map.insert(iid.to_string(), tid.to_string());
                        }
                    }
                }
            }
        }
        for line in &mut self.lines {
            if let Some(tid) = map.get(&line.id) {
                line.turn_id = tid.clone();
            }
        }
    }

    pub fn reset_session_transient(&mut self, cancel_prediction: bool) {
        self.attachment_generation = self.attachment_generation.wrapping_add(1);
        self.uploads_in_flight = 0;
        self.cancel_prompt_optimization();
        self.pending = None;
        self.approving = false;
        self.approval_minimized = false;
        self.approval_feedback_open = false;
        self.approval_expanded = false;
        self.approval_browser_details = false;
        self.approval_pending = String::new();
        self.question_step = 0;
        self.question_minimized = false;
        self.question_highlight = 0;
        self.question_answers.clear();
        self.question_iid.clear();
        self.question_other_qid.clear();
        self.question_other_texts.clear();
        self.question_other_pending = None;
        self.question_busy.clear();
        self.queued_prompts.clear();
        self.auto_compacted_at = None;
        self.last_compaction_key = None;
        self.rating = None;
        self.lock_blocked = false;
        self.ctx_from_usage = false;
        self.ctx_tokens = 0;
        self.ctx_max = 0;
        self.thinking_started_at = None;
        self.side_running = false;
        self.starting = false;
        self.loading_older = false;
        self.older_anchor = None;
        if cancel_prediction {
            self.cancel_active_prediction("reset");
        } else {
            self.prediction = None;
            self.prediction_for = None;
        }
    }

    pub fn selected_session_title(&self) -> String {
        match self.selected.as_deref() {
            Some(id) => self
                .sessions
                .iter()
                .find(|row| row.id == id)
                .map(|row| row.title.clone())
                .unwrap_or_default(),
            None => String::new(),
        }
    }

    fn restore_interaction_failure(&mut self, reply: &InteractionSubmissionReply) {
        if let Err(error) = &reply.result {
            self.status = error.clone();
            if let Some(feedback) = &reply.feedback {
                self.approval_feedback_open = true;
                self.agent_prefill_pending.push((self.feedback_input.clone(), feedback.clone()));
            }
        }
    }

    fn sync_session_interactions(&mut self, session_id: &str, cx: &mut Context<Self>) {
        let interactions = self.session_events.sessions.get(session_id)
            .map(|state| state.interactions.clone()).unwrap_or_default();
        fanout_pending_clear(session_id);
        for info in &interactions {
            fanout_pending_note(session_id, &info.iid, &info.kind, true);
        }
        if self.selected.as_deref() != Some(session_id) { return; }
        let pending = self.pending.as_ref().and_then(|current| {
            interactions.iter().find(|info| info.iid == current.iid).cloned()
        }).or_else(|| interactions.first().cloned());
        let changed = pending.as_ref().map(|info| (&info.iid, &info.kind))
            != self.pending.as_ref().map(|info| (&info.iid, &info.kind));
        if changed {
            self.set_pending_interaction(pending.clone());
            if let Some(reply) = self.session_events.sessions.get(session_id).and_then(|state| state.interaction_reply.clone())
                .filter(|reply| reply.applies_to(pending.as_ref())) {
                self.restore_interaction_failure(&reply);
            }
            if let Some(info) = pending.as_ref() {
                self.notify_pending_arrival(info);
            }
        } else {
            self.pending = pending;
        }
        cx.notify();
    }

    fn restore_session_events(&mut self, cx: &mut Context<Self>) {
        let key = self.selected.clone().map(|sid| (sid, self.view_agent.clone()));
        if self.session_event_selection == key { return; }
        self.session_event_selection = key.clone();
        let Some((sid, agent)) = key else { return; };
        if let Some(state) = self.session_events.sessions.get(&sid).cloned() {
            self.agent_views = state.views.clone();
            self.agent_loaded = state.views.keys().cloned().collect();
            for id in state.agents.iter().chain(state.views.keys()) {
                self.register_agent(id);
            }
            if let Some(view) = state.views.get(&agent).cloned() {
                self.view = view;
                self.loaded = true;
                self.is_running = self.view.get("turns").and_then(Value::as_array).and_then(|turns| turns.last())
                    .and_then(|turn| turn.get("status")).and_then(Value::as_str) == Some("running");
                self.refresh_lines(cx);
            }
            self.queued_prompts = state.queues.get("main").cloned().unwrap_or_default();
            self.sync_session_interactions(&sid, cx);
        }
    }

    fn session_backend_message(&mut self, message: BackendMsg, cx: &mut Context<Self>) -> Option<BackendMsg> {
        let BackendMsg::Session(owner, message) = message else {
            let sid = self.selected.clone().unwrap_or_default();
            let owner = SessionMessageOwner::new(&sid, &self.view_agent);
            self.observe_native_client_message(&owner, &message);
            return Some(message);
        };
        if !owner.is_live() {
            match message.as_ref() {
                BackendMsg::AgentPage(agent, _) if self.selected.as_deref() == Some(owner.session_id.as_str())
                    && self.view_agent == *agent && !self.agent_loaded.contains(agent) => {
                    let _ = self.cmd_tx.send(UiCmd::OpenAgentView(owner.session_id, agent.clone()));
                }
                BackendMsg::SidePage(_) if self.side_session.as_deref() == Some(owner.session_id.as_str())
                    && self.side_agent.as_deref() == Some(owner.agent_id.as_str()) && !self.side_loaded => {
                    let _ = self.cmd_tx.send(UiCmd::SideChatRefresh(owner.session_id, owner.agent_id));
                }
                _ => {}
            }
            return None;
        }
        if matches!(message.as_ref(), BackendMsg::Created(_))
            || owner.session_id.is_empty() && owner.generation.is_some() {
            return Some(*message);
        }
        if let BackendMsg::WsFrame(frame) = message.as_ref() {
            let frame_session = fanout_frame_session_id(frame);
            if !frame_session.is_empty() && frame_session != owner.session_id && frame_session != "__global__" {
                return None;
            }
        }
        self.observe_native_client_message(&owner, &message);
        let accepted = self.session_events.accept(&owner, &message, self.selected.as_deref(), &self.view_agent);
        match message.as_ref() {
            BackendMsg::InteractionSettled(reply) => {
                if self.selected.as_deref() == Some(owner.session_id.as_str())
                    && reply.settle_pending(self.pending.as_ref(), &mut self.approving, &mut self.approval_pending, &mut self.question_busy) {
                    self.restore_interaction_failure(reply);
                    if let Err(error) = &reply.result {
                        self.push_operation_failure("interaction", error, Some(owner.session_id.clone()), None, Some(error.clone()));
                    }
                }
                self.sync_session_interactions(&owner.session_id, cx);
                return None;
            }
            BackendMsg::Approval(_) | BackendMsg::PendingInteractions(_)
            | BackendMsg::InteractionEnded(_) | BackendMsg::InteractionsReset(_) => {
                self.sync_session_interactions(&owner.session_id, cx);
                return None;
            }
            _ => {}
        }
        if !accepted { return None; }
        match *message {
            BackendMsg::ReconcilePage(page) => Some(BackendMsg::AgentPage(owner.agent_id, page)),
            message @ (BackendMsg::AgentPage(..) | BackendMsg::Agents(..) | BackendMsg::WsFrame(..) | BackendMsg::Queued(..) | BackendMsg::QuestionFailed) => Some(message),
            message @ (BackendMsg::SidePage(..) | BackendMsg::SideWsFrame(..) | BackendMsg::SideStatus(..)
                | BackendMsg::SideSent | BackendMsg::SideClosed(..) | BackendMsg::SideFailed(..) | BackendMsg::SideOpened(..)) => {
                if self.side_session.as_deref() == Some(owner.session_id.as_str())
                    && (owner.agent_id == "main" || self.side_agent.as_deref() == Some(owner.agent_id.as_str())) {
                    Some(message)
                } else { None }
            }
            message if owner.agent_id.is_empty() || owner.agent_id == self.view_agent => Some(message),
            _ => None,
        }
    }

    fn drain_native_instance_launch(&mut self, cx: &mut Context<Self>) {
        use crate::app::lifecycle::{LaunchActionRequest, NativeLaunchEffect};
        if !self.native_launch_ready || self.backend.is_empty()
            || self.pending_launch.is_some() || self.pending_deep_link.is_some()
            || self.pr_preview_modal.props.open || self.pr_preview_modal.busy || self.pr_preview_modal.exiting {
            return;
        }
        let effect = match crate::app::lifecycle::next_native_launch_effect() {
            Ok(Some(effect)) => effect,
            Ok(None) => return,
            Err(error) => {
                self.status = error;
                cx.notify();
                return;
            }
        };
        match effect {
            NativeLaunchEffect::Action(LaunchActionRequest::NewChat) => {
                self.pending_launch = Some((true, None));
            }
            NativeLaunchEffect::Action(LaunchActionRequest::OpenWorkspace { root, newChat }) => {
                self.pending_launch = Some((newChat.unwrap_or(false), Some(root)));
            }
            NativeLaunchEffect::Action(LaunchActionRequest::OpenSession { sessionId }) => {
                if self.sessions.iter().any(|session| session.id == sessionId) {
                    self.open_session(sessionId, cx);
                } else {
                    self.status = t(self.locale(), "sessions.notFound").to_string();
                    cx.notify();
                }
            }
            NativeLaunchEffect::Action(LaunchActionRequest::OpenSettings { tab }) => {
                self.open_panel_page(PanelPage::Settings, cx);
                self.settings_section = tab;
                cx.notify();
            }
            NativeLaunchEffect::Action(LaunchActionRequest::PrPreview { pr }) => {
                self.open_native_pr_preview(Some(&pr.to_string()), cx);
            }
            NativeLaunchEffect::Auth => {
                self.poll_login_now(cx);
                if let Err(error) = self.cmd_tx.send(UiCmd::FetchUserInfo) {
                    self.status = error.to_string();
                }
                cx.notify();
            }
        }
    }

    pub fn drain(&mut self, cx: &mut Context<Self>) {
        self.drain_native_instance_launch(cx);
        self.drain_native_pr_preview(cx);
        self.upload_origin();
        if self.prompt_optimize.invalid_for_session(self.selected.as_deref()) {
            self.cancel_prompt_optimization();
        }
        self.bridge_drain(cx);
        if crate::packages::app_client::src::stores::auth::take_desktop_auth_reload_request() {
            let commands = [UiCmd::FetchUserInfo, UiCmd::FetchManagedWorkspaces, UiCmd::ConfigModelsFetch, UiCmd::FetchMeta];
            for command in commands {
                if let Err(error) = self.cmd_tx.send(command) { self.push_operation_failure("reloadAuth", &error.to_string(), None, None, None); }
            }
            if let Some(session) = self.selected.clone() {
                if let Err(error) = self.cmd_tx.send(UiCmd::ReloadSession(session)) { self.push_operation_failure("reloadAuth", &error.to_string(), None, None, None); }
            }
        }
        let compact_retry_due = self.pending_compact.as_ref().is_some_and(|p| {
            p.retry_at
                .is_some_and(|at| at <= std::time::Instant::now())
        }) && !self.is_running
            && !self.compacting;
        if compact_retry_due {
            self.flush_pending_compact(cx);
        }
        if !self.selected.as_deref().is_some_and(crate::packages::app_client::src::stores::model_switch_confirm::holds_prompt_queue) {
            self.resume_local_queue_if_idle(cx);
        }
        self.term_maybe_poll_activity();
        // After an older page prepends, max_offset grows by the added height
        // once layout catches up; shift the offset by the same amount so the
        // previously visible turn stays in place.
        if let Some((off_y, max_y, tries)) = self.older_anchor {
            let adj = f32::from(self.scroll.max_offset().y) - max_y;
            if adj < -1.0 {
                let off_x = self.scroll.offset().x;
                self.scroll.set_offset(Point::new(off_x, px(off_y + adj)));
                self.older_anchor = None;
            } else if tries >= 12 {
                self.older_anchor = None;
            } else {
                self.older_anchor = Some((off_y, max_y, tries + 1));
            }
        }
        let mut changed = false;
        {
            let mut locale = self.client_locale.write().unwrap_or_else(|error| error.into_inner());
            if *locale != self.ui_locale { *locale = self.ui_locale.clone(); }
        }
        self.restore_session_events(cx);
        if self.native_feedback.expire_thanks(std::time::Instant::now()) { changed = true; }
        if self.native_feedback.popover.as_ref().is_some_and(|target| target.session_id() != self.selected.as_deref()) {
            self.native_feedback.popover = None;
            self.fb_popover = None;
            self.fb_reasons.clear();
            changed = true;
        }
        while let Ok(msg) = self.msg_rx.try_recv() {
            let Some(msg) = self.session_backend_message(msg, cx) else { continue; };
            changed = true;
            self.check_pending_after_compact(cx);
            match msg {
                BackendMsg::Session(..) | BackendMsg::PendingInteractions(..) | BackendMsg::InteractionEnded(..) | BackendMsg::InteractionSettled(..) => unreachable!(),
                BackendMsg::Ready(addr) => {
                    self.native_feedback.clear();
                    self.fb_popover = None;
                    self.last_feedback_id = None;
                    if let Some(previous) = self.client_api.take() { previous.dispose(); }
                    match crate::apps::desktop::src::renderer::lib::daemonConnection::desktop_daemon_http() {
                        Ok(http) => {
                            let api = crate::packages::app_client::src::client::api::install_desktop_client_api(http, self.client_locale.clone());
                            if let Err(error) = self.client_root.attach(api.clone(), self.cmd_tx.clone(), self.term_tx.clone()) {
                                self.push_operation_failure("startKimiClient", &error, None, None, None);
                            }
                            self.client_api = Some(api);
                        }
                        Err(error) => {
                            crate::packages::app_client::src::client::useKimiWebClient::release(&mut self.client_root);
                            crate::packages::app_client::src::client::api::reset_client_api();
                            self.push_operation_failure("initClientApi", &format!("{error:?}"), None, None, None);
                        }
                    }
                    let server_key = ui_pref_server_key_for(&addr);
                    if self.ui_pref.server_key != server_key {
                        self.ui_pref = UiPrefSync::bind(server_key);
                        self.ui_pref_loading = false;
                        self.ui_pref_buffered.clear();
                        self.ui_pref_patch_inflight = false;
                    }
                    self.backend = addr;
                    self.native_launch_ready = false;
                    self.status = "后端已连接".into();
                    self.ui_pref_refresh(cx);
                    if self.remote_restore_pref && self.last_remote_enabled {
                        let _ = self.cmd_tx.send(UiCmd::RemoteSetEnabled(true));
                    }
                }
                BackendMsg::Sessions(rows) => {
                    self.native_launch_ready = true;
                    self.sessions = rows;
                    let mut unread_dirty = false;
                    for row in self.sessions.clone() {
                        if self.selected.as_deref() == Some(row.id.as_str()) {
                            continue;
                        }
                        if let Some(seen) = self.last_seen.get(&row.id) {
                            let seen_s = parse_iso_secs(seen);
                            let upd_s = parse_iso_secs(&row.updated_at);
                            if let (Some(a), Some(b)) = (upd_s, seen_s) {
                                if a > b && self.unread.get(&row.id).copied() != Some(true) {
                                    self.unread.insert(row.id.clone(), true);
                                    unread_dirty = true;
                                }
                            }
                        }
                    }
                    if unread_dirty {
                        self.save_ui_state();
                    }
                    let live_ids: std::collections::HashSet<String> =
                        self.sessions.iter().map(|r| r.id.clone()).collect();
                    self.perm_prune_sessions(&live_ids);
                    if let Some(sel) = self.selected.clone() {
                        let sel_perm = self
                            .sessions
                            .iter()
                            .find(|s| s.id == sel)
                            .map(|r| r.perm_mode.clone());
                        if let Some(m) = sel_perm.filter(|m| !m.is_empty()) {
                            self.perm_fold_daemon_mode(&sel, &m);
                        }
                        self.perm_mode = self
                            .perm_for_session(&sel)
                            .unwrap_or_else(|| self.perm_resolved_default());
                    }
                    if self.fixture_open && !self.fixture_done {
                        if let Some(first) = self.sessions.first() {
                            let id = first.id.clone();
                            self.fixture_done = true;
                            self.open_session(id, cx);
                            if self.fixture_terminal {
                                self.panel_open = true;
                                self.panel_page = PanelPage::Terminal;
                            }
                            if self.fixture_files {
                                self.panel_open = true;
                                self.panel_page = PanelPage::Files;
                                self.files_init_for_selected();
                                self.files_fixture_select();
                            }
                            if self.fixture_browser {
                                self.panel_open = true;
                                self.panel_page = PanelPage::Browser;
                            }
                            if self.fixture_changes {
                                self.panel_open = true;
                                self.panel_page = PanelPage::Changes;
                            }
                            if self.fixture_context {
                                self.panel_open = true;
                                self.panel_page = PanelPage::Context;
                            }
                            if self.fixture_settings {
                                self.panel_open = true;
                                self.panel_page = PanelPage::Settings;
                            }
                            if self.fixture_screenshot {
                                self.screenshot_active = true;
                            }
                            if self.fixture_superagent {
                                self.panel_open = true;
                                self.panel_page = PanelPage::Settings;
                                self.settings_section = "superagent".to_string();
                            }
                            if self.fixture_approval {
                                self.pending = Some(ApprovalInfo {
                                    iid: "fixture-approval".into(),
                                    kind: "approval".into(),
                                    summary: String::new(),
                                    agent_id: String::new(),
                                    request: json!({
                                        "tool_name": "Bash",
                                        "action": "Running: echo hello",
                                        "tool_input_display": {
                                            "kind": "command",
                                            "command": "echo hello",
                                            "cwd": workspace_root()
                                        }
                                    }),
                                });
                                self.approving = false;
                                self.approval_minimized = false;
                                self.approval_feedback_open = false;
                                self.approval_expanded = false;
                                self.approval_browser_details = false;
                                self.approval_pending = String::new();
                            }
                        }
                    }
                }
                BackendMsg::OpenApps(apps) => {
                    self.open_apps = apps;
                }
                BackendMsg::Created(id) => {
                    let created_prev = self.selected.clone();
                    if created_prev.as_deref() != Some(id.as_str()) {
                        let draft_expected = self.perm_for_draft_prompt();
                        if self.perm_draft_pick.is_some() {
                            if let Some(m) = draft_expected {
                                self.perm_materialize_draft(&id, Some(&m));
                                self.perm_mode = m.clone();
                                self.note_submit_prep_start(&id);
                                let _ = self
                                    .cmd_tx
                                    .send(UiCmd::SetPermMode(id.clone(), m));
                            }
                        }
                        self.perm_enter_draft();
                    }
                    if created_prev.as_deref() != Some(id.as_str()) {
                        self.panel_keyed_save_active(Some(cx));
                        self.capture_panel_snapshot();
                    }
                    self.selected = Some(id.clone());
                    if created_prev.as_deref() != Some(id.as_str()) {
                        if created_prev.is_none() {
                            let draft_key = "__draft__:none".to_string();
                            if let Some(snap) = self.panel_snapshots.remove(&draft_key) {
                                self.apply_panel_snapshot(snap);
                            } else {
                                self.panel_tabs.clear();
                                self.panel_active_tab = None;
                                self.panel_open = false;
                                self.panel_expanded = false;
                                self.panel_page = PanelPage::Launcher;
                            }
                            self.panel_ctx_menu = None;
                            self.panel_add_open = false;
                        } else {
                            let key = id.clone();
                            self.restore_panel_snapshot(&key);
                        }
                    }
                    self.panel_keyed_restore_active(false);
                    self.lines = Vec::new();
                    self.view = json!({ "turns": [], "hasMore": false });
                    self.loaded = false;
                    self.is_running = false;
                    self.at_bottom = true;
                    self.pill_new = false;
                    self.transcript_pending_scroll = None;
                    self.loading_older = false;
                    self.older_anchor = None;
                    self.agents = vec!["main".to_string()];
                    self.agent_views.clear();
                    self.agent_loaded.clear();
                    self.view_agent = "main".to_string();
                    self.last_prompt_id = None; self.last_prompt_session = None;
                    self.reset_session_transient(true);
                    self.kill_terminal();
                    if self.side_pending_text.is_some() {
                        self.side_session = Some(id.clone());
                        self.side_opening_for = Some(id.clone());
                        let _ = self.cmd_tx.send(UiCmd::SideChatOpen(id.clone()));
                    }
                }
                BackendMsg::WsFrame(frame) => {
                    self.apply_ws_frame(frame, cx);
                }
                BackendMsg::ReconcilePage(page) => {
                    self.apply_page(page, cx);
                }
                BackendMsg::Turns(lines) => {
                    self.lines = lines;
                    self.note_auto_compacted_check();
                    if self.at_bottom {
                        self.scroll.scroll_to_bottom();
                    } else if !self.lines.is_empty() {
                        self.pill_new = true;
                    }
                }
                BackendMsg::Approval(pending) => {
                    let arrival = pending.clone();
                    match (&pending, self.selected.clone()) {
                        (Some(info), Some(sid)) => {
                            fanout_pending_note(&sid, &info.iid, &info.kind, true)
                        }
                        (None, Some(sid)) => fanout_pending_clear(&sid),
                        _ => {}
                    }
                    self.set_pending_interaction(pending);
                    if let Some(info) = &arrival {
                        self.notify_pending_arrival(info);
                    }
                }
                BackendMsg::InteractionsReset(session_id) => {
                    let owner = SessionMessageOwner::new(&session_id, "");
                    self.session_events.record(&owner, &BackendMsg::InteractionsReset(session_id.clone()));
                    self.sync_session_interactions(&session_id, cx);
                }
                BackendMsg::QuestionFailed => {
                    self.question_busy.clear();
                }
                BackendMsg::TaskList(session_id, agent_id, tasks) => {
                    self.replace_running_tasks(&session_id, &agent_id, tasks);
                    cx.notify();
                }
                BackendMsg::TaskUpdated(session_id, agent_id, task) => {
                    self.upsert_task(&session_id, &agent_id, task);
                    cx.notify();
                }
                BackendMsg::TaskOutput(session_id, agent_id, task_id, offset, text) => {
                    let key = (session_id, agent_id, task_id);
                    if let Some(entry) = self.task_outputs.get(&key).cloned() {
                        let next = apply_task_output_chunk(Some(&entry), offset, &text);
                        self.task_outputs.insert(key, next);
                        cx.notify();
                    }
                }
                BackendMsg::TaskOutputFailed(session_id, agent_id, task_id) => {
                    let key = (session_id, agent_id, task_id);
                    if self.task_outputs.contains_key(&key) {
                        self.task_outputs.insert(key, TaskOutputEntry::Failed);
                        cx.notify();
                    }
                }
                BackendMsg::TaskCommandResult(session_id, agent_id, task_id, op, code, msg) => {
                    if self.selected.as_deref() != Some(session_id.as_str()) || self.view_agent != agent_id {
                        continue;
                    }
                    if op == "stop" {
                        self.pending_task_cancellations.remove(&task_id);
                    } else {
                        self.pending_task_detachments.remove(&task_id);
                    }
                    if code != 0 && code != 40406 {
                        let key = if op == "stop" {
                            "tasks.stopFailed"
                        } else {
                            "tasks.detachFailed"
                        };
                        let label = t(self.locale(), key).to_string();
                        self.status = if msg.is_empty() {
                            label
                        } else {
                            format!("{label}: {msg}")
                        };
                        cx.notify();
                    }
                }
                BackendMsg::Queued(rows) => {
                    self.queued_prompts = self.selected.as_ref()
                        .and_then(|sid| self.session_events.sessions.get(sid))
                        .and_then(|state| state.queues.get("main")).cloned()
                        .unwrap_or_else(|| merge_queued_rows(&self.queued_prompts, &rows));
                    self.goal_promote_if_requested(cx);
                }
                BackendMsg::GoalOptimizeResult(seq, sid, res) => {
                    let applied = self.goal_optimize.apply_result(seq, &sid, res);
                    if applied {
                        cx.notify();
                    }
                }
                BackendMsg::GoalOptimizeFailed(seq, code, message) => {
                    let applied = self.goal_optimize.apply_error(seq, code, &message, self.locale());
                    if applied {
                        cx.notify();
                    }
                }
                BackendMsg::GoalEdited(res) => {
                    if let Ok(goal) = res {
                        if let Some(obj) = goal.get("objective").and_then(Value::as_str) {
                            self.goal_text = Some(obj.to_string());
                        }
                        self.goal_criterion = goal
                            .get("completion_criterion")
                            .or_else(|| goal.get("completionCriterion"))
                            .and_then(Value::as_str)
                            .map(str::to_string);
                        self.goal_editing = false;
                        self.goal_optimize.close();
                    } else if self.goal_optimize.open {
                        self.status = t(self.locale(), "status.goalOptimizeApplyFailed").to_string();
                    }
                    cx.notify();
                }
                BackendMsg::CompactQueuedFailed(sid, instruction, retries, enqueued_at, err) => {
                    if self.selected.as_deref() != Some(sid.as_str()) { continue; }
                    let retries = retries + 1;
                    if retries >= 3 {
                        if self
                            .pending_compact
                            .as_ref()
                            .is_some_and(|p| p.instruction == instruction)
                        {
                            self.pending_compact = None;
                        }
                        self.push_operation_failure(
                            "compact",
                            &err,
                            self.selected.clone(),
                            None,
                            Some(err.clone()),
                        );
                        self.status = tr_fmt_named(self.locale(), "压缩失败: {e}", &[("e", err)]);
                    } else if self.pending_compact.is_none() {
                        self.pending_compact = Some(PendingCompact {
                            instruction,
                            enqueued_at,
                            retries,
                            retry_at: Some(
                                std::time::Instant::now() + std::time::Duration::from_millis(1000),
                            ),
                        });
                    }
                }
                BackendMsg::LocalQueueFlushSettled(entry_id, sid, ok, err, failed_prompt) => {
                    self.settle_local_queue_flush(&entry_id, &sid, ok, &err, failed_prompt);
                }
                BackendMsg::ClientQueueReceipt(epoch, reply) => {
                    if self.client_root.started && self.client_root.epoch == epoch { self.settle_queue_action(reply, cx); }
                }
                BackendMsg::QueueActionSettled(reply) => self.settle_queue_action(reply, cx),
                BackendMsg::Models(models) => {
                    self.models = models;
                    self.models_loaded = true;
                }
                BackendMsg::PermModeSettled(sid, mode, ok) => {
                    self.settle_explicit_mode(&sid, &mode, ok);
                    self.note_submit_prep_end(&sid);
                    if self.selected.as_deref() == Some(sid.as_str()) {
                        self.perm_sync_display();
                    }
                }
                BackendMsg::UpdateStatusChanged(status) => {
                    if status.state != UpdateState::Downloaded {
                        self.update_install_confirm = false;
                    }
                    self.update_status = status;
                }
                BackendMsg::UpdateCheckOutcome(outcome, version, _message) => {
                    self.update_check_pending = false;
                    let locale = self.locale();
                    match outcome.as_str() {
                        "available" => {
                            let version_text = version.clone().unwrap_or_default();
                            if let Some(v) = &version {
                                if self.update_skipped_version.as_deref() == Some(v.as_str()) {
                                    self.update_skipped_version = None;
                                    update_write_ui_state_key("updateSkippedVersion", Value::Null);
                                }
                            }
                            self.update_dialog_open = true;
                            self.status =
                                if self.update_status.state == UpdateState::Downloaded {
                                    t(locale, "settings.updateCheckDownloaded")
                                        .replace("{version}", &version_text)
                                } else if self.update_status.state == UpdateState::Downloading
                                    || self.update_auto_download
                                {
                                    t(locale, "settings.updateCheckAvailableAuto")
                                        .replace("{version}", &version_text)
                                } else {
                                    t(locale, "settings.updateCheckAvailable")
                                        .replace("{version}", &version_text)
                                };
                        }
                        "latest" => {
                            self.status = t(locale, "settings.updateCheckLatest").to_string();
                        }
                        "unsupported" => {
                            self.status =
                                t(locale, "settings.updateCheckUnsupported").to_string();
                        }
                        _ => {
                            self.status = t(locale, "settings.updateCheckFailed").to_string();
                        }
                    }
                    self.update_check_message = Some(self.status.clone());
                }
                BackendMsg::Status(s) => {
                    if s == "已转向当前回合" {
                        if let Some(l) = self
                            .lines
                            .iter_mut()
                            .rev()
                            .find(|l| l.steer_phase.as_deref() == Some("sending"))
                        {
                            l.steer_phase = Some("accepted".to_string());
                        }
                    }
                    self.status = s;
                }
                BackendMsg::Failed(e) => {
                    self.is_running = false;
                    self.starting = false;
                    if e.contains("REASON_BUSINESS_MEMBER_REMOVED")
                        || e.contains("REASON_BUSINESS_MEMBER_DISABLED")
                    {
                        self.membership_revoked_open = true;
                    }
                    if e.contains("40931") {
                        self.lock_blocked = true;
                    }
                    if e.contains("添加目标失败") {
                        self.goal_promotion_requested = false;
                        if let Some(text) = self.goal_draft_backup.take() {
                            self.agent_prefill_pending
                                .push((self.goal_input.clone(), text));
                        }
                    }
                    if e.contains("技能激活失败") {
                        let opt = self
                            .occupied_backup
                            .as_ref()
                            .and_then(|b| b.opt_line.clone());
                        if let Some((ix, txt)) = opt {
                            if ix < self.lines.len() && self.lines[ix].text == txt {
                                self.lines.remove(ix);
                            }
                        }
                    }
                    if e.contains("添加定时任务失败") {
                        if let Some((cron, prompt)) = self.cron_draft_backup.take() {
                            self.agent_prefill_pending
                                .push((self.cron_in.clone(), cron));
                            self.agent_prefill_pending
                                .push((self.cron_prompt_in.clone(), prompt));
                        }
                    }
                    self.prediction = None;
                    self.push_operation_failure(
                        "operation",
                        &e,
                        self.selected.clone(),
                        None,
                        Some(e.clone()),
                    );
                    self.status = tr_fmt_named(self.locale(), "错误: {e}", &[("e", (e).to_string())]);
                }
                BackendMsg::OccupiedBlocked(pending) => {
                    if self.occupied_pending.is_some() {
                        let occ_locale = self.locale();
                        self.status = if pending.holder_display.is_empty() {
                            t(occ_locale, "warnings.sessionOccupied.message").to_string()
                        } else {
                            t(occ_locale, "warnings.sessionOccupied.messageWithClient")
                                .replace("{client}", &pending.holder_display)
                        };
                    } else {
                        self.occupied_pending = Some(pending);
                    }
                }
                BackendMsg::TerminalExited(owner, text) => {
                    if self.term_owner.as_deref() == Some(owner.as_str()) {
                        self.term_exited = Some(text);
                        self.kill_terminal();
                    } else if let Some(snap) =
                        self.term_tab_store.values_mut().find(|sn| sn.owner == owner)
                    {
                        snap.exited = Some(text);
                    }
                }
                BackendMsg::TerminalDirty => {
                    if let Some(grid) = self.term_grid.clone() {
                        if let Ok(term) = grid.lock() {
                            self.term_lines = snapshot_term_rows(&term, self.term_is_dark());
                        }
                    }
                }
                BackendMsg::TerminalActivity(results) => {
                    self.term_inspect_inflight = false;
                    self.term_apply_activity(results, cx);
                }
                BackendMsg::OlderPage(page, session_id) => {
                    self.loading_older = false;
                    if self.selected.as_deref() == Some(session_id.as_str()) && self.loaded {
                        match conversation::prepend_older_page(self.view.clone(), page) {
                            Ok(view) => {
                                self.view = view;
                                if let Some(turns) =
                                    self.view.get("turns").and_then(Value::as_array).cloned()
                                {
                                    self.lines = format_turn_lines(&turns);
                                    self.assign_turn_ids();
                                }
                            }
                            Err(e) => {
                                self.status = tr_fmt_named(self.locale(), "更早记录归并失败: {e}", &[("e", (e).to_string())]);
                            }
                        }
                    }
                }
                BackendMsg::OlderFailed(e) => {
                    self.loading_older = false;
                    self.status = e;
                }
                BackendMsg::Changes(rows, root, error) => {
                    if self.changes_root != root {
                        self.change_diff_path.clear();
                        self.change_diff_text.clear();
                    }
                    self.changes = rows;
                    self.changes_root = root;
                    self.changes_loading = false;
                    self.changes_error = error;
                }
                BackendMsg::ChangeDiff(path, text) => {
                    self.change_diff_path = path;
                    self.change_diff_loading = false;
                    self.change_diff_text = text;
                }
                BackendMsg::Uploaded(origin, file) => {
                    if !self.attachment_origin().accepts(&origin) { continue; }
                    self.uploads_in_flight = self.uploads_in_flight.saturating_sub(1);
                    if let Some(stem) = file
                        .name
                        .strip_prefix("browser-")
                        .and_then(|n| n.strip_suffix(".png"))
                    {
                        if browser_ref_id_valid(stem) {
                            self.browser_capture_uploads
                                .insert(origin.media_key(stem), file.id.clone());
                        }
                    }
                    self.pending_attachments.push(file);
                }
                BackendMsg::ShotFrameCaptured(rgba, fw, fh) => {
                    self.shot_frame_pending = false;
                    if self.screenshot_active && fw > 0 && fh > 0 && rgba.len() >= (fw as usize * fh as usize * 4) {
                        let _ = std::fs::create_dir_all(kimi_home().join("screens"));
                        let png = shot_png_encode(fw, fh, &rgba);
                        let stamp = format!("{}-{}", std::process::id(), random_hex16());
                        let png_path = kimi_home().join("screens").join(format!("shot-frame-{stamp}.png"));
                        let preview_path = kimi_home().join("screens").join(format!("shot-preview-{stamp}.png"));
                        if std::fs::write(&png_path, &png).is_ok() {
                            let _ = std::fs::write(&preview_path, &png);
                            self.shot_frame = Some(ShotFrameState {
                                rgba,
                                w: fw,
                                h: fh,
                                scale: self.shot_frame_scale.max(0.1),
                                png_path,
                                preview_path,
                            });
                            self.shot_preview_rev = 0;
                            let windows = shot_list_top_windows();
                            self.shot_candidates = shot_candidates_for_frame(
                                &windows,
                                self.shot_origin,
                                fw,
                                fh,
                                self.shot_frame_scale.max(0.1),
                            );
                        } else {
                            self.shot_message = t(self.locale(), "shot.failed").to_string();
                        }
                    }
                    cx.notify();
                }
                BackendMsg::ShotFrameFailed(_) => {
                    self.shot_frame_pending = false;
                    if self.screenshot_active {
                        self.shot_message = t(self.locale(), "shot.failed").to_string();
                    }
                    cx.notify();
                }
                BackendMsg::FilesPickedCount(origin, n) => {
                    if !self.attachment_origin().accepts(&origin) { continue; }
                    self.uploads_in_flight += n;
                    cx.notify();
                }
                BackendMsg::FolderDropped(origin, path) => {
                    if !self.attachment_origin().accepts(&origin) { continue; }
                    self.uploads_in_flight = self.uploads_in_flight.saturating_sub(1);
                    self.input_history_idx = None;
                    self.input_history_draft = None;
                    let input = if origin.channel.starts_with("side:") { self.side_input.clone() } else { self.input.clone() };
                    let cur = input.read(cx).value().to_string();
                    let sep = if cur.is_empty() || cur.ends_with(|c: char| c.is_whitespace()) { "" } else { " " };
                    self.agent_prefill_pending.push((
                        input,
                        format!("{cur}{sep}{} ", serialize_path_mention(&path, true)),
                    ));
                    cx.notify();
                }
                BackendMsg::UploadFailed(origin, e) => {
                    if !self.attachment_origin().accepts(&origin) { continue; }
                    self.uploads_in_flight = self.uploads_in_flight.saturating_sub(1);
                    self.status = tr_fmt_named(self.locale(), "附件上传失败: {e}", &[("e", (e).to_string())]);
                }
                BackendMsg::Undone(text, attachments) => {
                    self.input_refill_pending = Some(text);
                    self.pending_attachments = attachments;
                }
                BackendMsg::ClientUiEvent(epoch, kind, sid, payload) => self.consume_native_client_event(epoch, &kind, &sid, payload, cx),
                BackendMsg::PromptPipelineReceipt(receipt) => self.settle_native_prompt(receipt, cx),
                BackendMsg::PromptSent(prompt_id, session_id) => {
                    self.last_prompt_id = Some(prompt_id);
                    self.last_prompt_session = Some(session_id);
                }
                BackendMsg::SideOpened(agent_id) => {
                    self.side_agent = Some(agent_id.clone());
                    let side_parent = self.side_session.clone().unwrap_or_default();
                    if let Some(tab) = self
                        .panel_tabs
                        .iter_mut()
                        .rev()
                        .find(|tab| tab.page == PanelPage::SideChat)
                    {
                        tab.agent_id.clone_from(&agent_id);
                        if tab.parent_id.is_empty() {
                            tab.parent_id.clone_from(&side_parent);
                        }
                    }
                    // seedDraftFromHandoff (SideChatPanel.vue:150-155):
                    // a per-agent draft seeds the composer once and is consumed.
                    let cur_input = self.side_input.read(cx).value().to_string();
                    let entry_input = if self.side_pending_text.is_some() {
                        cur_input.clone()
                    } else {
                        match self.side_chat_drafts.remove(&agent_id) {
                            Some((text, attachments)) => {
                                if !attachments.is_empty() {
                                    self.pending_attachments = attachments;
                                }
                                if text != cur_input {
                                    self.agent_prefill_pending
                                        .push((self.side_input.clone(), text.clone()));
                                }
                                text
                            }
                            None => cur_input.clone(),
                        }
                    };
                    if let Some(sess) = self.side_session.clone() {
                        let entries = self.side_snapshots.entry(sess).or_default();
                        entries.push((
                            agent_id.clone(),
                            json!({ "turns": [], "hasMore": false }),
                            entry_input,
                        ));
                        self.side_active_ix = entries.len() - 1;
                    }
                    if let Some(pending) = self.side_pending_text.take() {
                        if let (Some(s), Some(a)) =
                            (self.side_session.clone(), self.side_agent.clone())
                        {
                            self.dispatch_side_send(s, a, pending, cx);
                        }
                    }
                    self.side_view = json!({ "turns": [], "hasMore": false });
                    self.side_loaded = false;
                    self.side_error = None;
                }
                BackendMsg::SideFailed(e) => {
                    self.side_opening_for = None;
                    self.side_error = Some(e);
                }
                BackendMsg::SidePage(page) => {
                    match conversation::merge_latest_page(self.side_view.clone(), page) {
                        Ok(view) => {
                            self.side_view = view;
                            self.side_loaded = true;
                        }
                        Err(e) => {
                            self.side_error = Some(tr_fmt_named(self.locale(), "侧边记录归并失败: {e}", &[("e", (e).to_string())]));
                        }
                    }
                }
                BackendMsg::MentionResults(gen, results) => {
                    if gen == self.mention_gen {
                        self.mention_results = results;
                    }
                }
                BackendMsg::SideWsFrame(session_id, agent_id, frame) => {
                    let session_ok =
                        self.side_session.as_deref() == Some(session_id.as_str());
                    let agent_ok = agent_id.is_empty()
                        || self.side_agent.as_deref() == Some(agent_id.as_str());
                    if session_ok && agent_ok {
                        self.apply_side_frame(frame, cx);
                    }
                }
                BackendMsg::SideStatus(s) => {
                    if self.side_sending {
                        self.restore_side_inflight();
                    }
                    self.side_error = Some(s);
                }
                BackendMsg::SideClosed(closed_agent) => {
                    self.side_chat_drafts.remove(&closed_agent);
                    if self.side_esc_armed_until
                        .as_ref()
                        .map_or(false, |(a, _)| a == &closed_agent)
                    {
                        self.side_esc_armed_until = None;
                    }
                    if let Some(sess) = self.side_session.clone() {
                        if let Some(entries) = self.side_snapshots.get_mut(&sess) {
                            entries.retain(|(a, _, _)| a != &closed_agent);
                        }
                    }
                    self.side_sending = false;
                    self.side_inflight_attachments.clear();
                    self.side_inflight_skills.clear();
                    if self.side_agent.as_deref() == Some(closed_agent.as_str()) {
                        let mut activated = false;
                        if let Some(sess) = self.side_session.clone() {
                            if let Some(entries) =
                                self.side_snapshots.get(&sess).cloned()
                            {
                                if !entries.is_empty() {
                                    let ix = self.side_active_ix.min(entries.len() - 1);
                                    let (a2, v2, i2) = entries[ix].clone();
                                    let restored2 = self.side_chat_draft_prefill(&a2, &i2);
                                    self.side_active_ix = ix;
                                    self.side_agent = Some(a2);
                                    self.side_view = v2;
                                    self.side_loaded = true;
                                    self.agent_prefill_pending
                                        .push((self.side_input.clone(), restored2));
                                    activated = true;
                                }
                            }
                        }
                        if !activated {
                            self.side_agent = None;
                            self.side_session = None;
                            self.side_opening_for = None;
                            self.side_view = json!({ "turns": [], "hasMore": false });
                            self.side_loaded = false;
                        }
                    }
                }
                BackendMsg::Agents(ids) => {
                    for id in ids {
                        self.register_agent(&id);
                    }
                }
                BackendMsg::AgentPage(agent, page) => {
                    self.apply_page_for(&agent, page, cx);
                }
                BackendMsg::ContextData(summary, tools, rows, total, has_more, append) => {
                    let pending_nav = if append { self.context_nav_pending.take() } else { None };
                    self.context_summary = Some(summary);
                    self.context_tools = tools;
                    if append {
                        self.context_items.extend(rows);
                    } else {
                        self.context_items = rows;
                    }
                    self.context_total = total;
                    self.context_has_more = has_more;
                    self.context_loading = false;
                    self.context_loading_more = false;
                    self.context_error = None;
                    if let Some(idx) = pending_nav {
                        let nav = self.context_navigable();
                        if let Some(item) = nav.get(idx).cloned() {
                            self.context_select(&item, cx);
                        }
                    }
                    if self.context_auto_dirty {
                        self.context_auto_dirty = false;
                        self.context_auto_refresh(cx);
                    }
                }
                BackendMsg::ContextFailed(e) => {
                    self.context_loading = false;
                    self.context_loading_more = false;
                    self.context_auto_dirty = false;
                    self.context_nav_pending = None;
                    self.context_error = Some(e);
                }
                BackendMsg::GoalQueue(goals) => {
                    self.goals = goals;
                    self.goal_draft_backup = None;
                    if let Some(editing_id) = &self.goal_queue_editing_id {
                        if !self.goals.iter().any(|g| &g.id == editing_id) {
                            self.goal_queue_editing_id = None;
                        }
                    }
                    self.goal_promote_if_requested(cx);
                }
                BackendMsg::GoalPromoteSetOk(row) => {
                    if self.goal_promoting_id.as_deref() != Some(row.id.as_str()) {
                        // Stale: promotion was abandoned (e.g. session switch).
                    } else if !self.goal_is_ready_for_promotion() {
                        // TS: the goal was created but readiness was lost
                        // meanwhile -> cancel it; the row stays queued.
                        self.goal_promoting_id = None;
                        if let Some(sid) = self.selected.clone() {
                            let _ = self.cmd_tx.send(UiCmd::GoalControl(
                                sid,
                                "cancel".into(),
                                None,
                            ));
                        }
                        cx.notify();
                    } else if let Some(sid) = self.selected.clone() {
                        let _ = self
                            .cmd_tx
                            .send(UiCmd::GoalQueuePromoteRemove(sid, row));
                        cx.notify();
                    } else {
                        self.goal_promoting_id = None;
                    }
                }
                BackendMsg::GoalPromoteRemoved(row, goals) => {
                    self.goals = goals;
                    self.goal_draft_backup = None;
                    if let Some(editing_id) = &self.goal_queue_editing_id {
                        if !self.goals.iter().any(|g| &g.id == editing_id) {
                            self.goal_queue_editing_id = None;
                        }
                    }
                    if self.goal_promoting_id.as_deref() != Some(row.id.as_str()) {
                        cx.notify();
                    } else if !self.goal_is_ready_for_promotion() {
                        // TS: no longer ready after dequeue -> restore the
                        // row at the head, then cancel the new goal.
                        if let Some(sid) = self.selected.clone() {
                            let _ = self
                                .cmd_tx
                                .send(UiCmd::GoalQueuePromoteRollback(sid, row));
                        } else {
                            self.goal_promoting_id = None;
                        }
                        cx.notify();
                    } else if let Some(sid) = self.selected.clone() {
                        self.goal_promoting_id = None;
                        self.is_running = true;
                        let _ = self
                            .cmd_tx
                            .send(UiCmd::GoalQueuePromotePrompt(sid, row.objective.clone()));
                        cx.notify();
                    } else {
                        self.goal_promoting_id = None;
                    }
                }
                BackendMsg::GoalPromoteDone => {
                    self.goal_promoting_id = None;
                    self.goal_promote_confirm_id = None;
                    cx.notify();
                }
                BackendMsg::Warnings(warnings) => {
                    self.session_warnings = warnings.clone();
                    if let Some(sid) = self.selected.clone() {
                        let locale = self.locale();
                        let label = t(locale, "warnings.noteLabel").to_string();
                        let err_label = t(locale, "warnings.errorLabel");
                        let new_messages: Vec<String> = {
                            let shown = self
                                .shown_session_warning_keys
                                .entry(sid.clone())
                                .or_default();
                            warnings
                                .iter()
                                .filter(|m| shown.insert((*m).clone()))
                                .cloned()
                                .collect()
                        };
                        for message in &new_messages {
                            let severity = if is_error_warning_text(message, err_label) {
                                "error"
                            } else {
                                "warning"
                            };
                            let title = format!("{label}: {message}");
                            let key = warning_key_for(severity, &title, "", &[], &None);
                            self.push_warning_notice(WarningNotice {
                                severity: severity.to_string(),
                                title,
                                message: String::new(),
                                details: Vec::new(),
                                copy_link: None,
                                position: "bottom-right".to_string(),
                                persistent: false,
                                key,
                            });
                        }
                    }
                }
                BackendMsg::Operations(operations) => {
                    self.operations = operations;
                }
                BackendMsg::PredictionReady(prediction, prediction_id, session_id) => {
                    let is_selected = self.selected.as_deref() == Some(session_id.as_str());
                    if prediction.is_some() && is_selected {
                        if self.prediction_accept_pending && self.can_use_prompt_prediction(cx) {
                            self.prediction_accept_pending = false;
                            let text = prediction.unwrap_or_default();
                            self.agent_prefill_pending
                                .push((self.input.clone(), text));
                        } else {
                            self.prediction = prediction;
                            self.active_prediction_id = Some(prediction_id);
                            self.active_prediction_session = Some(session_id);
                        }
                    } else {
                        if prediction.is_some() {
                            let _ = self.cmd_tx.send(UiCmd::CancelPrediction(
                                session_id.clone(),
                                prediction_id,
                                "stale_session".to_string(),
                            ));
                        }
                        if self.active_prediction_session.as_deref() == Some(session_id.as_str())
                        {
                            self.prediction = None;
                            self.active_prediction_id = None;
                            self.active_prediction_session = None;
                            self.prediction_accept_pending = false;
                        }
                    }
                }
                BackendMsg::MetaInfo(data) => {
                    if self.meta_show_version {
                        self.meta_show_version = false;
                        let version = data
                            .get("server_version")
                            .or_else(|| data.get("version"))
                            .and_then(Value::as_str)
                            .unwrap_or("unknown");
                        let backend = data
                            .get("backend")
                            .or_else(|| data.get("product"))
                            .and_then(Value::as_str)
                            .unwrap_or("backend");
                        self.status = t(self.locale(), "commands.version.summary")
                            .replace("{serverVersion}", version)
                            .replace("{backend}", backend);
                    }
                    self.meta_info = Some(data.clone());
                    if let Some(status) = data
                        .get("managedProvider")
                        .or_else(|| data.get("managed_provider"))
                        .and_then(|m| m.get("status"))
                        .and_then(Value::as_str)
                    {
                        let authed = status == "authenticated";
                        let was = self.auth_signed_in;
                        self.auth_signed_in = Some(authed);
                        if !authed && was == Some(true) {
                            self.auth_nickname = String::new();
                            self.auth_level_name = String::new();
                            self.auth_avatar = String::new();
                            self.auth_workspace_name = String::new();
                            self.auth_is_free = false;
                            self.native_feedback.observe_local_account(None);
                            self.fb_popover = None;
                            self.last_feedback_id = None;
                            self.managed_clear_workspace_state();
                        }
                    }
                    let _ = self.cmd_tx.send(UiCmd::FetchUserInfo);
                    if self.auth_signed_in == Some(true) && !self.managed_workspaces_loaded {
                        self.managed_workspaces_loading = true;
                        let _ = self.cmd_tx.send(UiCmd::FetchManagedWorkspaces);
                    }
                }
                BackendMsg::UserInfoReady(info, revoked, status, error_code) => {
                    if revoked || managed_ws_is_revoked(&error_code) {
                        self.membership_revoked_open = true;
                    }
                    if info.is_some() || self.auth_signed_in == Some(true) {
                        if let Some(info) = info {
                            let src = info.get("userInfo").unwrap_or(&info);
                            if let Some(user_id) = src.get("userId").or_else(|| src.get("user_id")).and_then(Value::as_str) {
                                if self.native_feedback.observe_local_account(Some(user_id)) {
                                    self.fb_popover = None;
                                    self.last_feedback_id = None;
                                }
                            }
                            self.auth_signed_in = Some(true);
                            let user_level =
                                src.get("user_level").or_else(|| src.get("userLevel")).and_then(Value::as_i64).unwrap_or(0);
                            let goods_version = src
                                .get("goods_version")
                                .or_else(|| src.get("goodsVersion"))
                                .and_then(Value::as_i64)
                                .unwrap_or(0);
                            self.auth_is_free =
                                user_level <= if goods_version == 2 { 15 } else { 10 };
                            self.auth_nickname = src
                                .get("nickname")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .trim()
                                .to_string();
                            self.auth_level_name = src
                                .get("userLevelName")
                                .or_else(|| src.get("user_level_name"))
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .trim()
                                .to_string();
                            self.auth_avatar = src
                                .get("avatar")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .trim()
                                .to_string();
                            self.auth_workspace_name = src
                                .get("workspaceName")
                                .or_else(|| src.get("workspace_name"))
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .trim()
                                .to_string();
                            self.managed_normalize_nickname();
                        } else {
                            self.auth_nickname = String::new();
                            self.auth_level_name = String::new();
                            self.auth_avatar = String::new();
                            self.auth_workspace_name = String::new();
                            self.auth_is_free = status == Some(402);
                        }
                    } else if self.auth_signed_in.is_none() {
                        self.auth_signed_in = Some(false);
                    }
                    cx.notify();
                }
                BackendMsg::ManagedWorkspacesReady(rows, error, revoked) => {
                    self.managed_workspaces_loading = false;
                    if self.auth_signed_in == Some(true) && self.managed_switching_key.is_none() {
                        if let Some(msg) = error {
                            self.managed_workspaces_error = Some(msg);
                        } else {
                            self.managed_workspaces = rows;
                            self.managed_workspaces_loaded = true;
                            self.managed_workspaces_error = None;
                            self.managed_normalize_nickname();
                            let cur = self.managed_current_key();
                            if let Some(cur) = cur {
                                let cur = cur.clone();
                                self.managed_record_recent(Some(&cur));
                            }
                        }
                    }
                    if revoked {
                        self.membership_revoked_open = true;
                    }
                    cx.notify();
                }
                BackendMsg::ManagedWorkspaceSwitched(key, warning, target) => {
                    self.user_menu_usage.invalidate_usage();
                    self.user_menu_submenu = false;
                    let prev_current = self.managed_current_key();
                    let echoed_key = managed_ws_target_key(&target);
                    let target_key = if echoed_key.is_empty() { key.clone() } else { echoed_key };
                    if !self.managed_workspaces.is_empty() {
                        let has_target = self
                            .managed_workspaces
                            .iter()
                            .any(|w| w.key == target_key);
                        if has_target {
                            for w in &mut self.managed_workspaces {
                                w.current = w.key == target_key;
                            }
                        } else {
                            self.managed_workspaces = Vec::new();
                            self.managed_workspaces_loaded = false;
                        }
                    }
                    if target_key == "personal" {
                        self.auth_workspace_name = String::new();
                    } else if let Some(n) = self
                        .managed_workspaces
                        .iter()
                        .find(|w| w.key == target_key)
                        .map(|w| w.name.clone())
                    {
                        self.auth_workspace_name = n;
                    }
                    if let Some(pk) = prev_current.clone() {
                        self.managed_record_recent(Some(&pk));
                    }
                    self.managed_record_recent(Some(&target_key));
                    self.managed_workspaces_error = None;
                    if self.managed_switching_key.as_deref() == Some(key.as_str()) {
                        self.managed_switching_key = None;
                    }
                    let _ = self.cmd_tx.send(UiCmd::FetchUserInfo);
                    let _ = self.cmd_tx.send(UiCmd::FetchManagedWorkspaces);
                    self.managed_workspaces_loading = true;
                    let name = self
                        .managed_workspaces
                        .iter()
                        .find(|w| w.key == target_key)
                        .map(|w| w.name.clone());
                    let mut msg = match name {
                        Some(n) => t(self.locale(), "account.switch_success_toast")
                            .replace("{name}", &n),
                        None => t(self.locale(), "account.switch_success_toast")
                            .replace("{name}", ""),
                    };
                    if let Some(w) = warning {
                        if !w.is_empty() {
                            msg.push(' ');
                            msg.push_str(&w);
                        }
                    }
                    self.status = msg;
                    self.show_user_menu = false;
                    self.mobile_close_sheets();
                    cx.notify();
                }
                BackendMsg::ManagedWorkspaceSwitchFailed(error_code, message, _status) => {
                    let code = error_code.clone().unwrap_or_default();
                    self.managed_switching_key = None;
                    if managed_ws_is_revoked(&code) {
                        self.membership_revoked_open = true;
                    } else if code == "business_workspace_disabled" {
                        self.status = format!(
                            "{} {}",
                            t(self.locale(), "account.workspace_disabled_title"),
                            t(self.locale(), "account.workspace_disabled_hint")
                        );
                    } else {
                        let mut msg =
                            t(self.locale(), "account.switch_failed_title").to_string();
                        if let Some(m) = &message {
                            if !m.is_empty() {
                                msg.push_str(": ");
                                msg.push_str(m);
                            }
                        }
                        self.status = msg;
                    }
                    let _ = self.cmd_tx.send(UiCmd::FetchManagedWorkspaces);
                    self.managed_workspaces_loading = true;
                    cx.notify();
                }
                BackendMsg::PluginCommands(rows) => {
                    self.plugin_commands = rows;
                }
                BackendMsg::FeedbackCreated(request, fid) => {
                    if self.native_feedback.created(&request, fid, std::time::Instant::now())
                        && matches!(request.target, NativeFeedbackTarget::Global { .. }) {
                        self.last_feedback_id = Some(fid);
                    }
                }
                BackendMsg::FeedbackUpdated(request, cancelled) => {
                    if self.native_feedback.updated(&request, cancelled, std::time::Instant::now())
                        && self.native_feedback.popover.as_ref() == Some(&request.target) {
                        self.native_feedback.popover = None;
                        self.fb_popover = None;
                        self.fb_reasons.clear();
                    }
                }
                BackendMsg::FeedbackFailed(request, previous_cancelled, error) => {
                    self.native_feedback_failed(&request, previous_cancelled, error);
                }
                BackendMsg::ContextItemDetail(data) => {
                    self.context_detail = Some(data);
                }
                BackendMsg::SessionMcpList(rows) => {
                    self.session_mcp = rows;
                }
                BackendMsg::SessionMcpDetail(data) => {
                    self.session_mcp_detail = Some(data);
                }
                BackendMsg::CronTasks(tasks) => {
                    self.cron_tasks = tasks;
                    self.cron_draft_backup = None;
                }
                BackendMsg::SpecData(data) => {
                    self.spec_data = Some(data);
                }
                BackendMsg::EnvData(data) => {
                    self.env_data = Some(data);
                }
                BackendMsg::Children(rows) => {
                    self.children = rows;
                }
                BackendMsg::ImportCandidates(rows) => {
                    self.import_candidates = rows;
                }
                BackendMsg::Worktrees(ws_id, rows, meta) => {
                    self.worktrees_ws = Some(ws_id);
                    self.worktrees = rows;
                    self.wt_listing_meta = Some(meta);
                }
                BackendMsg::WorktreeRemovalCheck(check) => {
                    self.wt_pending_removal = Some(check);
                    self.wt_discard_all = false;
                    self.wt_force = false;
                    cx.notify();
                }
                BackendMsg::WorktreeMoved(sid) => {
                    self.wt_pending_removal = None;
                    if self.selected.as_deref() == Some(sid.as_str()) {
                        self.open_session(sid, cx);
                    }
                    cx.notify();
                }
                BackendMsg::TurnChanges(rows, unrecorded) => {
                    self.turn_changes = rows;
                    self.turn_changes_unrecorded = unrecorded;
                }
                BackendMsg::TurnFiles(turn_number, rows) => {
                    self.turn_files.insert(turn_number, rows);
                }
                BackendMsg::FsListData(path, rows, truncated) => {
                    let key = PathBuf::from(&path);
                    self.files_children.insert(key, rows);
                    if truncated {
                        self.status = "文件列表已截断（仅显示部分内容）".into();
                    }
                }
                BackendMsg::FsPreviewData(path, content, encoding, mime, is_binary, size, truncated) => {
                    let pbuf = PathBuf::from(&path);
                    self.preview_text = content.clone();
                    self.preview_truncated = if truncated && size > 0 {
                        Some((content.len() as u64, size))
                    } else {
                        None
                    };
                    let lower_path = path.to_lowercase();
                    self.preview_kind = Some(
                        if mime == "application/pdf" || lower_path.ends_with(".pdf") {
                            PreviewKind::Pdf
                        } else if is_binary || encoding == "base64" {
                            match decode_image_to_cache(&content, &path) {
                                Some(p) => PreviewKind::ImageFile(p),
                                None => PreviewKind::Binary,
                            }
                        } else if mime.contains("json") || lower_path.ends_with(".json") {
                            PreviewKind::Json(pretty_json(&content))
                        } else if mime.contains("csv") || lower_path.ends_with(".csv") {
                            PreviewKind::Csv(content)
                        } else if mime.contains("html")
                            || lower_path.ends_with(".html")
                            || lower_path.ends_with(".htm")
                        {
                            PreviewKind::Html(content)
                        } else if mime.contains("markdown") || lower_path.ends_with(".md") {
                            PreviewKind::Markdown(content)
                        } else {
                            PreviewKind::Text(content)
                        },
                    );
                    self.preview_path = Some(pbuf);
                }
                BackendMsg::FsSearchHits(hits) => {
                    self.files_search_hits = hits;
                    self.files_grep_hits.clear();
                }
                BackendMsg::FsGrepHits(rows) => {
                    self.files_grep_hits = rows;
                    self.files_search_hits.clear();
                }
                BackendMsg::GitStatusData(branch, ahead, behind, additions, deletions, rows) => {
                    self.git_branch = branch;
                    self.git_ahead = ahead;
                    self.git_behind = behind;
                    self.git_additions = additions;
                    self.git_deletions = deletions;
                    self.changes = rows;
                    self.changes_loading = false;
                    self.changes_error = None;
                }
                BackendMsg::PullRequestData(label, url) => {
                    self.git_pr_label = label;
                    self.git_pr_url = url;
                }
                BackendMsg::TurnDiffData(path, start, end) => {
                    if self.turn_diff_path.is_empty() || self.turn_diff_path == path {
                        self.turn_diff_rows = diff_lines(&start, &end);
                        self.turn_diff_start = start;
                        self.turn_diff_end = end;
                        self.turn_diff_ready = true;
                    }
                }
                BackendMsg::GitBranches(root, value) => {
                    self.wt_branches_root = root.clone();
                    self.wt_branches = Some(value.clone());
                    let prefs = read_local_json_for_init();
                    let branches: Vec<String> = value
                        .get("branches")
                        .and_then(Value::as_array)
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|b| b.get("name").and_then(Value::as_str).map(|s| s.to_string()))
                                .collect()
                        })
                        .unwrap_or_default();
                    if let Some(pref) = prefs
                        .get("worktreeSourceByRoot")
                        .and_then(|m| m.get(&root))
                    {
                        if let Some(branch) = pref.get("branch").and_then(Value::as_str) {
                            if branches.iter().any(|b| b == branch) {
                                self.wt_branch_pick = Some(branch.to_string());
                                self.wt_include_local = pref
                                    .get("includeLocalChanges")
                                    .and_then(Value::as_bool)
                                    .unwrap_or(false)
                                    && self.wt_can_include(branch);
                            }
                        }
                    }
                    if let Some(use_remote) = prefs
                        .get("worktreeUseRemoteByRoot")
                        .and_then(|m| m.get(&root))
                        .and_then(Value::as_bool)
                    {
                        self.wt_use_remote = use_remote;
                    }
                }
                BackendMsg::WorktreeActionDone => {
                    self.wt_card_busy = None;
                }
                BackendMsg::WorktreeInspect(data) => {
                    self.wt_inspect = Some(data);
                }
                BackendMsg::PluginUpdates(data) => {
                    self.plugin_updates_busy = false;
                    let updates: Vec<Value> = data
                        .get("updates")
                        .and_then(Value::as_array)
                        .cloned()
                        .unwrap_or_default();
                    let available = updates
                        .iter()
                        .filter(|u| u.get("updateAvailable").and_then(Value::as_bool) == Some(true))
                        .count();
                    self.plugin_updates = updates.clone();
                    if available > 0 {
                        self.status = t(self.locale(), "pl.updates_found")
                            .replace("{count}", &available.to_string());
                    } else if let Some(failed) = updates.iter().find(|u| {
                        u.get("checkFailed").and_then(Value::as_bool) == Some(true)
                    }) {
                        let message = failed
                            .get("errorMessage")
                            .and_then(Value::as_str)
                            .unwrap_or("");
                        self.status =
                            t(self.locale(), "pl.updates_error").replace("{message}", message);
                    } else if data.get("error").is_some() {
                        self.status = format!(
                            "检查更新失败: {}",
                            data.get("error").and_then(Value::as_str).unwrap_or("")
                        );
                    } else {
                        self.status = t(self.locale(), "pl.up_to_date").to_string();
                    }
                    cx.notify();
                }
                BackendMsg::PluginInfo(data) => {
                    self.plugin_info_busy = None;
                    if data.get("error").is_none() {
                        self.plugin_info = Some(data.clone());
                    }
                    if let Some(pending) = self.plugin_authorize_pending.take() {
                        if Self::settings_pick(&data, &["id", "plugin_id"]) == pending {
                            let first_remote = data
                                .get("mcpServers")
                                .and_then(Value::as_array)
                                .and_then(|servers| {
                                    servers.iter().find(|s| {
                                        s.get("enabled").and_then(Value::as_bool).unwrap_or(true)
                                            && {
                                                let t = Self::settings_pick(s, &["transport"]);
                                                !t.is_empty() && t != "stdio"
                                            }
                                    })
                                })
                                .map(|s| Self::settings_pick(s, &["name"]));
                            if let Some(sname) = first_remote {
                                if !sname.is_empty() {
                                    self.settings_act(
                                        "mcp",
                                        "POST",
                                        "/api/v1/mcp/auth:begin".into(),
                                        Some(json!({
                                            "source": "plugin",
                                            "pluginId": pending,
                                            "serverName": sname,
                                        })),
                                        cx,
                                    );
                                }
                            }
                        }
                    }
                    cx.notify();
                }
                BackendMsg::PluginMarketplace(value) => {
                    let entry = self
                        .settings_data
                        .entry("plugins".to_string())
                        .or_insert_with(|| json!({}));
                    if let Some(obj) = entry.as_object_mut() {
                        obj.insert("marketplace".to_string(), value);
                    }
                    cx.notify();
                }
                BackendMsg::WorktreeBatchResult(failures, list) => {
                    self.wt_failed = failures;
                    self.wt_batch_mode = false;
                    self.wt_selected.clear();
                    self.wt_confirm_paths.clear();
                    self.wt_m_inspect = None;
                    self.settings_data
                        .insert("worktrees".to_string(), json!({ "list": list }));
                    cx.notify();
                }
                BackendMsg::OpenBrowserUrl(url) => {
                    match normalize_browser_address(&url) {
                        Ok(norm) => {
                            let ix = self.browser_active_tab;
                            if ix < self.browser_tabs.len() {
                                if let Some(tab) = self.browser_tabs.get_mut(ix) {
                                    tab.url = norm.clone();
                                    tab.generation += 1;
                                    tab.title_cache.clear();
                                }
                                if let Some(wv) =
                                    self.browser_tabs.get(ix).and_then(|t| t.view.clone())
                                {
                                    wv.update(cx, |wv, _cx| wv.load_url(&norm));
                                }
                                self.browser_sync_active();
                                self.panel_open = true;
                                self.panel_page = PanelPage::Browser;
                            } else {
                                self.status = "无可用浏览器标签".into();
                            }
                        }
                        Err(e) => {
                            self.status = e;
                        }
                    }
                    cx.notify();
                }
                BackendMsg::ClientConfig(name, config) => {
                    match name.as_str() {
                        "effort_switch_confirm" => {
                            crate::packages::app_client::src::stores::effort_switch::effort_switch_store().lock().unwrap_or_else(|error| error.into_inner()).config.accept_value(
                                (!config.is_null()).then(|| crate::packages::app_core::src::lib::effort_switch::parse_effort_switch_config(Some(&config))));
                            self.cc_effort_descs = Some(normalize_effort_descs(&config));
                        }
                        "model_switch_confirm" => {
                            crate::packages::app_client::src::stores::model_switch_confirm::model_switch_confirm_store().lock().unwrap_or_else(|error| error.into_inner()).config.accept_value(
                                (!config.is_null()).then(|| crate::packages::app_core::src::lib::model_switch_confirm::parse_model_switch_confirm_config(Some(&config))));
                            self.cc_model_switch = Some(normalize_model_switch(&config));
                        }
                        "estimated_cache_duration" => {
                            self.cc_cache_fetching = false;
                            self.cc_cache_at = Some(std::time::Instant::now());
                            if valid_cache_hint_config(&config) {
                                self.cc_cache_hint = Some(config);
                            }
                        }
                        "client_upgrade_policy" => {
                            let current = env!("CARGO_PKG_VERSION");
                            let supported =
                                !current.starts_with("0.") && !current.contains("-preview.");
                            if supported {
                                let min = config
                                    .get("desktop_min_version")
                                    .or_else(|| config.get("desktopMinVersion"))
                                    .and_then(Value::as_str)
                                    .unwrap_or("")
                                    .to_string();
                                if semver_valid(&min).is_some()
                                    && semver_lt(current, &min) == Some(true)
                                {
                                    self.fu_pending = Some((
                                        min,
                                        std::time::Instant::now()
                                            + std::time::Duration::from_secs(10),
                                    ));
                                }
                            }
                        }
                        _ => {}
                    }
                    cx.notify();
                }
                BackendMsg::ResourceConfigItem(name, item) => {
                    self.announcement_on_resource_item(&name, item, cx);
                }
                BackendMsg::ResourceConfigShown(name, id, ok) => {
                    self.announcement_on_shown_result(&name, &id, ok, cx);
                }
                BackendMsg::WorktreeLookup(path, data) => {
                    let normalize_key = |p: &str| -> String {
                        p.replace('\\', "/")
                            .trim_end_matches('/')
                            .to_lowercase()
                    };
                    let wt = data.get("worktree").cloned().unwrap_or(Value::Null);
                    let workspace = wt.get("workspace").cloned().unwrap_or(Value::Null);
                    let existing_root = workspace
                        .get("root")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    if workspace.is_object()
                        && !existing_root.is_empty()
                        && normalize_key(&existing_root) != normalize_key(&path)
                    {
                        let project = workspace
                            .get("name")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        self.wl_pending = Some(WlPending {
                            existing_id: workspace
                                .get("id")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string(),
                            branch: wt
                                .get("branch")
                                .and_then(Value::as_str)
                                .filter(|s| !s.is_empty())
                                .map(|s| s.to_string()),
                            session_count: wt
                                .get("session_count")
                                .and_then(Value::as_i64)
                                .unwrap_or(0),
                            project,
                            path: path.clone(),
                        });
                    } else {
                        self.settings_act(
                            "workspaces",
                            "POST",
                            "/api/v1/workspaces".into(),
                            Some(json!({ "root": path })),
                            cx,
                        );
                    }
                    cx.notify();
                }
                BackendMsg::UiPrefLoaded(outcome) => {
                    self.ui_pref_on_loaded(outcome, cx);
                }
                BackendMsg::UiPrefPatchDone(ops, result) => {
                    self.ui_pref_on_patch_done(ops, result, cx);
                }
                BackendMsg::ConfigModels(data) => {
                    if let Ok(config) = crate::packages::app_core::src::api::daemon::mappers::to_app_config_value(&data) {
                        crate::packages::app_client::src::stores::config::config_store().borrow_mut().config = Some(config);
                    }
                    self.cc_config_models = data
                        .get("models")
                        .cloned()
                        .unwrap_or_else(|| json!({}));
                    self.cc_default_model = data
                        .get("default_model")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    cx.notify();
                }
                BackendMsg::FsBrowseData(data) => {
                    self.fs_browse = Some(data);
                }
                BackendMsg::FsHomeData(data) => {
                    self.fs_home_recent = data
                        .get("recent_roots")
                        .and_then(Value::as_array)
                        .map(|arr| arr.iter().filter_map(|v| v.as_str().map(|x| x.to_string())).collect())
                        .unwrap_or_default();
                }
                BackendMsg::HostFileContent(path, text, etag) => {
                    let _ = path;
                    if self.agents_md_dirty {
                        self.status =
                            "主机文件内容已变化，但你有未保存的编辑，已保留未覆盖（保存可能冲突，请重新打开核对）"
                                .into();
                    } else {
                        self.agents_md_line_ending = {
                            let bytes = text.as_bytes();
                            match bytes.iter().position(|b| *b == b'\r' || *b == b'\n') {
                                Some(i) if bytes[i] == b'\r' => {
                                    if bytes.get(i + 1) == Some(&b'\n') {
                                        "\r\n".to_string()
                                    } else {
                                        "\r".to_string()
                                    }
                                }
                                _ => "\n".to_string(),
                            }
                        };
                        self.agents_md_discard_pending = false;
                        let text = text.replace("\r\n", "\n").replace('\r', "\n");
                        self.agents_md_text = Some(text.clone());
                        self.agents_md_etag = etag;
                        self.agent_prefill_pending.push((self.agents_md_in.clone(), text));
                    }
                }
                BackendMsg::HostFileSaved(revision, saved_text) => {
                    if !revision.is_empty() {
                        self.agents_md_etag = revision;
                    }
                    self.agents_md_discard_pending = false;
                    let current = self.agents_md_in.read(cx).value().to_string();
                    if current == saved_text {
                        self.agents_md_dirty = false;
                        self.agents_md_text = Some(saved_text);
                    }
                }
                BackendMsg::FsFailed(msg) => {
                    self.status = msg;
                    if self.files_root.as_deref() == Some(Path::new(".")) {
                        if let Some(root) = self.session_files_root() {
                            let kids = load_dir_entries(&root);
                            self.files_root = Some(root.clone());
                            self.files_children.insert(root, kids);
                        }
                    }
                }
                BackendMsg::RemoteConflict(holder) => {
                    self.remote_conflict = Some(holder);
                    self.status = "远程控制已被其他进程占用".into();
                }
                BackendMsg::FetchedProviderModels(ids, fetch_gen) => {
                    if fetch_gen != self.provider_models_gen {
                        self.status = "模型列表已过期（配置已变更），已丢弃".into();
                    } else {
                    let current = self.provider_models_in.read(cx).value().to_string();
                    let mut merged: Vec<String> = current
                        .split(',')
                        .map(|x| x.trim().to_string())
                        .filter(|x| !x.is_empty())
                        .collect();
                    let mut added = 0usize;
                    for mid in ids {
                        if !merged.contains(&mid) {
                            merged.push(mid);
                            added += 1;
                        }
                    }
                    self.agent_prefill_pending
                        .push((self.provider_models_in.clone(), merged.join(",")));
                    self.status = tr_fmt_named(self.locale(), "已拉取模型列表，新增 {added} 个", &[("added", (added).to_string())]);
                    }
                }
                BackendMsg::SideSent => {
                    self.agent_prefill_pending
                        .push((self.side_input.clone(), String::new()));
                    self.side_sending = false;
                    self.side_inflight_attachments.clear();
                    self.side_inflight_skills.clear();
                    self.side_error = None;
                    self.side_last_failed_text.clear();
                }
                BackendMsg::MediaReady(id, path) => {
                    self.media_fetching.remove(&id);
                    self.media_cache.insert(id, path);
                }
                BackendMsg::RatingOffer(session_id, offer) => {
                    if let Some(app) = offer {
                        if self.selected.as_deref() == Some(session_id.as_str())
                            && self.window_focused
                            && !self.is_running
                            && self.pending.is_none()
                            && self.rating.is_none()
                        {
                            let appearance_id =
                                app.get("id").and_then(Value::as_str).unwrap_or("").to_string();
                            let survey = app
                                .get("survey")
                                .and_then(Value::as_str)
                                .unwrap_or("session")
                                .to_string();
                            if !appearance_id.is_empty() {
                                self.rating = Some(RatingPhase::Open {
                                    appearance_id: appearance_id.clone(),
                                    survey,
                                });
                                let _ = self.cmd_tx.send(UiCmd::RateReport(
                                    session_id,
                                    json!({ "op": "shown", "appearance_id": appearance_id }),
                                ));
                            }
                        }
                    }
                }
                BackendMsg::RatingRespondDue(gen) => {
                    if let Some(RatingPhase::Pending {
                        appearance_id,
                        response,
                        ..
                    }) = &self.rating
                    {
                        if gen == match &self.rating {
                            Some(RatingPhase::Pending { gen: g, .. }) => *g,
                            _ => u64::MAX,
                        } {
                            if let Some(sid) = self.selected.clone() {
                                let _ = self.cmd_tx.send(UiCmd::RateReport(
                                    sid,
                                    json!({
                                        "op": "respond",
                                        "appearance_id": appearance_id.clone(),
                                        "response": response.clone(),
                                    }),
                                ));
                            }
                            self.rating = Some(RatingPhase::Thanks {
                                appearance_id: appearance_id.clone(),
                                gen,
                            });
                            let _ = self.cmd_tx.send(UiCmd::RateDelayClose(gen));
                        }
                    }
                }
                BackendMsg::RatingClosed(gen) => {
                    if let Some(RatingPhase::Thanks { gen: g, .. }) = &self.rating {
                        if *g == gen {
                            self.rating = None;
                        }
                    }
                }
                BackendMsg::RatingThanks(gen) => {
                    if let Some(RatingPhase::Thanks { gen: g, .. }) = &self.rating {
                        if *g == gen {
                            self.rating = None;
                        }
                    }
                }
                BackendMsg::HelloWorldData(data) => {
                    self.hello_data = Some(data);
                }
                BackendMsg::TowerData(data) => {
                    if self.tower_status_pending {
                        self.tower_status_pending = false;
                        let status = Self::settings_scalar_rows(&data)
                            .into_iter()
                            .next()
                            .map(|(k, v)| format!("{k}: {v}"))
                            .unwrap_or_else(|| "Tower 状态不可用".to_string());
                        self.status = status;
                    }
                    self.tower_data = Some(data);
                }
                BackendMsg::OptimizedPrompt(seq, session_id, text) => {
                    self.prompt_optimize.receive(self.selected.as_deref(), seq, &session_id, Ok(text));
                }
                BackendMsg::OptimizeFailed(seq, session_id, msg) => {
                    if self.prompt_optimize.receive(self.selected.as_deref(), seq, &session_id, Err(msg.clone())) {
                        self.status = msg;
                    }
                }
                BackendMsg::ComposerSkills(rows) => {
                    self.composer_skills = rows;
                }
                BackendMsg::SuperSnapshot(data) => {
                    // Attention diff: new attention_ids since last snapshot (baseline first frame silent).
                    let current_attention: Vec<(String, String)> = data
                        .get("tickets")
                        .and_then(Value::as_array)
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|t| {
                                    let aid = t.get("attention_id").and_then(Value::as_str)?;
                                    let title = t
                                        .get("attention_question")
                                        .or_else(|| t.get("title"))
                                        .and_then(Value::as_str)
                                        .unwrap_or("")
                                        .to_string();
                                    Some((aid.to_string(), title))
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    let is_baseline = self.super_snapshot.is_none();
                    for (aid, title) in &current_attention {
                        if !is_baseline && !self.super_seen_attention.contains(aid) {
                            self.super_attentions.push(if title.is_empty() {
                                aid.clone()
                            } else {
                                title.clone()
                            });
                        }
                    }
                    if self.super_attentions.len() > 20 {
                        let excess = self.super_attentions.len() - 20;
                        self.super_attentions.drain(0..excess);
                    }
                    self.super_seen_attention =
                        current_attention.iter().map(|(a, _)| a.clone()).collect();
                    self.super_snapshot = Some(data);
                }
                BackendMsg::SuperUnavailable => {
                    self.super_unavailable = true;
                    self.super_events_started = false;
                    self.super_snapshot = None;
                }
                BackendMsg::SuperEvals(data) => {
                    self.super_evals = Some(data);
                }
                BackendMsg::WorkspaceSkills(ws_id, rows) => {
                    self.ws_skills_ws = Some(ws_id);
                    self.ws_skills = rows;
                }
                BackendMsg::WorkspaceTrust(reply) => {
                    let accepted = self.workspace_trust.settle(&reply);
                    let key = self.workspace_trust.key(&reply.request.target);
                    if accepted && reply.result == Ok(true)
                        && self.active_trust_key().as_deref() == Some(key.as_str())
                    {
                        self.trust_gate_open = false;
                    }
                }
                BackendMsg::SuperAttention(data) => {
                    let label = Self::settings_pick(&data, &["title", "message", "id", "ticket_id"]);
                    let text = if label.is_empty() {
                        "超级智能体注意力事件".to_string()
                    } else {
                        label
                    };
                    self.super_attentions.push(text);
                    if self.super_attentions.len() > 20 {
                        self.super_attentions.remove(0);
                    }
                }
                BackendMsg::MediaFailed(msg) => {
                    let id = msg.split(':').next().unwrap_or("").to_string();
                    let key = if id.is_empty() { msg.clone() } else { id };
                    self.media_fetching.remove(&key);
                    self.media_failed.insert(key);
                }
                BackendMsg::SessionAdminPage(request, result) => {
                    self.session_admin_live.bind(&self.backend);
                    if self.session_admin_live.receive_page(&request, result) { self.session_admin_fetch(cx); }
                }
                BackendMsg::SessionAdminIds(request, result) => {
                    self.session_admin_live.bind(&self.backend);
                    self.session_admin_live.receive_ids(&request, result);
                }
                BackendMsg::SessionAdminAction(request, result) => {
                    self.session_admin_live.bind(&self.backend);
                    if self.session_admin_live.receive_action(&request, result) { self.session_admin_fetch(cx); }
                }
                BackendMsg::SettingsData(section, data) => {
                    if self.receive_user_menu_usage(&section, Ok(data.clone())) { continue; }
                    self.settings_loading = false;
                    if section == "remote" {
                        self.remote_conflict = None;
                        let en_now = data
                            .get("status")
                            .and_then(|st| st.get("enabled"))
                            .and_then(Value::as_bool)
                            .unwrap_or(false);
                        if en_now != self.last_remote_enabled {
                            self.last_remote_enabled = en_now;
                            self.save_ui_state();
                        }
                    }
                    if let Some(pid) = section.strip_prefix("provider_detail:") {
                        let pid_owned = pid.to_string();
                        let dname = data
                            .get("display_name")
                            .and_then(Value::as_str)
                            .unwrap_or_else(|| pid_owned.as_str())
                            .to_string();
                        let ptype = data.get("type").and_then(Value::as_str).unwrap_or("").to_string();
                        let purl = data.get("base_url").and_then(Value::as_str).unwrap_or("").to_string();
                        let models_csv = data
                            .get("models")
                            .and_then(Value::as_array)
                            .map(|arr| {
                                arr.iter()
                                    .filter_map(|m| {
                                        m.get("model")
                                            .or_else(|| m.get("id"))
                                            .and_then(Value::as_str)
                                            .map(|s| s.to_string())
                                    })
                                    .collect::<Vec<_>>()
                                    .join(",")
                            })
                            .unwrap_or_default();
                        self.provider_editing = Some(pid_owned.clone());
                        self.provider_edit_had_key = false;
                        self.provider_edit_had_headers = false;
                        self.provider_edit_had_env = false;
                        self.provider_edit_had_default = false;
                        self.provider_prefill_pending = Some((
                            pid_owned.clone(),
                            dname,
                            ptype,
                            purl,
                            models_csv,
                        ));
                        if let Some(k) = data.get("api_key").and_then(Value::as_str) {
                            if !k.is_empty() {
                                self.provider_edit_had_key = true;
                                self.provider_extra_prefill
                                    .push((self.provider_key_in.clone(), k.to_string()));
                            }
                        }
                        let key_env = data.get("api_key_env").and_then(Value::as_str).unwrap_or("").to_string();
                        if !key_env.is_empty() {
                            self.provider_extra_prefill.push((self.provider_key_env_in.clone(), key_env));
                        }
                        if let Some(dm) = data.get("default_model").and_then(Value::as_str) {
                            let dm_clean = dm.strip_prefix(&format!("{pid_owned}/")).unwrap_or(dm);
                            if !dm_clean.is_empty() {
                                self.provider_edit_had_default = true;
                                self.provider_extra_prefill
                                    .push((self.provider_default_model_in.clone(), dm_clean.to_string()));
                            }
                        }
                        let kv_lines = |v: &Value| -> String {
                            match v.as_object() {
                                Some(obj) => obj
                                    .iter()
                                    .filter_map(|(k, val)| {
                                        if k.contains(['=', '\n', '\r']) {
                                            return None;
                                        }
                                        let rendered = match val {
                                            Value::String(s) => {
                                                if s.contains(['\n', '\r']) {
                                                    return None;
                                                }
                                                s.clone()
                                            }
                                            other => other.to_string(),
                                        };
                                        Some(format!("{k}={rendered}"))
                                    })
                                    .collect::<Vec<_>>()
                                    .join("\n"),
                                None => String::new(),
                            }
                        };
                        if let Some(h) = data.get("custom_headers") {
                            let lines = kv_lines(h);
                            if !lines.is_empty() {
                                self.provider_edit_had_headers = true;
                                self.provider_extra_prefill.push((self.provider_headers_in.clone(), lines));
                            }
                        }
                        if let Some(e) = data.get("env") {
                            let lines = kv_lines(e);
                            if !lines.is_empty() {
                                self.provider_edit_had_env = true;
                                self.provider_extra_prefill.push((self.provider_env_in.clone(), lines));
                            }
                        }
                        if let Some(models_val) = data.get("models") {
                            if let Ok(pretty) = serde_json::to_string_pretty(models_val) {
                                self.provider_extra_prefill.push((self.provider_models_json_in.clone(), pretty));
                            }
                        }
                    }
                    if section == "shortcuts" {
                        if let Some(ov) = data.get("overrides").and_then(Value::as_object) {
                            self.shortcut_overrides = ov
                                .iter()
                                .map(|(k, v)| (k.clone(), v.as_str().map(|x| x.to_string())))
                                .collect();
                        }
                    }
                    if section == "lab" {
                        if let Some(po) = data.get("config").and_then(|c| c.get("prompt_optimizer")) {
                            let eff = po.get("effort").and_then(Value::as_str).unwrap_or("medium").to_string();
                            self.agent_prefill_pending
                                .push((self.optimizer_effort_in.clone(), eff));
                            let timeout = po.get("timeout_ms").and_then(Value::as_i64).unwrap_or(15000);
                            self.agent_prefill_pending
                                .push((self.optimizer_timeout_in.clone(), timeout.to_string()));
                        }
                    }
                    if section == "agent" {
                        if let Some(cfg) = data.get("config") {
                            let daemon_default = perm_mode_from_str(
                                cfg.get("default_permission_mode").and_then(Value::as_str),
                            );
                            self.perm_set_daemon_default(daemon_default);
                            let config_warnings: Vec<(Option<String>, String)> = cfg
                                .get("warnings")
                                .and_then(Value::as_array)
                                .map(|arr| {
                                    arr.iter()
                                        .filter_map(|w| {
                                            let message =
                                                w.get("message").and_then(Value::as_str)?;
                                            Some((
                                                w.get("domain")
                                                    .and_then(Value::as_str)
                                                    .map(|s| s.to_string()),
                                                message.to_string(),
                                            ))
                                        })
                                        .collect()
                                })
                                .unwrap_or_default();
                            self.push_config_warnings(&config_warnings);
                            let dm = cfg.get("default_model").and_then(Value::as_str).unwrap_or("").to_string();
                            if !dm.is_empty() {
                                self.agent_prefill_pending.push((self.agent_default_model_in.clone(), dm));
                            }
                            if let Some(sec) = cfg.get("secondary_model") {
                                let sm = sec
                                    .get("defaultModel")
                                    .or_else(|| sec.get("model"))
                                    .and_then(Value::as_str)
                                    .unwrap_or("")
                                    .to_string();
                                if !sm.is_empty() {
                                    self.agent_prefill_pending.push((self.secondary_model_in.clone(), sm));
                                }
                                let se = sec.get("defaultEffort").and_then(Value::as_str).unwrap_or("").to_string();
                                if !se.is_empty() {
                                    self.agent_prefill_pending.push((self.secondary_effort_in.clone(), se));
                                }
                            }
                            if self.tool_draft_dirty {
                                if let (Some(draft_en), Some(draft_dis)) = (
                                    self.tool_draft_enabled.clone(),
                                    self.tool_draft_disabled.clone(),
                                ) {
                                    let saved_tools = cfg.get("tools");
                                    let saved_undefined = !matches!(
                                        saved_tools.and_then(|t| t.get("enabled")),
                                        Some(Value::Array(_))
                                    );
                                    let mut saved_en: Vec<String> = saved_tools
                                        .and_then(|t| t.get("enabled"))
                                        .and_then(Value::as_array)
                                        .map(|a| {
                                            a.iter()
                                                .filter_map(|v| v.as_str().map(|s| s.to_string()))
                                                .collect()
                                        })
                                        .unwrap_or_default();
                                    let mut saved_dis: Vec<String> = saved_tools
                                        .and_then(|t| t.get("disabled"))
                                        .and_then(Value::as_array)
                                        .map(|a| {
                                            a.iter()
                                                .filter_map(|v| v.as_str().map(|s| s.to_string()))
                                                .collect()
                                        })
                                        .unwrap_or_default();
                                    saved_en.sort();
                                    saved_en.dedup();
                                    saved_dis.sort();
                                    saved_dis.dedup();
                                    let mut draft_en_sorted = draft_en.clone();
                                    draft_en_sorted.sort();
                                    draft_en_sorted.dedup();
                                    let mut draft_dis_sorted = draft_dis.clone();
                                    draft_dis_sorted.sort();
                                    draft_dis_sorted.dedup();
                                    let saved_sig = format!(
                                        "{}\u{1f}{}\u{1f}{}",
                                        if saved_undefined { "U" } else { "A" },
                                        saved_en.join("\u{1e}"),
                                        saved_dis.join("\u{1e}")
                                    );
                                    let draft_sig = format!(
                                        "{}\u{1f}{}\u{1f}{}",
                                        if self.tool_draft_enabled_undefined {
                                            "U"
                                        } else {
                                            "A"
                                        },
                                        draft_en_sorted.join("\u{1e}"),
                                        draft_dis_sorted.join("\u{1e}")
                                    );
                                    if saved_sig == draft_sig {
                                        self.tool_draft_dirty = false;
                                        self.tool_draft_seed = saved_sig;
                                        self.tool_draft_discard_pending = false;
                                    }
                                }
                            }
                            if let Some(adv) = cfg.get("advisor") {
                                let am = adv.get("model").and_then(Value::as_str).unwrap_or("").to_string();
                                if !am.is_empty() {
                                    self.agent_prefill_pending.push((self.advisor_model_in.clone(), am));
                                }
                                let ae = adv.get("effort").and_then(Value::as_str).unwrap_or("").to_string();
                                if !ae.is_empty() {
                                    self.agent_prefill_pending.push((self.advisor_effort_in.clone(), ae));
                                }
                            }
                        }
                    }
                    if section == "config" && self.config_json_in.read(cx).value().trim().is_empty() {
                        if let Ok(pretty) = serde_json::to_string_pretty(&data) {
                            self.config_prefill_pending = Some(pretty);
                        }
                    }
                    self.settings_fetch_failed.retain(|s| s != &section);
                    self.settings_data.insert(section, data);
                }
                BackendMsg::SettingsFailed(section, msg) => {
                    if self.receive_user_menu_usage(&section, Err(msg.clone())) { continue; }
                    self.settings_loading = false;
                    if section == "agent" {
                        if let Some(pending_id) = self.perm_settings_write_pending.take() {
                            self.perm_clear_daemon_default_write_initiated(pending_id);
                        }
                    }
                    if section == "plugins" {
                        self.plugin_custom_install_pending = false;
                        self.plugin_slash_toggle_pending = None;
                    }
                    if section == "account" {
                        self.logout_slash_pending = false;
                    }
                    if section == "account" {
                        if self.login_start_cancelled && self.login_start_inflight {
                            self.login_start_cancelled = false;
                            self.login_start_inflight = false;
                            if self.login_region_probe_started
                                && self.login_region_support.is_none()
                            {
                                self.login_region_support = Some("unsupported".into());
                            }
                        } else if self.login_region_probe_started
                            && self.login_region_support.is_none()
                        {
                            self.login_region_support = Some("unsupported".into());
                        } else if self.login_start_inflight
                            && msg.contains("api code 40001")
                            && self.login_start_with_region
                        {
                            self.login_start_with_region = false;
                            self.settings_act(
                                "account",
                                "POST",
                                "/api/v1/oauth/login".into(),
                                Some(json!({})),
                                cx,
                            );
                        } else if self.login_start_inflight {
                            self.login_start_inflight = false;
                            let starting = matches!(
                                self.login_flow
                                    .as_ref()
                                    .and_then(|f| f.get("status"))
                                    .and_then(Value::as_str),
                                Some("starting")
                            );
                            if starting {
                                if let Some(f) = self.login_flow.as_mut() {
                                    f["status"] = Value::String("error".into());
                                    f["error_message"] = Value::String(msg.clone());
                                }
                            }
                        } else if self.login_poll_inflight {
                            self.login_poll_inflight = false;
                            self.login_poll_failures += 1;
                            if self.login_poll_failures >= 3 {
                                self.login_poll_error = true;
                                self.login_next_poll_at = None;
                                if let Some(f) = self.login_flow.as_mut() {
                                    f["status"] = Value::String("error".into());
                                }
                            } else {
                                self.schedule_login_poll();
                            }
                        }
                    }
                    if !self.settings_fetch_failed.contains(&section) {
                        self.settings_fetch_failed.push(section.clone());
                    }
                    if section == self.settings_section {
                        self.settings_error =
                            Some(Self::plugin_error_message(&msg, self.locale()));
                    } else {
                        self.status = Self::plugin_error_message(&msg, self.locale());
                    }
                }
                BackendMsg::SettingsActionResult(section, data) => {
                    if section == "agent" {
                        if let Some(pending_id) = self.perm_settings_write_pending.take() {
                            self.perm_consume_daemon_default_write_stamp(pending_id);
                        }
                    }
                    if section == "workspaces" {
                        if let Some(dirs) = data.get("additional_dirs").and_then(Value::as_array) {
                            self.ws_config_dirs = dirs
                                .iter()
                                .filter_map(|v| v.as_str().map(|s| s.to_string()))
                                .collect();
                        }
                    }
                    if section == "providers" {
                        self.provider_editing = None;
                        self.provider_edit_had_key = false;
                        self.provider_edit_had_headers = false;
                        self.provider_edit_had_env = false;
                        self.provider_edit_had_default = false;
                        self.provider_clear_pending = true;
                        let changed_n = data
                            .get("changed")
                            .and_then(Value::as_array)
                            .map(|a| a.len());
                        let unchanged_n = data
                            .get("unchanged")
                            .and_then(Value::as_array)
                            .map(|a| a.len());
                        let failed_list = data.get("failed").and_then(Value::as_array).cloned();
                        if let Some(failed) = failed_list {
                            if !failed.is_empty() {
                                let first = &failed[0];
                                let fp = Self::settings_pick(first, &["provider", "providerId", "id"]);
                                let fr = Self::settings_pick(first, &["reason", "error", "message"]);
                                self.status = format!(
                                    "刷新完成: 变更 {}，未变更 {}，失败 {}（{}: {}）",
                                    changed_n.unwrap_or(0),
                                    unchanged_n.unwrap_or(0),
                                    failed.len(),
                                    fp,
                                    fr
                                );
                            } else if changed_n.is_some() {
                                self.status = format!(
                                    "刷新完成: 变更 {}，未变更 {}",
                                    changed_n.unwrap_or(0),
                                    unchanged_n.unwrap_or(0)
                                );
                            }
                        }
                        if let Some(imported) = data.get("providers").and_then(Value::as_array) {
                            let n_models = data.get("models_imported").and_then(Value::as_i64).unwrap_or(0);
                            self.status = format!("已导入 {} 个提供商、共 {} 个模型", imported.len(), n_models);
                        }
                    }
                    if section == "plugins"
                        && (data.get("capabilities").is_some()
                            || data.get("description").is_some()
                            || data.get("version").is_some())
                        && data.get("plugins").is_none()
                        && data.get("entries").is_none()
                    {
                        self.plugin_preview = Some(data.clone());
                    }
                    if section == "plugins" && self.plugin_custom_install_pending {
                        self.plugin_custom_install_pending = false;
                        if let Some(pid) = data.get("id").and_then(Value::as_str) {
                            let display_name = data
                                .get("displayName")
                                .or_else(|| data.get("display_name"))
                                .or_else(|| data.get("name"))
                                .and_then(Value::as_str)
                                .unwrap_or(pid);
                            self.status = t(self.locale(), "commands.plugins.installDone")
                                .replace("{name}", display_name);
                            self.plugin_authorize_pending = Some(pid.to_string());
                            let _ = self.cmd_tx.send(UiCmd::PluginInfoFetch(pid.to_string()));
                        }
                    }
                    if section == "plugins" {
                        if let Some(added) = data.get("added").and_then(Value::as_array) {
                            let removed_n = data
                                .get("removed")
                                .and_then(Value::as_array)
                                .map(|a| a.len())
                                .unwrap_or(0);
                            let errors_n = data
                                .get("errors")
                                .and_then(Value::as_array)
                                .map(|a| a.len())
                                .unwrap_or(0);
                            self.status = if errors_n > 0 {
                                t(self.locale(), "settings.plugins.reloadErrors")
                                    .replace("{count}", &errors_n.to_string())
                            } else {
                                t(self.locale(), "settings.plugins.reloadSuccess")
                                    .replace("{added}", &added.len().to_string())
                                    .replace("{removed}", &removed_n.to_string())
                            };
                        }
                    }
                    if section == "plugins" {
                        if let Some((toggle_id, toggle_enable)) =
                            self.plugin_slash_toggle_pending.take()
                        {
                            self.status = t(
                                self.locale(),
                                if toggle_enable {
                                    "commands.plugins.enabledUpdated"
                                } else {
                                    "commands.plugins.disabledUpdated"
                                },
                            )
                            .replace("{id}", &toggle_id);
                        }
                    }
                    if section == "worktrees" && data.get("items").is_some() {
                        self.wt_m_inspect = Some(data.clone());
                    }
                    if section == "superagent" {
                        if let Some(ticket) = data.get("ticket").cloned() {
                            if ticket.is_object() {
                                self.super_ticket_detail = Some(ticket);
                            }
                        }
                        if let Some(dirs) = data.get("additional_dirs").and_then(Value::as_array) {
                            let _ = dirs;
                        }
                    }
                    if section == "advanced" {
                        self.agent_prefill_pending
                            .push((self.github_token_in.clone(), String::new()));
                        self.status = "GitHub Token 已保存".into();
                    }
                    if section == "mcp" {
                        if let Some(flow) = data
                            .get("flowId")
                            .or_else(|| data.get("flow_id"))
                            .and_then(Value::as_str)
                        {
                            if !flow.is_empty() {
                                self.mcp_flow_id = Some(flow.to_string());
                                if let Some(url) = data
                                    .get("authorizationUrl")
                                    .or_else(|| data.get("authorization_url"))
                                    .or_else(|| data.get("authorize_url"))
                                    .or_else(|| data.get("url"))
                                    .and_then(Value::as_str)
                                {
                                    open_url(url);
                                    self.status = "已打开 MCP 授权页面".into();
                                }
                                self.settings_act(
                                    "mcp",
                                    "POST",
                                    "/api/v1/mcp/auth:complete".into(),
                                    Some(json!({ "flowId": flow.to_string() })),
                                    cx,
                                );
                            }
                        }
                    }
                    if section == "hosts" {
                        if data.get("connected").is_none() {
                            self.host_editing = None;
                            self.host_test_failed = false;
                            self.host_save_pending = false;
                        }
                        if let Some(connected) = data.get("connected").and_then(Value::as_bool) {
                            if connected {
                                let composite = format!(
                                    "{}|{}|{}",
                                    self.host_target_in.read(cx).value().trim(),
                                    self.host_identity_in.read(cx).value().trim(),
                                    self.host_remote_bin_in.read(cx).value().trim()
                                );
                                self.host_tested_for = Some(composite);
                                self.host_test_failed = false;
                                self.host_testing = false;
                                self.host_test_failure.clear();
                                self.host_test_reason.clear();
                                self.host_test_hint.clear();
                                self.host_test_detail.clear();
                                self.host_test_copied = false;
                                self.host_detail_copied = false;
                            }
                            let version = data
                                .get("remote_version")
                                .and_then(Value::as_str)
                                .unwrap_or("");
                            self.status = if connected {
                                if version.is_empty() {
                                    "主机连接正常".to_string()
                                } else {
                                    tr_fmt_named(self.locale(), "主机连接正常（远端版本 {version}）", &[("version", (version).to_string())])
                                }
                            } else {
                                self.host_test_failed = true;
                                self.host_testing = false;
                                self.host_test_copied = false;
                                self.host_detail_copied = false;
                                let err = data
                                    .get("connect_error")
                                    .and_then(Value::as_str)
                                    .unwrap_or("连接失败")
                                    .to_string();
                                let failure = data
                                    .get("connect_failure")
                                    .and_then(Value::as_str)
                                    .unwrap_or("")
                                    .to_string();
                                let host_value =
                                    self.host_target_in.read(cx).value().trim().to_string();
                                let name_value =
                                    self.host_name_in.read(cx).value().trim().to_string();
                                let hint_name = if name_value.is_empty() {
                                    host_value.clone()
                                } else {
                                    name_value.clone()
                                };
                                self.host_test_failure = failure.clone();
                                self.host_test_detail = err.clone();
                                self.host_test_reason = match failure.as_str() {
                                    "executor_outdated" if !version.is_empty() => {
                                        tr_fmt_named(
                                            self.locale(),
                                            "Kimi Code CLI {version} 版本过低",
                                            &[("version", version.to_string())],
                                        )
                                    }
                                    "host_not_found" => {
                                        self.tr_text("无法解析主机地址")
                                    }
                                    "connection_refused" => self.tr_text("连接被拒绝"),
                                    "host_unreachable" => self.tr_text("主机不可达"),
                                    "connect_timeout" => self.tr_text("连接超时"),
                                    "authentication_failed" => {
                                        self.tr_text("SSH 身份验证失败")
                                    }
                                    "host_key_changed" => self.tr_text("主机密钥已变更"),
                                    "executor_not_found" => {
                                        self.tr_text("Kimi Code CLI 未安装")
                                    }
                                    "executor_outdated" => {
                                        self.tr_text("Kimi Code CLI 版本过低")
                                    }
                                    "remote_busy" => {
                                        self.tr_text("旧版 Kimi Code CLI 仍在运行任务")
                                    }
                                    "remote_start_failed" => {
                                        self.tr_text("Kimi Code CLI 启动失败")
                                    }
                                    _ => String::new(),
                                };
                                self.host_test_hint = match failure.as_str() {
                                    "host_not_found" => tr_fmt_named(
                                        self.locale(),
                                        "检查 {name} 的 SSH 地址和 ~/.ssh/config 中的主机别名",
                                        &[("name", hint_name.clone())],
                                    ),
                                    "connection_refused" => tr_fmt_named(
                                        self.locale(),
                                        "确认 {name} 已开启 SSH 服务（sshd），且端口正确、未被防火墙拦截",
                                        &[("name", hint_name.clone())],
                                    ),
                                    "host_unreachable" => {
                                        self.tr_text("检查本机网络、VPN 或路由设置")
                                    }
                                    "connect_timeout" => tr_fmt_named(
                                        self.locale(),
                                        "确认 {name} 在线，且安全组或防火墙已放行 SSH 端口",
                                        &[("name", hint_name.clone())],
                                    ),
                                    "authentication_failed" => {
                                        self.tr_text("检查 SSH 私钥和用户名，然后重新连接")
                                    }
                                    "host_key_changed" => tr_fmt_named(
                                        self.locale(),
                                        "确认 {name} 身份可信后，在本机运行 ssh-keygen -R {host}，然后重新连接",
                                        &[
                                            ("name", hint_name.clone()),
                                            ("host", host_value.clone()),
                                        ],
                                    ),
                                    "executor_not_found" => tr_fmt_named(
                                        self.locale(),
                                        "在 {name} 上安装 Kimi Code CLI，或在高级选项中指定路径",
                                        &[("name", hint_name.clone())],
                                    ),
                                    "executor_outdated" => tr_fmt_named(
                                        self.locale(),
                                        "在 {name} 上更新 Kimi Code CLI，然后重新连接",
                                        &[("name", hint_name.clone())],
                                    ),
                                    "remote_busy" => tr_fmt_named(
                                        self.locale(),
                                        "等待任务结束后重新连接，{name} 即可切换到新版本",
                                        &[("name", hint_name.clone())],
                                    ),
                                    "remote_start_failed" => {
                                        self.tr_text("查看下方日志，解决问题后重新连接")
                                    }
                                    _ => String::new(),
                                };
                                tr_fmt_named(self.locale(), "主机连接失败: {err}", &[("err", err.clone())])
                            };
                            if self.host_save_pending {
                                self.host_save_pending = false;
                                if connected {
                                    self.host_save(true, cx);
                                }
                            }
                        }
                    }
                    if section == "account" && self.logout_slash_pending {
                        self.logout_slash_pending = false;
                        self.status = t(self.locale(), "commands.logout.done").to_string();
                    }
                    if section == "account" {
                        let suppress_start =
                            self.login_start_cancelled && self.login_start_inflight;
                        if suppress_start {
                            self.login_start_cancelled = false;
                            self.login_start_inflight = false;
                            self.login_poll_inflight = false;
                            self.login_flow = None;
                            self.login_flow_started = None;
                            self.login_next_poll_at = None;
                            self.login_success_deadline = None;
                            let daemon_pending = data.get("flow_id").is_some()
                                || data.get("verification_uri_complete").is_some()
                                || data.get("status").and_then(Value::as_str)
                                    == Some("pending");
                            if daemon_pending
                                && data.get("status").and_then(Value::as_str)
                                    != Some("authenticated")
                            {
                                self.settings_act(
                                    "account",
                                    "DELETE",
                                    "/api/v1/oauth/login".into(),
                                    None,
                                    cx,
                                );
                            } else if data.get("status").and_then(Value::as_str)
                                == Some("authenticated")
                            {
                                let _ = self.cmd_tx.send(UiCmd::FetchUserInfo);
                            }
                        }
                        for key in [
                            "verification_uri_complete",
                            "verification_uri",
                            "authorize_url",
                            "url",
                            "login_url",
                            "auth_url",
                        ] {
                            if let Some(url) = data.get(key).and_then(Value::as_str) {
                                if !url.is_empty() {
                                    let is_login = data.get("flow_id").is_some()
                                        || data.get("verification_uri_complete").is_some();
                                    if is_login && !suppress_start {
                                        self.login_flow = Some(data.clone());
                                        self.login_flow_started =
                                            Some(std::time::Instant::now());
                                        self.login_copied = false;
                                        self.login_auto_blocked = false;
                                        self.login_poll_failures = 0;
                                        self.login_poll_error = false;
                                        self.login_start_inflight = false;
                                    }
                                    let opened = if is_login && !suppress_start {
                                        try_open_url(&login_url_with_source(url))
                                    } else if is_login {
                                        Ok(())
                                    } else {
                                        try_open_url(url)
                                    };
                                    if is_login {
                                        self.login_auto_blocked = opened.is_err();
                                    }
                                    self.status = "已打开登录页面".into();
                                    break;
                                }
                            }
                        }
                        if let Some(status) =
                            data.get("status").and_then(Value::as_str)
                        {
                            if !suppress_start
                                && (data.get("flow_id").is_some() || self.login_flow.is_some())
                            {
                                match status {
                                    "authenticated" => {
                                        let dwell_ms =
                                            if self.login_poll_inflight { 1200 } else { 800 };
                                        self.login_poll_inflight = false;
                                        self.login_start_inflight = false;
                                        self.login_next_poll_at = None;
                                        self.login_success_deadline = Some(
                                            std::time::Instant::now()
                                                + Duration::from_millis(dwell_ms),
                                        );
                                        if let Some(mut f) = self.login_flow.clone() {
                                            if let Some(obj) = f.as_object_mut() {
                                                obj.insert(
                                                    "status".to_string(),
                                                    Value::String("authenticated".into()),
                                                );
                                            }
                                            self.login_flow = Some(f);
                                        } else {
                                            self.login_flow = Some(data.clone());
                                        }
                                    }
                                    "cancelled" => {
                                        self.login_flow = None;
                                        self.login_flow_started = None;
                                        self.login_poll_inflight = false;
                                        self.login_start_inflight = false;
                                        self.login_next_poll_at = None;
                                        self.login_success_deadline = None;
                                    }
                                    "denied" | "expired" | "failed" => {
                                        if let Some(mut f) = self.login_flow.clone() {
                                            if let Some(obj) = f.as_object_mut() {
                                                obj.insert(
                                                    "status".to_string(),
                                                    Value::String(status.to_string()),
                                                );
                                            }
                                            if let Some(em) = data.get("error_message") {
                                                f["error_message"] = em.clone();
                                            }
                                            self.login_flow = Some(f);
                                        }
                                        self.login_poll_inflight = false;
                                        self.login_start_inflight = false;
                                        self.login_next_poll_at = None;
                                    }
                                    "pending" => {
                                        self.login_poll_inflight = false;
                                        self.login_start_inflight = false;
                                        self.login_poll_failures = 0;
                                        if let Some(u) = data
                                            .get("verification_uri_complete")
                                            .and_then(Value::as_str)
                                        {
                                            self.login_flow = Some(data.clone());
                                            if !(u.starts_with("http://")
                                                || u.starts_with("https://"))
                                            {
                                                self.login_auto_blocked = true;
                                            }
                                        }
                                        self.schedule_login_poll();
                                    }
                                    _ => {
                                        if data.get("verification_uri_complete").is_some()
                                            && self.login_flow_started.is_some()
                                        {
                                            self.login_flow = Some(data.clone());
                                        }
                                    }
                                }
                            }
                        }
                        if self.login_region_probe_started
                            && self.login_region_support.is_none()
                            && data.get("region").is_some()
                        {
                            self.login_region_support = Some(
                                match data.get("region").and_then(Value::as_str) {
                                    Some("mainland-cn") | Some("global") => "supported",
                                    _ => "unsupported",
                                }
                                .into(),
                            );
                        }
                        let data_text = data.to_string();
                        if data_text.contains("REASON_BUSINESS_MEMBER_REMOVED")
                            || data_text.contains("REASON_BUSINESS_MEMBER_DISABLED")
                        {
                            self.membership_revoked_open = true;
                        }
                    }
                }
            }
        }
        if self.login_tick(cx) {
            changed = true;
        }
        self.announcement_maybe_evaluate();
        if self.browser_download_tick(cx) { changed = true; }
        if self.browser_control_tick(cx) {
            changed = true;
        }
        let feedback_owners = self.sessions.iter().map(|session| (session.id.clone(), (!session.host_id.is_empty()).then(|| session.host_id.clone()))).collect();
        if self.native_feedback.reconcile_owners(&feedback_owners) {
            if self.native_feedback.popover.is_none() { self.fb_popover = None; }
            changed = true;
        }
        for notice in crate::packages::app_client::src::stores::warnings::take_pending_warning_notices() {
            self.push_warning_notice(notice);
            changed = true;
        }
        changed |= self.synchronize_native_client_state();
        let storage_errors = crate::packages::app_core::src::lib::safe_storage::DesktopStringStorage::shared().take_errors();
        if !storage_errors.is_empty() { self.status = storage_errors.join("\n"); changed = true; }
        if changed {
            let input = self.input.read(cx).value().to_string();
            if let Err(error) = self.synchronize_native_composer(&input) { self.status = error; }
            cx.notify();
        }
    }

    pub fn save_ui_state(&self) {
        let path = kimi_home().join("desktop-ui-state.json");
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let value = json!({
            "pinned": self.pinned,
            "unread": self.unread,
            "last_seen": self.last_seen,
            "color_scheme": self.theme_scheme,
            "locale": self.ui_locale,
            "dock_icon_choice": self.dock_icon_choice,
            "remote_was_enabled": self.last_remote_enabled,
            "collapsed_groups": self.collapsed_groups.iter().collect::<Vec<_>>(),
            "expanded_groups": self.expanded_groups.iter().collect::<Vec<_>>(),
            "list_mode_flat": self.list_mode_flat,
            "sessions_section_collapsed": self.sessions_section_collapsed,
            "side_tab": match self.side_tab {
                SideTab::Running => "running",
                SideTab::Done => "done",
                SideTab::Projects => "projects",
            },
            "perm_sticky": self.perm_sticky,
            "perm_sticky_at": self.perm_sticky_at_ms,
            "perm_by_session": self.perm_modes,
            "perm_daemon_default_observed": match &self.perm_observed_daemon_default {
                None => Value::Null,
                Some(None) => json!("none"),
                Some(Some(m)) => json!(m),
            },
        });
        let _ = write_json_atomic(&path, &value);
    }

    pub fn toggle_pin(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(pos) = self.pinned.iter().position(|p| p == id) {
            self.pinned.remove(pos);
        } else {
            self.pinned.push(id.to_string());
        }
        self.save_ui_state();
        self.ui_pref_note_pin(id);
        cx.notify();
    }

    pub fn refresh_lines(&mut self, cx: &mut Context<Self>) {
        if let Some(turns) = self.view.get("turns").and_then(Value::as_array) {
            self.lines = format_turn_lines(turns);
            self.assign_turn_ids();
            self.note_auto_compacted_check();
            self.queue_media_fetches();
            self.at_bottom = self.transcript.refresh_follow(self.at_bottom);
            if !self.at_bottom && !self.lines.is_empty() && !self.loading_older {
                self.pill_new = true;
            }
        }
        cx.notify();
    }

    pub fn register_agent(&mut self, agent: &str) {
        if !agent.is_empty() && !self.agents.iter().any(|a| a == agent) {
            self.agents.push(agent.to_string());
        }
    }

    pub fn switch_agent(&mut self, agent: String, cx: &mut Context<Self>) {
        if agent == self.view_agent || !self.agents.contains(&agent) {
            return;
        }
        self.cancel_prompt_optimization();
        self.agent_views
            .insert(self.view_agent.clone(), self.view.clone());
        if self.loaded {
            self.agent_loaded.insert(self.view_agent.clone());
        }
        self.view_agent = agent.clone();
        self.view = self
            .agent_views
            .get(&agent)
            .cloned()
            .unwrap_or_else(|| json!({ "turns": [], "hasMore": false }));
        self.ctx_from_usage = false;
        self.ctx_tokens = 0;
        self.ctx_max = 0;
        self.thinking_started_at = None;
        self.loaded = self.agent_loaded.contains(&agent);
        self.is_running = false;
        self.starting = false;
        self.last_prompt_id = None; self.last_prompt_session = None;
        self.loading_older = false;
        self.older_anchor = None;
        self.refresh_lines(cx);
        if let Some(sid) = self.selected.clone() {
            let _ = self.cmd_tx.send(UiCmd::OpenAgentView(sid, agent));
        }
        cx.notify();
    }

    pub fn apply_page(&mut self, page: Value, cx: &mut Context<Self>) {
        let agent = self.view_agent.clone();
        self.apply_page_for(&agent, page, cx);
    }

    pub fn apply_page_for(&mut self, agent: &str, page: Value, cx: &mut Context<Self>) {
        let is_current = agent == self.view_agent;
        if !is_current {
            self.register_agent(agent);
        }
        let base = if is_current {
            self.view.clone()
        } else {
            self.agent_views
                .get(agent)
                .cloned()
                .unwrap_or_else(|| json!({ "turns": [], "hasMore": false }))
        };
        match conversation::merge_latest_page(base, page) {
            Ok(view) => {
                self.agent_loaded.insert(agent.to_string());
                if !is_current {
                    self.agent_views.insert(agent.to_string(), view);
                    return;
                }
                self.view = view;
                self.loaded = true;
                let turns = self
                    .view
                    .get("turns")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                if !turns.is_empty() {
                    self.starting = false;
                }
                self.is_running = matches!(
                    turns
                        .last()
                        .and_then(|t| t.get("status"))
                        .and_then(Value::as_str),
                    Some("running")
                );
                if !self.is_running {
                    self.last_prompt_id = None; self.last_prompt_session = None;
                }
                self.lock_blocked = false;
                self.refresh_lines(cx);
            }
            Err(e) => {
                if !is_current {
                    return;
                }
                self.is_running = false;
                self.status = format!("分页归并失败: {e}");
                cx.notify();
            }
        }
    }

    pub fn apply_ws_frame(&mut self, frame: Value, cx: &mut Context<Self>) {
        let ty = frame
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        // Global ui_preferences frames arrive as kap envelopes
        // {type:"ui_preferences", session_id:"__global__",
        // payload:{revision, changed, client_id}} and must be handled
        // before the view-agent gate below (TS: useKimiWebClient applies
        // uiPreferencesChanged regardless of the selected session).
        if ty == "ui_preferences" {
            let payload = frame.get("payload").cloned().unwrap_or_else(|| frame.clone());
            let revision = payload.get("revision").and_then(Value::as_i64);
            let changed = payload.get("changed").and_then(Value::as_object).cloned();
            if let (Some(revision), Some(changed)) = (revision, changed) {
                self.ui_pref_apply_server_event(revision, changed, cx);
            }
            return;
        }
        let frame_session = fanout_frame_session_id(&frame);
        if ty.starts_with("event.") || ty == "session.meta.updated" {
            if ty == "session.meta.updated" {
                if let Some(row) = self.sessions.iter_mut().find(|row| row.id == frame_session) {
                    if let Some(title) = frame.get("payload").and_then(|payload| payload.get("title")).and_then(Value::as_str) {
                        row.title = title.to_string();
                    }
                }
            }
            cx.notify();
            return;
        }
        if !frame_session.is_empty() && self.selected.as_deref() != Some(frame_session.as_str()) {
            return;
        }
        let frame_agent = frame
            .get("agent_id")
            .and_then(Value::as_str)
            .filter(|agent| !agent.is_empty())
            .unwrap_or("main")
            .to_string();
        if matches!(ty.as_str(), "interaction" | "queue") {
            let Some(session_id) = self.selected.clone() else { return; };
            let owner = SessionMessageOwner::new(&session_id, &frame_agent);
            self.session_events.record(&owner, &BackendMsg::WsFrame(frame));
            if ty == "interaction" {
                self.sync_session_interactions(&session_id, cx);
                self.context_auto_refresh(cx);
            } else if frame_agent == "main" {
                self.queued_prompts = self.session_events.sessions.get(&session_id)
                    .and_then(|state| state.queues.get(&frame_agent)).cloned().unwrap_or_default();
                let canceled = self.session_events.sessions.get(&session_id)
                    .and_then(|state| state.canceled_prompt_ids.get(&frame_agent)).cloned().unwrap_or_default();
                if self.last_prompt_session.as_deref() == Some(session_id.as_str())
                    && self.last_prompt_id.as_ref().is_some_and(|id| canceled.contains(id)) {
                    self.last_prompt_id = None;
                    self.last_prompt_session = None;
                    self.starting = false;
                }
                self.goal_promote_if_requested(cx);
            }
            cx.notify();
            return;
        }
        self.register_agent(&frame_agent);
        if self.side_agent.as_deref() == Some(frame_agent.as_str()) {
            match ty.as_str() {
                "turn.started" => self.side_running = true,
                "turn.ended" => {
                    self.side_running = false;
                    // useEscInterrupt watch(working) reset (useEscInterrupt.ts:32).
                    self.side_esc_armed_until = None;
                }
                _ => {}
            }
        }
        if frame_agent != self.view_agent {
            match ty.as_str() {
                "turns" => {
                    let page = json!({
                        "turns": frame.get("turns").cloned().unwrap_or_else(|| json!([])),
                        "has_more": frame.get("has_more").cloned().unwrap_or_else(|| json!(false))
                    });
                    self.apply_page_for(&frame_agent, page, cx);
                }
                "turn.started" | "turn.ended" | "turn.updated" | "item.started" | "item.ended"
                | "item.updated" | "item.delta" | "item.removed" | "turns.removed" => {
                    if self.agent_loaded.contains(&frame_agent) {
                        let stored = self
                            .agent_views
                            .get(&frame_agent)
                            .cloned()
                            .unwrap_or_else(|| json!({ "turns": [], "hasMore": false }));
                        if let Ok(out) = conversation::apply_conversation_frame(stored, frame.clone()) {
                            if !conversation::is_undefined(&out) {
                                self.agent_views.insert(frame_agent.clone(), out);
                            }
                        }
                    }
                }
                _ => {}
            }
            return;
        }
        match ty.as_str() {
            "turn.started" => {
                let was_running = self.is_running;
                self.is_running = true;
                if !was_running {
                    self.context_auto_refresh(cx);
                }
                self.starting = false;
                if self.thinking_started_at.is_none() {
                    self.thinking_started_at = Some(std::time::Instant::now());
                }
                self.cancel_active_prediction("new_turn");
            }
            "turn.ended" => {
                let was_running = self.is_running;
                self.is_running = false;
                if was_running {
                    self.context_auto_refresh(cx);
                }
                self.goal_promote_if_requested(cx);
                self.thinking_started_at = None;
                if self.view_agent == "main" {
                    self.flush_pending_compact(cx);
                    self.resume_local_queue_if_idle(cx);
                    let frame_turn = frame.get("turn").cloned().unwrap_or(Value::Null);
                    let last_turn = self
                        .view
                        .get("turns")
                        .and_then(Value::as_array)
                        .and_then(|t| t.last())
                        .cloned()
                        .unwrap_or(Value::Null);
                    let outcome = frame_turn
                        .get("outcome")
                        .and_then(Value::as_str)
                        .or_else(|| last_turn.get("outcome").and_then(Value::as_str));
                    let tstatus = frame_turn
                        .get("status")
                        .and_then(Value::as_str)
                        .or_else(|| last_turn.get("status").and_then(Value::as_str));
                    let completed = tstatus != Some("running")
                        && outcome != Some("failed")
                        && outcome != Some("interrupted");
                    if completed
                        && !self.has_input_text
                        && self.can_use_prompt_prediction(cx)
                        && self.prediction_input_empty(cx)
                    {
                        if let (Some(sid), Some(ordinal)) = (
                            self.selected.clone(),
                            self.view
                                .get("turns")
                                .and_then(Value::as_array)
                                .and_then(|t| t.last())
                                .and_then(|t| t.get("ordinal"))
                                .and_then(Value::as_i64),
                        ) {
                            if self.prediction_for != Some(ordinal) {
                                self.prediction_for = Some(ordinal);
                                if self
                                    .cmd_tx
                                    .send(UiCmd::PredictNext(sid.clone(), ordinal))
                                    .is_err()
                                {
                                    self.prediction_for = None;
                                }
                            }
                        }
                    }
                    if !self.has_input_text {
                        if let (Some(sid), Some(_ordinal)) = (
                            self.selected.clone(),
                            self.view
                                .get("turns")
                                .and_then(Value::as_array)
                                .and_then(|t| t.last())
                                .and_then(|t| t.get("ordinal"))
                                .and_then(Value::as_i64),
                        ) {
                        if self.pending.is_none() && self.window_focused {
                            let turn_id = frame
                                .get("turn")
                                .and_then(|t| t.get("turn_id"))
                                .and_then(Value::as_str)
                                .map(|s| s.to_string())
                                .or_else(|| {
                                    self.view
                                        .get("turns")
                                        .and_then(Value::as_array)
                                        .and_then(|t| t.last())
                                        .and_then(|t| t.get("turn_id"))
                                        .and_then(Value::as_str)
                                        .map(|s| s.to_string())
                                });
                            if let Some(tid) = turn_id {
                                let _ = self.cmd_tx.send(UiCmd::RateEvaluate(sid, tid));
                            }
                        }
                        }
                    }
                }
            }
            "agent" => {
                let prev_model = self.selected.clone().and_then(|id| {
                    self.sessions
                        .iter()
                        .find(|s| s.id == id)
                        .map(|s| s.model.clone())
                });
                let prev_compacting = self.compacting;
                let next_compacting = frame.get("compacting").and_then(Value::as_bool);
                let frame_sid = self.selected.clone();
                let mut frame_perm: Option<String> = None;
                if let Some(id) = self.selected.clone() {
                    if let Some(row) = self.sessions.iter_mut().find(|s| s.id == id) {
                        if let Some(model) = frame.get("model").and_then(Value::as_str) {
                            if !model.is_empty() {
                                row.model = model.to_string();
                            }
                        }
                        if let Some(level) = frame.get("thinking").and_then(Value::as_str) {
                            row.thinking_enabled = level != "off";
                            row.thinking_effort = level.to_string();
                        }
                        if let Some(mode) = frame.get("permission_mode").and_then(Value::as_str) {
                            row.perm_mode = mode.to_string();
                            frame_perm = Some(mode.to_string());
                        }
                        if let Some(v) = frame.get("plan_mode").and_then(Value::as_bool) {
                            row.plan_mode = v;
                        }
                        if let Some(v) = frame.get("spec_mode").and_then(Value::as_bool) {
                            row.spec_mode = v;
                        }
                        if let Some(v) = frame.get("swarm_mode").and_then(Value::as_bool) {
                            row.swarm_mode = v;
                        }
                        if let Some(v) = frame.get("tower_mode").and_then(Value::as_bool) {
                            row.tower_mode = v;
                        }
                        match frame.get("hello_world_mode") {
                            Some(Value::Bool(b)) => row.hello_world_mode = *b,
                            Some(o) => {
                                row.hello_world_mode =
                                    o.get("enabled").and_then(Value::as_bool).unwrap_or(false)
                            }
                            None => {}
                        }
                        if let Some(compacting) = frame.get("compacting").and_then(Value::as_bool) {
                            if compacting {
                                row.activity = "turn".to_string();
                            }
                        }
                    }
                }
                if let (Some(sid), Some(mode)) = (&frame_sid, &frame_perm) {
                    self.perm_fold_daemon_mode(sid, mode);
                    if self.perm_explicit.get(sid).is_none() {
                        self.perm_mode = mode.clone();
                    }
                }
                if let Some(c) = next_compacting {
                    self.compacting = c;
                }
                let cur_model = self.selected.clone().and_then(|id| {
                    self.sessions
                        .iter()
                        .find(|s| s.id == id)
                        .map(|s| s.model.clone())
                });
                if prev_model.is_some() && cur_model != prev_model {
                    self.context_auto_refresh(cx);
                }
                if prev_compacting && !self.compacting {
                    self.context_auto_refresh(cx);
                }
                cx.notify();
                return;
            }
            "goal" => {
                if let Some(judge) = frame.get("judge").and_then(norm_goal_judge) {
                    self.goal_judge = Some(judge);
                }
                let goal = frame.get("goal").cloned().unwrap_or(Value::Null);
                if goal.is_null() {
                    self.goal_status = None;
                    self.goal_text = None;
                    self.goal_criterion = None;
                    self.goal_optimize.close();
                    self.goal_active_since = None;
                    self.goal_editing = false;
                    self.dock_goal_confirm = false;
                    // TS noteGoalFrame: a null goal frame after a completed
                    // goal requests promotion of the queue head.
                    if self.goal_completed_pending {
                        self.goal_completed_pending = false;
                        self.goal_promotion_requested = true;
                        self.goal_promote_if_requested(cx);
                    }
                    cx.notify();
                    return;
                }
                if let Some(st) = goal.get("status").and_then(Value::as_str) {
                    self.goal_status = Some(st.to_string());
                    if st == "complete" {
                        self.goal_completed_pending = true;
                    }
                    if st == "active" && self.goal_active_since.is_none() {
                        self.goal_active_since = Some(std::time::Instant::now());
                    }
                    if st != "active" {
                        self.goal_active_since = None;
                        self.goal_editing = false;
                        self.dock_goal_confirm = false;
                    }
                }
                if goal.get("status").and_then(Value::as_str) == Some("active") {
                    self.goal_text = goal
                        .get("objective")
                        .and_then(Value::as_str)
                        .map(|s| s.to_string());
                    self.goal_criterion = goal
                        .get("completion_criterion")
                        .or_else(|| goal.get("completionCriterion"))
                        .and_then(Value::as_str)
                        .map(str::to_string);
                } else if goal.get("status").is_some() {
                    self.goal_text = None;
                    self.goal_criterion = None;
                }
                cx.notify();
                return;
            }
            "todo" => {
                if let Some(items) = frame.get("items").and_then(Value::as_array) {
                    self.todo_items = items
                        .iter()
                        .map(|it| {
                            (
                                it.get("title").and_then(Value::as_str).unwrap_or("").to_string(),
                                it.get("status").and_then(Value::as_str).unwrap_or("").to_string(),
                            )
                        })
                        .collect();
                }
                cx.notify();
                return;
            }
            "usage" => {
                let prev_ctx = (self.ctx_tokens, self.ctx_max);
                let src = frame.get("usage").unwrap_or(&frame);
                if let Some(v) = src.get("context_tokens").and_then(Value::as_u64) {
                    self.ctx_tokens = v;
                }
                if let Some(v) = src.get("max_context_tokens").and_then(Value::as_u64) {
                    self.ctx_max = v;
                }
                if (self.ctx_tokens, self.ctx_max) != prev_ctx {
                    self.context_auto_refresh(cx);
                }
                self.ctx_from_usage = true;
                if let Some(sid) = self.selected.clone() {
                    if !self.ch_resume_checked.contains(&sid) {
                        self.ch_resume_checked.push(sid.clone());
                        if !self.is_running {
                            if let Some((idle_secs, tokens)) = self.ch_eval_hint(&sid, false) {
                                self.ch_prompted_activity = self.ch_activity_ms_for(&sid);
                                self.ch_state = Some(ChState {
                                    session_id: sid,
                                    idle_secs,
                                    tokens,
                                    has_payload: false,
                                });
                            }
                        }
                    }
                }
                cx.notify();
                return;
            }
            "context" => {
                if !self.ctx_from_usage {
                    let prev_ctx = (self.ctx_tokens, self.ctx_max);
                    let src = frame.get("context").unwrap_or(&frame);
                    if let Some(v) = src.get("context_tokens").and_then(Value::as_u64) {
                        self.ctx_tokens = v;
                    }
                    if let Some(v) = src.get("max_context_tokens").and_then(Value::as_u64) {
                        self.ctx_max = v;
                    }
                    if (self.ctx_tokens, self.ctx_max) != prev_ctx {
                        self.context_auto_refresh(cx);
                    }
                    cx.notify();
                }
                return;
            }
            _ => {}
        }
        match ty.as_str() {
            "turns" => {
                let page = json!({
                    "turns": frame.get("turns").cloned().unwrap_or_else(|| json!([])),
                    "has_more": frame.get("has_more").cloned().unwrap_or_else(|| json!(false))
                });
                self.apply_page(page, cx);
            }
            "turns.failed" => {
                self.is_running = false;
                let code = frame.get("code").map(|v| v.to_string()).unwrap_or_default();
                let msg = frame.get("msg").and_then(Value::as_str).unwrap_or("");
                self.status = tr_fmt_named(self.locale(), "turns 加载失败 ({code}): {msg}", &[("code", (code).to_string()), ("msg", (msg).to_string())]);
                cx.notify();
            }
            "notice" => {
                let title = frame.get("title").and_then(Value::as_str).unwrap_or("通知");
                self.status = title.to_string();
                cx.notify();
            }
            "turn.started" | "turn.ended" | "turn.updated" | "item.started" | "item.ended"
            | "item.updated" | "item.delta" | "item.removed" | "turns.removed" => {
                if !self.loaded {
                    return;
                }
                match conversation::apply_conversation_frame(self.view.clone(), frame) {
                    Ok(out) => {
                        if !conversation::is_undefined(&out) {
                            self.view = out;
                            self.refresh_lines(cx);
                            if ty == "turn.ended" {
                                self.maybe_notify_done();
                            }
                        }
                    }
                    Err(e) => {
                        self.is_running = false;
                        self.status = tr_fmt_named(self.locale(), "reducer 错误: {e}", &[("e", (e).to_string())]);
                        cx.notify();
                    }
                }
            }
            _ => {}
        }
    }
}

pub const APP_TERMINAL_HEIGHT_KEY: &str = "kimi-web.terminal-panel-height";
pub const APP_TERMINAL_DEFAULT_HEIGHT: f64 = 260.0;
pub const APP_TERMINAL_MIN: f64 = 120.0;
pub const APP_NOTIFIED_PLUGIN_UPDATES_KEY: &str = "kimi-code.notified-plugin-updates";
pub const APP_SKILL_WAIT_TIMEOUT_MS: u64 = 5_000;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppShellWorkspaceDialogState {
    pub mode: String,
    pub id: Option<String>,
    pub name: String,
    pub dirs: Vec<String>,
    pub host_id: Option<String>,
    pub primary_immutable: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppShellFeedbackTarget {
    pub source: String,
    pub session_id: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppShellPendingQuote {
    pub quote: String,
    pub comment: Option<String>,
    pub source: Option<String>,
    pub session_id: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppShellPendingScreenshot {
    pub bytes_len: usize,
    pub comment: String,
    pub session_id: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppShellUndoChoice {
    pub turn_id: String,
    pub text: String,
    pub attachments: Vec<Value>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppShellModelEntry {
    pub id: String,
    pub model: String,
    pub display_name: Option<String>,
    pub provider: String,
    pub efforts: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppShellBrowserTabState {
    pub tab_id: String,
    pub browser_id: String,
    pub session_id: String,
    pub controlled_turn_id: Option<String>,
    pub controlled_lease_id: Option<String>,
    pub controlled_status: String,
    pub controlled_controller: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppShellState {
    pub main_view: String,
    pub active_session_id: Option<String>,
    pub active_workspace_id: Option<String>,
    pub active_workspace_root: Option<String>,
    pub active_workspace_host_id: Option<String>,
    pub is_mobile: bool,
    pub desktop_bridge: bool,
    pub signed_in: bool,
    pub initialized: bool,
    pub working: bool,
    pub panel_visible: bool,
    pub panel_active_tab_id: Option<String>,
    pub panel_active_tab_type: Option<String>,
    pub show_settings: bool,
    pub show_mobile_settings: bool,
    pub show_mobile_switcher: bool,
    pub show_status_panel: bool,
    pub show_operation_log_dialog: bool,
    pub show_cron_dialog: bool,
    pub show_import_sessions_dialog: bool,
    pub show_tasks_dialog: bool,
    pub show_undo_dialog: bool,
    pub show_usage_dialog: bool,
    pub show_hello_world_dialog: bool,
    pub show_spec_dialog: bool,
    pub show_help_dialog: bool,
    pub show_skills_dialog: bool,
    pub show_add_workspace: bool,
    pub show_worktree_dialog: bool,
    pub worktree_workspace_id: Option<String>,
    pub settings_initial_tab: Option<String>,
    pub settings_browser_section: String,
    pub browser_settings_requested: bool,
    pub settings_shortcut_action: Option<String>,
    pub settings_plugins_target: Option<String>,
    pub add_workspace_error: Option<String>,
    pub config_saving: bool,
    pub permission: String,
    pub color_scheme: String,
    pub font_scale: String,
    pub thinking: String,
    pub current_model_id: Option<String>,
    pub locale: String,
    pub server_version: String,
    pub backend: String,
    pub swarm_mode: bool,
    pub spec_mode: bool,
    pub hello_world_mode: bool,
    pub tower_mode: bool,
    pub goal_queue_manager_open: bool,
    pub goal_queue_busy: bool,
    pub start_permission_open: bool,
    pub start_permission_kind: String,
    pub start_permission_current: String,
    pub start_permission_allow_manual: bool,
    pub viewport_height: f64,
    pub terminal_height: f64,
    pub terminal_open: bool,
    pub models: Vec<AppShellModelEntry>,
    pub skills: Vec<(String, String)>,
    pub browser_tabs: Vec<AppShellBrowserTabState>,
    pub undo_choices: Vec<AppShellUndoChoice>,
    pub active_overlay_open: bool,
    pub session_intent: Option<String>,
    pub has_active_composer: bool,
}

pub trait AppShellHost {
    fn translate(&self, key: &str) -> String {
        key.to_string()
    }
    fn notify(&mut self, _severity: &str, _title: &str) {}
    fn confirm(&mut self, _title: &str, _message: &str, _variant: &str) -> bool {
        true
    }
    fn copy_text(&mut self, _text: &str) -> bool {
        true
    }
    fn open_external_url(&mut self, _url: &str) {}
    fn hide_window(&mut self) {}
    fn close_window(&mut self) {}
    fn set_engine_locale(&mut self, _locale: &str) -> Result<(), String> {
        Ok(())
    }
    fn set_viewport_vars(&mut self, _height: f64, _top: f64) {}
    fn set_terminal_height_var(&mut self, _height: f64) {}
    fn load_goal_queue(&mut self, _session_id: &str) {}
    fn move_goal_queue_item(&mut self, _session_id: &str, _goal_id: &str, _direction: &str) -> bool {
        true
    }
    fn remove_goal_queue_item(&mut self, _session_id: &str, _goal_id: &str) -> bool {
        true
    }
    fn update_goal_queue_item(&mut self, _session_id: &str, _goal_id: &str, _objective: &str, _criterion: &str) -> bool {
        true
    }
    fn toggle_pin_session(&mut self, _session_id: &str) {}
    fn reveal_pinned_section(&mut self) {}
    fn refresh_upgrade_region(&mut self) {}
    fn check_plugin_updates(&mut self) -> Vec<(String, String)> {
        Vec::new()
    }
    fn list_open_in_apps(&self, _kind: &str, _path: Option<&str>) -> Vec<String> {
        Vec::new()
    }
    fn open_in_app(&mut self, _app_id: &str, _path: &str) -> bool {
        false
    }
    fn default_open_in_target(&self) -> Option<String> {
        None
    }
    fn open_settings_tab(&mut self, _tab: &str) {}
    fn open_login(&mut self) {}
    fn open_provider_settings(&mut self) {}
    fn open_model_picker(&mut self, _target_sid: Option<&str>) {}
    fn open_upgrade(&mut self) {}
    fn toggle_sidebar(&mut self) {}
    fn toggle_right_panel(&mut self) {}
    fn toggle_terminal(&mut self) {}
    fn cycle_panel_tab(&mut self, _direction: i32) -> bool {
        false
    }
    fn close_panel_tab(&mut self, _tab_id: &str) {}
    fn show_panel(&mut self) {}
    fn hide_panel(&mut self) {}
    fn open_diff_detail(&mut self) {}
    fn open_files_panel(&mut self) {}
    fn open_file_preview(&mut self, _path: &str) {}
    fn open_browser_url(&mut self, _url: &str) {}
    fn open_term_tab(&mut self, _cwd: Option<&str>) -> Option<String> {
        None
    }
    fn open_side_chat_tab(&mut self, _content: Option<&str>) -> (Option<String>, Option<String>, bool) {
        (None, None, false)
    }
    fn move_terminal_to_panel(&mut self, _pty_id: &str, _index: usize) -> bool {
        false
    }
    fn navigate_history(&mut self, _direction: &str) {}
    fn capture_screenshot(&mut self) -> Option<(Vec<u8>, String, String)> {
        None
    }
    fn insert_screenshot_annotation(&mut self, _bytes_len: usize, _comment: &str) -> bool {
        false
    }
    fn insert_composer_quote(&mut self, _quote: &str, _comment: Option<&str>, _source: Option<&str>) -> bool {
        false
    }
    fn load_composer_for_edit(&mut self, _text: &str, _attachments: &[Value]) {}
    fn clear_composer_after_dispatch(&mut self) {}
    fn focus_composer(&mut self) {}
    fn focus_goal(&mut self) {}
    fn close_dock_panel(&mut self) {}
    fn toggle_debug_context(&mut self) {}
    fn select_all_region(&mut self) {}
    fn composer_menu_edit(&mut self, _command: &str) -> bool {
        false
    }
    fn ensure_chat_ready(&mut self) -> String {
        "ok".to_string()
    }
    fn send_prompt(&mut self, _text: &str, _force_queue: bool) -> String {
        "accepted".to_string()
    }
    fn steer_prompt(&mut self, _text: &str) -> String {
        "accepted".to_string()
    }
    fn steer_queued(&mut self, _id: &str) -> bool {
        true
    }
    fn abort_current_prompt(&mut self) {}
    fn undo_turn(&mut self, _turn_id: &str) -> bool {
        true
    }
    fn select_model(&mut self, _model_id: &str) {}
    fn set_thinking(&mut self, _level: &str) {}
    fn set_permission(&mut self, _mode: &str) {}
    fn set_color_scheme(&mut self, _scheme: &str) {}
    fn set_font_scale(&mut self, _scale: &str) {}
    fn set_plan_mode(&mut self, _enabled: bool) {}
    fn set_spec_mode(&mut self, _enabled: bool) {}
    fn set_swarm_mode(&mut self, _enabled: bool) {}
    fn set_tower_mode(&mut self, _enabled: bool) {}
    fn set_hello_world_mode(&mut self, _enabled: bool, _task: Option<&str>) -> bool {
        true
    }
    fn create_session(&mut self) -> bool {
        true
    }
    fn open_workspace_draft(&mut self, _workspace_id: &str) -> bool {
        true
    }
    fn select_session(&mut self, _session_id: &str, _source: &str) -> bool {
        true
    }
    fn add_workspace(&mut self, _root: &str) -> bool {
        true
    }
    fn delete_workspace(&mut self, _id: &str) -> bool {
        true
    }
    fn create_workspace(&mut self, _name: &str, _dirs: &[String], _host_id: Option<&str>) -> Option<String> {
        Some("ws_new".to_string())
    }
    fn save_workspace(&mut self, _id: &str, _name: &str, _dirs: &[String]) -> bool {
        true
    }
    fn fetch_project_config_dirs(&self, _primary: &str, _host_id: Option<&str>) -> Vec<String> {
        Vec::new()
    }
    fn pick_workspace_dirs(&mut self) -> Vec<String> {
        Vec::new()
    }
    fn update_config(&mut self, _patch: &Value) -> bool {
        true
    }
    fn check_auth(&mut self) {}
    fn logout(&mut self) {}
    fn start_oauth_login(&mut self, _region: Option<&str>) -> Value {
        Value::Null
    }
    fn poll_oauth_login(&mut self) -> Value {
        Value::Null
    }
    fn cancel_oauth_login(&mut self) {}
    fn get_oauth_region(&self) -> Option<String> {
        None
    }
    fn save_markdown_download(&mut self, _filename: &str, _markdown: &str) -> bool {
        true
    }
    fn show_selection_context_menu(&mut self, _text: &str) {}
    fn trigger_browser_ui_respond(&mut self, _request_id: &str, _ok: bool, _payload: Value) {}
    fn open_file_attachment(&mut self, _file_id: &str, _name: &str, _media_type: Option<&str>) -> bool {
        true
    }
    fn track_event(&mut self, _name: &str, _props: Value) {}
}

#[derive(Clone, Debug, Default)]
pub struct DesktopAppShellHost {
    pub notifications: Vec<(String, String)>,
    pub last_copied: Option<String>,
    pub active_settings_tab: Option<String>,
    pub color_scheme: Option<String>,
    pub font_scale: Option<String>,
}

impl AppShellHost for DesktopAppShellHost {
    fn translate(&self, key: &str) -> String {
        let locale = crate::apps::desktop::src::main::app::ui_state::initial_locale();
        let app_locale = match locale.as_str() {
            "zh-CN" | "zh" => crate::packages::app_i18n::src::i18n::Locale::Zh,
            _ => crate::packages::app_i18n::src::i18n::Locale::En,
        };
        crate::packages::app_i18n::src::i18n::t(app_locale, key).to_string()
    }
    fn notify(&mut self, severity: &str, title: &str) {
        self.notifications.push((severity.to_string(), title.to_string()));
    }
    fn copy_text(&mut self, text: &str) -> bool {
        self.last_copied = Some(text.to_string());
        true
    }
    fn open_settings_tab(&mut self, tab: &str) {
        self.active_settings_tab = Some(tab.to_string());
    }
    fn set_color_scheme(&mut self, scheme: &str) {
        self.color_scheme = Some(scheme.to_string());
        let path = crate::apps::desktop::src::main::app::ui_state::default_ui_state_file();
        crate::apps::desktop::src::main::app::ui_state::write_ui_state_patch(
            &[("colorScheme".to_string(), Some(json!(scheme)))],
            &path,
        );
    }
    fn set_font_scale(&mut self, scale: &str) {
        self.font_scale = Some(scale.to_string());
    }
    fn track_event(&mut self, name: &str, props: Value) {
        crate::apps::desktop::src::main::diagnostics::track::track_desktop_event(name, props);
    }
}

pub struct AppShellController {
    pub state: AppShellState,
    pub workspace_dialog: Option<AppShellWorkspaceDialogState>,
    pub workspace_dialog_busy: bool,
    pub feedback_target: Option<AppShellFeedbackTarget>,
    pub pending_quote_inserts: Vec<AppShellPendingQuote>,
    pub pending_screenshot_inserts: Vec<AppShellPendingScreenshot>,
    pub screenshot_in_flight: bool,
    pub awaiting_hotkey_screenshot_result: bool,
    pub hotkey_screenshot_target_session_id: Option<String>,
    pub last_consumed_screenshot_capture_id: Option<String>,
    pub send_generation: u64,
    pub prompt_dispatch_in_flight: u64,
    pub prompt_dispatch_sequence: u64,
    pub startup_update_check_done: bool,
    pub notified_plugin_versions: HashMap<String, String>,
    pub media_lightbox_url: Option<String>,
    pub media_lightbox_index: Option<usize>,
    pub start_permission_choice: Option<String>,
    pub browser_annotation_listener_released: bool,
    pub browser_close_listener_released: bool,
    pub browser_open_link_listener_released: bool,
    pub app_height_raf_scheduled: bool,
}

impl AppShellController {
    pub fn new(state: AppShellState) -> Self {
        Self {
            state,
            workspace_dialog: None,
            workspace_dialog_busy: false,
            feedback_target: None,
            pending_quote_inserts: Vec::new(),
            pending_screenshot_inserts: Vec::new(),
            screenshot_in_flight: false,
            awaiting_hotkey_screenshot_result: false,
            hotkey_screenshot_target_session_id: None,
            last_consumed_screenshot_capture_id: None,
            send_generation: 0,
            prompt_dispatch_in_flight: 0,
            prompt_dispatch_sequence: 0,
            startup_update_check_done: false,
            notified_plugin_versions: HashMap::new(),
            media_lightbox_url: None,
            media_lightbox_index: None,
            start_permission_choice: None,
            browser_annotation_listener_released: false,
            browser_close_listener_released: false,
            browser_open_link_listener_released: false,
            app_height_raf_scheduled: false,
        }
    }

    // 1. releaseBrowserAnnotationRequest
    pub fn release_browser_annotation_request(&mut self) {
        self.browser_annotation_listener_released = true;
    }

    // 2. releaseBrowserOpenLinkRequest
    pub fn release_browser_open_link_request(&mut self) {
        self.browser_open_link_listener_released = true;
    }

    // 3. releaseBrowserCloseRequest
    pub fn release_browser_close_request(&mut self) {
        self.browser_close_listener_released = true;
    }

    // 4. openGoalQueueManager
    pub fn open_goal_queue_manager(&mut self, host: &mut dyn AppShellHost) -> bool {
        let Some(sid) = self.state.active_session_id.clone() else {
            host.notify("warning", &host.translate("commands.goal.queue.requiresSession"));
            return false;
        };
        self.state.goal_queue_manager_open = true;
        host.load_goal_queue(&sid);
        true
    }

    // 5. runGoalQueueAction
    pub fn run_goal_queue_action<F>(&mut self, action: F) -> bool
    where
        F: FnOnce(&str) -> bool,
    {
        let Some(sid) = self.state.active_session_id.clone() else {
            return false;
        };
        if self.state.goal_queue_busy {
            return false;
        }
        self.state.goal_queue_busy = true;
        let ok = action(&sid);
        self.state.goal_queue_busy = false;
        ok
    }

    // 6. onGoalQueueMove
    pub fn on_goal_queue_move(&mut self, host: &mut dyn AppShellHost, goal_id: &str, direction: &str) -> bool {
        self.run_goal_queue_action(|sid| host.move_goal_queue_item(sid, goal_id, direction))
    }

    // 7. onGoalQueueRemove
    pub fn on_goal_queue_remove(&mut self, host: &mut dyn AppShellHost, goal_id: &str) -> bool {
        self.run_goal_queue_action(|sid| host.remove_goal_queue_item(sid, goal_id))
    }

    // 8. onGoalQueueEdit
    pub fn on_goal_queue_edit(&mut self, host: &mut dyn AppShellHost, goal_id: &str, objective: &str, criterion: &str) -> bool {
        self.run_goal_queue_action(|sid| host.update_goal_queue_item(sid, goal_id, objective, criterion))
    }

    // 9. pushEngineLocale
    pub fn push_engine_locale(&self, host: &mut dyn AppShellHost) {
        let lang = if self.state.locale == "zh" { "zh" } else { "en" };
        if host.set_engine_locale(lang).is_err() {
            host.notify("warning", &host.translate("settings.engineLocaleFailed"));
        }
    }

    // 10. askStartPermission
    pub fn ask_start_permission(&mut self, kind: &str, current: &str, allow_manual: bool) {
        self.state.start_permission_kind = kind.to_string();
        self.state.start_permission_current = current.to_string();
        self.state.start_permission_allow_manual = allow_manual;
        self.state.start_permission_open = true;
        self.start_permission_choice = None;
    }

    // 11. finishStartPermission
    pub fn finish_start_permission(&mut self, choice: Option<&str>) {
        self.state.start_permission_open = false;
        self.start_permission_choice = choice.map(str::to_string);
    }

    // 12. terminalBucketKey
    pub fn terminal_bucket_key(session_id: &str, workspace_id: Option<&str>) -> String {
        if session_id.is_empty() {
            format!("draft:{}", workspace_id.unwrap_or("none"))
        } else {
            session_id.to_string()
        }
    }

    // 13. togglePinFromHeader
    pub fn toggle_pin_from_header(&self, host: &mut dyn AppShellHost, id: &str, already_pinned: bool) {
        if !already_pinned {
            host.reveal_pinned_section();
        }
        host.toggle_pin_session(id);
    }

    // 14. setAppHeight
    pub fn set_app_height(&self, host: &mut dyn AppShellHost, height: f64, top: f64) {
        host.set_viewport_vars(height, top);
    }

    // 15. syncAppHeight
    pub fn sync_app_height(&mut self, host: &mut dyn AppShellHost, height: f64, top: f64) {
        if self.app_height_raf_scheduled {
            return;
        }
        self.app_height_raf_scheduled = true;
        self.set_app_height(host, height, top);
        self.app_height_raf_scheduled = false;
    }

    // 16. refreshUpgradeRegion
    pub fn refresh_upgrade_region(&self, host: &mut dyn AppShellHost) {
        host.refresh_upgrade_region();
    }

    // 17. notifyPluginUpdatesOnce
    pub fn notify_plugin_updates_once(&mut self, host: &mut dyn AppShellHost) {
        if self.startup_update_check_done {
            return;
        }
        self.startup_update_check_done = true;
        let updates = host.check_plugin_updates();
        let unseen: Vec<(String, String)> = updates
            .into_iter()
            .filter(|(id, version)| self.notified_plugin_versions.get(id) != Some(version))
            .collect();
        if unseen.is_empty() {
            return;
        }
        for (id, version) in &unseen {
            self.notified_plugin_versions.insert(id.clone(), version.clone());
        }
        host.notify("info", &host.translate("settings.plugins.updatesFound"));
    }

    // 18. openWorkspaceInDefaultApp
    pub fn open_workspace_in_default_app(&self, host: &mut dyn AppShellHost) -> bool {
        let Some(root) = self.state.active_workspace_root.as_deref() else {
            return false;
        };
        let apps = host.list_open_in_apps("folder", Some(root));
        let target = host
            .default_open_in_target()
            .filter(|id| apps.contains(id))
            .or_else(|| apps.into_iter().next());
        let Some(app_id) = target else {
            return false;
        };
        host.open_in_app(&app_id, root)
    }

    // 19. runShortcutAction
    pub fn run_shortcut_action(&mut self, host: &mut dyn AppShellHost, id: &str, source: &str) {
        host.track_event("action_invoked", serde_json::json!({ "action": id, "source": source }));
        match id {
            "openSettings" => {
                if self.state.is_mobile {
                    self.state.show_mobile_settings = !self.state.show_mobile_settings;
                } else {
                    self.state.show_settings = !self.state.show_settings;
                }
            }
            "toggleSidebar" => host.toggle_sidebar(),
            "toggleRightPanel" => self.toggle_right_panel(host),
            "newSession" => {
                self.state.session_intent = Some(source.to_string());
                self.handle_create_session(host);
            }
            "closeSessionView" => {
                if !self.state.active_overlay_open && self.state.panel_visible {
                    if let Some(tab_id) = self.state.panel_active_tab_id.clone() {
                        host.close_panel_tab(&tab_id);
                        return;
                    }
                }
                if !self.state.active_overlay_open && (self.state.main_view != "chat" || self.state.active_session_id.is_some()) {
                    self.handle_create_session(host);
                } else {
                    self.hide_window_from_shortcut(host);
                }
            }
            "toggleSideChat" => self.toggle_btw_panel(host),
            "openFolder" => self.request_workspace_dialog(None),
            "openInDefaultApp" => {
                let _ = self.open_workspace_in_default_app(host);
            }
            "newTerminalTab" => {
                let _ = self.open_term_tab(host);
            }
            "toggleTerminal" => {
                if !self.state.is_mobile {
                    host.toggle_terminal();
                }
            }
            "nextPanelTab" => {
                let _ = host.cycle_panel_tab(1);
            }
            "previousPanelTab" => {
                let _ = host.cycle_panel_tab(-1);
            }
            "openDiffTab" => {
                if self.state.active_session_id.is_some() {
                    host.open_diff_detail();
                }
            }
            "toggleFilesPanel" => {
                if self.state.panel_visible && self.state.panel_active_tab_type.as_deref() == Some("files") {
                    host.hide_panel();
                } else {
                    host.open_files_panel();
                }
            }
            "navigateBack" => host.navigate_history("back"),
            "navigateForward" => host.navigate_history("forward"),
            "captureScreenshot" => self.handle_screenshot(host),
            "toggleDebugContext" => host.toggle_debug_context(),
            _ => {}
        }
    }

    // 20. hideWindowFromShortcut
    pub fn hide_window_from_shortcut(&self, host: &mut dyn AppShellHost) {
        if self.state.desktop_bridge {
            host.hide_window();
        } else {
            host.close_window();
        }
    }

    // 21. selectAllFromMenu
    pub fn select_all_from_menu(&self, host: &mut dyn AppShellHost) {
        host.select_all_region();
    }

    // 22. undoRedoFromMenu
    pub fn undo_redo_from_menu(&self, host: &mut dyn AppShellHost, command: &str) -> bool {
        host.composer_menu_edit(command)
    }

    // 23. onShortcutKeydown
    pub fn on_shortcut_keydown(&mut self, host: &mut dyn AppShellHost, action_id: &str, is_composing: bool, repeat: bool) -> bool {
        if is_composing || repeat {
            return false;
        }
        if self.state.active_overlay_open
            && action_id != "closeSessionView"
            && !(action_id == "openSettings" && (self.state.show_settings || self.state.show_mobile_settings))
        {
            return false;
        }
        self.run_shortcut_action(host, action_id, "shortcut");
        true
    }

    // 24. navigateHistory
    pub fn navigate_history(&mut self, host: &mut dyn AppShellHost, direction: &str) {
        if self.state.active_overlay_open {
            return;
        }
        let id = if direction == "back" { "navigateBack" } else { "navigateForward" };
        self.run_shortcut_action(host, id, "button");
    }

    // 25. onHistoryMouseButton
    pub fn on_history_mouse_button(&mut self, host: &mut dyn AppShellHost, button: u8) -> bool {
        if !self.state.desktop_bridge || (button != 3 && button != 4) {
            return false;
        }
        self.navigate_history(host, if button == 3 { "back" } else { "forward" });
        true
    }

    // 26. browserAutomationUiState
    pub fn browser_automation_ui_state(&self, session_id: &str) -> Value {
        let tabs: Vec<Value> = self
            .state
            .browser_tabs
            .iter()
            .filter(|t| t.session_id == session_id)
            .map(|t| serde_json::json!({ "tabId": t.tab_id, "browserId": t.browser_id }))
            .collect();
        let viewing = self.state.active_session_id.as_deref() == Some(session_id);
        let controlled = self
            .state
            .browser_tabs
            .iter()
            .find(|t| t.session_id == session_id && t.controlled_status == "running");
        serde_json::json!({
            "panelVisible": viewing && self.state.panel_visible,
            "activeTabId": if viewing && self.state.panel_active_tab_type.as_deref() == Some("browser") {
                self.state.panel_active_tab_id.clone()
            } else {
                None
            },
            "controlledTabId": controlled.map(|t| t.tab_id.clone()),
            "controlledLeaseId": controlled.and_then(|t| t.controlled_lease_id.clone()),
            "tabs": tabs,
            "permissionMode": self.state.permission,
        })
    }

    // 27. handleBrowserAutomationUiRequest
    pub fn handle_browser_automation_ui_request(&mut self, host: &mut dyn AppShellHost, request_id: &str, session_id: &str, action: &str, tab_id: Option<&str>) {
        match action {
            "activate_panel" | "switch_tab" => {
                self.state.panel_visible = true;
                if let Some(id) = tab_id {
                    self.state.panel_active_tab_id = Some(id.to_string());
                }
            }
            "create_tab" => {
                let new_id = format!("btab_{}", self.state.browser_tabs.len() + 1);
                let browser_id = format!("browser_{}", self.state.browser_tabs.len() + 1);
                self.state.browser_tabs.push(AppShellBrowserTabState {
                    tab_id: new_id.clone(),
                    browser_id,
                    session_id: session_id.to_string(),
                    controlled_status: "running".to_string(),
                    ..Default::default()
                });
                self.state.panel_active_tab_id = Some(new_id);
            }
            "release_tab" => {
                if let Some(id) = tab_id {
                    if let Some(t) = self.state.browser_tabs.iter_mut().find(|t| t.session_id == session_id && t.tab_id == id) {
                        t.controlled_status = "idle".to_string();
                        t.controlled_lease_id = None;
                    }
                }
            }
            "close_tab" => {
                if let Some(id) = tab_id {
                    self.state.browser_tabs.retain(|t| !(t.session_id == session_id && t.tab_id == id));
                }
            }
            _ => {}
        }
        let state = self.browser_automation_ui_state(session_id);
        host.trigger_browser_ui_respond(request_id, true, state);
    }

    // 28. toggleBtwPanel
    pub fn toggle_btw_panel(&mut self, host: &mut dyn AppShellHost) {
        if self.state.panel_active_tab_type.as_deref() == Some("btw") && self.state.panel_visible {
            host.hide_panel();
            self.state.panel_visible = false;
            return;
        }
        if self.state.active_session_id.is_none() {
            host.notify("warning", &host.translate("sideChat.requiresSession"));
            return;
        }
        let _ = host.open_side_chat_tab(None);
    }

    // 29. openBtwFromPanel
    pub fn open_btw_from_panel(&self, host: &mut dyn AppShellHost) -> (Option<String>, Option<String>) {
        if self.state.active_session_id.is_none() {
            host.notify("warning", &host.translate("sideChat.requiresSession"));
            return (None, None);
        }
        let (sid, aid, _) = host.open_side_chat_tab(None);
        (sid, aid)
    }

    // 30. focusHandoffAfterReap
    pub fn focus_handoff_after_reap(&self, host: &mut dyn AppShellHost, reaped_active: bool, focus_was_inside: bool) {
        if focus_was_inside && reaped_active {
            host.focus_composer();
        }
    }

    // 31. reapFocusSnapshot
    pub fn reap_focus_snapshot(&self, reaped_ids: &[String], focus_was_inside: bool) -> (bool, bool) {
        let reaped_active = self
            .state
            .panel_active_tab_id
            .as_deref()
            .map(|active| reaped_ids.iter().any(|id| id == active))
            .unwrap_or(false);
        (reaped_active, focus_was_inside)
    }

    // 32. reapPanelTabs
    pub fn reap_panel_tabs(&mut self, host: &mut dyn AppShellHost, ids: &[String], focus_was_inside: bool) {
        if ids.is_empty() {
            return;
        }
        let (reaped_active, inside) = self.reap_focus_snapshot(ids, focus_was_inside);
        for id in ids {
            host.close_panel_tab(id);
        }
        self.focus_handoff_after_reap(host, reaped_active, inside);
    }

    // 33. openFileTarget
    pub fn open_file_target(&self, host: &mut dyn AppShellHost, path: &str) {
        host.open_file_preview(path);
    }

    // 34. openTermTab
    pub fn open_term_tab(&self, host: &mut dyn AppShellHost) -> Option<String> {
        if self.state.is_mobile {
            return None;
        }
        host.open_term_tab(self.state.active_workspace_root.as_deref())
    }

    // 35. moveTerminalToPanel
    pub fn move_terminal_to_panel(&self, host: &mut dyn AppShellHost, pty_id: &str, index: usize) -> bool {
        host.move_terminal_to_panel(pty_id, index)
    }

    // 36. closeDockWorkPanel
    pub fn close_dock_work_panel(&self, host: &mut dyn AppShellHost) {
        host.close_dock_panel();
    }

    // 37. toggleRightPanel
    pub fn toggle_right_panel(&mut self, host: &mut dyn AppShellHost) {
        host.track_event("session_menu_action", serde_json::json!({ "action": "togglePanel" }));
        if self.state.panel_visible {
            host.hide_panel();
            self.state.panel_visible = false;
        } else {
            host.show_panel();
            self.state.panel_visible = true;
        }
    }

    // 38. onOpenMedia
    pub fn on_open_media(&mut self, url: &str, index: Option<usize>) {
        self.media_lightbox_url = Some(url.to_string());
        self.media_lightbox_index = index;
    }

    // 39. applyTerminalHeightLive
    pub fn apply_terminal_height_live(&self, host: &mut dyn AppShellHost, height: f64) {
        host.set_terminal_height_var(height);
    }

    // 40. onTerminalWindowResize
    pub fn on_terminal_window_resize(&mut self, host: &mut dyn AppShellHost, viewport_height: f64) {
        self.state.viewport_height = viewport_height;
        let max_h = APP_TERMINAL_MIN.max((viewport_height * 0.6).round());
        if self.state.terminal_height > max_h {
            self.state.terminal_height = max_h;
            host.set_terminal_height_var(max_h);
        }
    }

    // 41. openSessionInfoTab
    pub fn open_session_info_tab(&mut self, host: &mut dyn AppShellHost, tab_type: &str) {
        match tab_type {
            "diff" => host.open_diff_detail(),
            "files" => host.open_files_panel(),
            "term" => {
                let _ = self.open_term_tab(host);
            }
            "btw" => {
                let _ = self.open_btw_from_panel(host);
            }
            _ => host.show_panel(),
        }
    }

    // 42. armSideChatFocusForPanel
    pub fn arm_side_chat_focus_for_panel(&self) -> bool {
        !self.state.is_mobile && !self.state.active_overlay_open
    }

    // 43. onMobileFocusGoal
    pub fn on_mobile_focus_goal(&mut self, host: &mut dyn AppShellHost) {
        self.state.show_mobile_settings = false;
        host.focus_goal();
    }

    // 44. cliImportCountBucket
    pub fn cli_import_count_bucket(n: usize) -> &'static str {
        if n == 0 {
            "0"
        } else if n <= 3 {
            "1-3"
        } else if n <= 10 {
            "4-10"
        } else if n <= 30 {
            "11-30"
        } else {
            "31+"
        }
    }

    // 45. onCliSessionImportTrack
    pub fn on_cli_session_import_track(&self, host: &mut dyn AppShellHost, event: &str, count: usize) {
        if event == "opened" {
            host.track_event(
                "cli_session_import_dialog_opened",
                serde_json::json!({ "candidate_count_bucket": Self::cli_import_count_bucket(count) }),
            );
        } else {
            host.track_event(
                "cli_session_import_completed",
                serde_json::json!({ "selected_count_bucket": Self::cli_import_count_bucket(count) }),
            );
        }
    }

    // 46. openGlobalFeedback
    pub fn open_global_feedback(&mut self, host: &mut dyn AppShellHost, source: &str) -> bool {
        if self.feedback_target.is_some() {
            return false;
        }
        if !self.state.signed_in {
            host.open_login();
            return false;
        }
        self.feedback_target = Some(AppShellFeedbackTarget {
            source: source.to_string(),
            session_id: self.state.active_session_id.clone(),
        });
        true
    }

    // 47. openSettingsAt
    pub fn open_settings_at(&mut self, tab: Option<&str>) {
        self.state.settings_initial_tab = tab.map(str::to_string);
        self.state.settings_shortcut_action = None;
        self.state.browser_settings_requested = false;
        self.state.settings_browser_section = "settings".to_string();
        self.state.settings_plugins_target = None;
        self.state.show_settings = true;
    }

    // 48. waitForWorkspaceSkills
    pub fn wait_for_workspace_skills(&self) -> bool {
        !self.state.skills.is_empty()
    }

    // 49. openNewSessionFromInternalPage
    pub fn open_new_session_from_internal_page(&mut self, host: &mut dyn AppShellHost, model_id: Option<&str>, prompt: Option<&str>) {
        self.handle_create_session(host);
        if let Some(id) = model_id {
            host.select_model(id);
        }
        if let Some(text) = prompt.filter(|s| !s.is_empty()) {
            host.load_composer_for_edit(text, &[]);
            host.focus_composer();
        }
    }

    // 50. confirmLogout
    pub fn confirm_logout(&self, host: &mut dyn AppShellHost) -> bool {
        let ok = host.confirm(
            &host.translate("sidebar.logoutConfirmTitle"),
            &host.translate("sidebar.logoutConfirmMessage"),
            "danger",
        );
        if ok {
            host.logout();
            host.refresh_upgrade_region();
        }
        ok
    }

    // 51. openBrowserSettings
    pub fn open_browser_settings(&mut self, section: &str) {
        self.state.settings_initial_tab = None;
        self.state.browser_settings_requested = true;
        self.state.settings_browser_section = section.to_string();
        self.state.show_settings = true;
    }

    // 52. openBrowserUrlFromSettings
    pub fn open_browser_url_from_settings(&mut self, host: &mut dyn AppShellHost, url: &str) {
        self.state.show_settings = false;
        self.state.settings_initial_tab = None;
        self.state.settings_browser_section = "settings".to_string();
        host.open_browser_url(url);
    }

    // 53. onAttachmentOpen
    pub fn on_attachment_open(&mut self, host: &mut dyn AppShellHost, kind: &str, url: &str, file_id: Option<&str>, name: &str, media_type: Option<&str>) {
        if kind == "image" || kind == "video" {
            self.on_open_media(url, None);
            return;
        }
        if let Some(fid) = file_id {
            let _ = host.open_file_attachment(fid, name, media_type);
        }
    }

    // 54. confirmDeleteWorkspace
    pub fn confirm_delete_workspace(&self, host: &mut dyn AppShellHost, id: &str) -> bool {
        let ok = host.confirm(
            &host.translate("sidebar.removeWorkspace"),
            &host.translate("workspace.removeAction"),
            "danger",
        );
        if ok {
            host.delete_workspace(id)
        } else {
            false
        }
    }

    // 55. handleUpdateConfig
    pub fn handle_update_config(&mut self, host: &mut dyn AppShellHost, patch: &Value) -> bool {
        self.state.config_saving = true;
        let saved = host.update_config(patch);
        if saved {
            host.check_auth();
        }
        self.state.config_saving = false;
        saved
    }

    // 56. handleStartOAuthLogin
    pub fn handle_start_oauth_login(&self, host: &mut dyn AppShellHost, region: Option<&str>) -> Value {
        host.start_oauth_login(region)
    }

    // 57. handlePollOAuthLogin
    pub fn handle_poll_oauth_login(&self, host: &mut dyn AppShellHost) -> Value {
        host.poll_oauth_login()
    }

    // 58. handleCancelOAuthLogin
    pub fn handle_cancel_oauth_login(&self, host: &mut dyn AppShellHost) {
        host.cancel_oauth_login();
    }

    // 59. handleGetOAuthRegion
    pub fn handle_get_oauth_region(&self, host: &dyn AppShellHost) -> Option<String> {
        host.get_oauth_region()
    }

    // 60. handleWizardLoginSuccess
    pub fn handle_wizard_login_success(&self, host: &mut dyn AppShellHost) {
        host.check_auth();
        host.refresh_upgrade_region();
    }

    // 61. handleEditMessage
    pub fn handle_edit_message(&self, host: &mut dyn AppShellHost, turn_id: &str, text: &str, attachments: &[Value]) -> bool {
        if !host.undo_turn(turn_id) {
            return false;
        }
        host.load_composer_for_edit(text, attachments);
        true
    }

    // 62. undoDefaultSkillPath
    pub fn undo_default_skill_path(&self, name: &str) -> Option<String> {
        let lower = name.to_lowercase();
        self.state
            .skills
            .iter()
            .find(|(n, _)| n.to_lowercase() == lower)
            .map(|(_, p)| p.clone())
    }

    // 63. openUndoSelector
    pub fn open_undo_selector(&mut self, host: &mut dyn AppShellHost) -> bool {
        if self.state.working {
            host.notify("warning", &host.translate("commands.undo.cannotWhileStreaming"));
            return false;
        }
        if self.state.undo_choices.is_empty() {
            host.notify("info", &host.translate("commands.undo.nothingToUndo"));
            return false;
        }
        self.state.show_undo_dialog = true;
        true
    }

    // 64. handleUndoChoice
    pub fn handle_undo_choice(&mut self, host: &mut dyn AppShellHost, choice: &AppShellUndoChoice) -> bool {
        self.state.show_undo_dialog = false;
        self.handle_edit_message(host, &choice.turn_id, &choice.text, &choice.attachments)
    }

    // 65. handleInterrupt
    pub fn handle_interrupt(&self, host: &mut dyn AppShellHost) {
        host.abort_current_prompt();
    }

    // 66. handleQuoteAction
    pub fn handle_quote_action(&mut self, host: &mut dyn AppShellHost, quote: &str, comment: Option<&str>, source: Option<&str>) {
        if !host.insert_composer_quote(quote, comment, source) {
            self.pending_quote_inserts.push(AppShellPendingQuote {
                quote: quote.to_string(),
                comment: comment.map(str::to_string),
                source: source.map(str::to_string),
                session_id: self.state.active_session_id.clone(),
            });
        }
    }

    // 67. consumeScreenshotResult
    pub fn consume_screenshot_result(&mut self, host: &mut dyn AppShellHost, status: &str, bytes_len: usize, comment: &str, capture_id: Option<&str>, target_sid: Option<&str>) {
        if let Some(cid) = capture_id.filter(|s| !s.is_empty()) {
            if self.last_consumed_screenshot_capture_id.as_deref() == Some(cid) {
                return;
            }
            self.last_consumed_screenshot_capture_id = Some(cid.to_string());
        }
        match status {
            "ok" => {
                let can_insert = target_sid == self.state.active_session_id.as_deref() && self.state.has_active_composer;
                if can_insert && host.insert_screenshot_annotation(bytes_len, comment.trim()) {
                    host.focus_composer();
                } else {
                    self.pending_screenshot_inserts.push(AppShellPendingScreenshot {
                        bytes_len,
                        comment: comment.trim().to_string(),
                        session_id: target_sid.map(str::to_string),
                    });
                }
            }
            "error" => host.notify("warning", &host.translate("composer.screenshotFailed")),
            _ => {}
        }
    }

    // 68. handleScreenshot
    pub fn handle_screenshot(&mut self, host: &mut dyn AppShellHost) {
        if self.screenshot_in_flight {
            return;
        }
        let target_sid = self.state.active_session_id.clone();
        self.screenshot_in_flight = true;
        if let Some((bytes, comment, capture_id)) = host.capture_screenshot() {
            self.consume_screenshot_result(host, "ok", bytes.len(), &comment, Some(&capture_id), target_sid.as_deref());
        }
        self.screenshot_in_flight = false;
    }

    // 69. armHotkeyScreenshot
    pub fn arm_hotkey_screenshot(&mut self) {
        self.hotkey_screenshot_target_session_id = self.state.active_session_id.clone();
        self.awaiting_hotkey_screenshot_result = true;
    }

    // 70. consumeHotkeyScreenshotResult
    pub fn consume_hotkey_screenshot_result(&mut self, host: &mut dyn AppShellHost, status: &str, bytes_len: usize, comment: &str, capture_id: Option<&str>) {
        if !self.awaiting_hotkey_screenshot_result {
            return;
        }
        self.awaiting_hotkey_screenshot_result = false;
        if self.screenshot_in_flight {
            return;
        }
        let target = self.hotkey_screenshot_target_session_id.clone();
        self.consume_screenshot_result(host, status, bytes_len, comment, capture_id, target.as_deref());
    }

    // 71. toEditableAttachments
    pub fn to_editable_attachments(atts: &[Value]) -> Vec<Value> {
        atts.to_vec()
    }

    // 72. actOnGateVerdict
    pub fn act_on_gate_verdict(&self, host: &mut dyn AppShellHost, verdict: &str, target_sid: Option<&str>) {
        if verdict == "ok" {
            return;
        }
        let title_key = match verdict {
            "login" => "login.requiredTitle",
            "upgrade" => "login.upgradeRequiredTitle",
            "pick-model" => "login.pickModelTitle",
            _ => "login.configureModelsTitle",
        };
        if !host.confirm(&host.translate(title_key), "", "primary") {
            return;
        }
        match verdict {
            "login" => host.open_login(),
            "upgrade" => host.open_upgrade(),
            "pick-model" => host.open_model_picker(target_sid),
            _ => host.open_provider_settings(),
        }
    }

    // 73. passAuthGate
    pub fn pass_auth_gate(&self, host: &mut dyn AppShellHost, text: &str, attachments: &[Value], preserve_draft: bool) -> bool {
        let verdict = host.ensure_chat_ready();
        if verdict == "ok" {
            return true;
        }
        if !preserve_draft {
            host.load_composer_for_edit(text, attachments);
        }
        if verdict != "server-auth-required" {
            self.act_on_gate_verdict(host, &verdict, self.state.active_session_id.as_deref());
        }
        false
    }

    // 74. passWorkspaceGateForCommand
    pub fn pass_workspace_gate_for_command(&mut self, host: &mut dyn AppShellHost, text: &str, attachments: &[Value], preserve_draft: bool) -> bool {
        if self.state.active_session_id.is_some() || self.state.active_workspace_id.is_some() {
            return true;
        }
        let pick = host.confirm(
            &host.translate("workspace.requiredTitle"),
            &host.translate("workspace.requiredMessage"),
            "primary",
        );
        if !preserve_draft {
            host.load_composer_for_edit(text, attachments);
        }
        if pick {
            self.request_workspace_dialog(None);
        }
        false
    }

    // 75. passCommandGates
    pub fn pass_command_gates(&mut self, host: &mut dyn AppShellHost, text: &str, attachments: &[Value], preserve_draft: bool) -> bool {
        if !self.pass_auth_gate(host, text, attachments, preserve_draft) {
            return false;
        }
        if !self.pass_workspace_gate_for_command(host, text, attachments, preserve_draft) {
            return false;
        }
        true
    }

    // 76. onToggleTower
    pub fn on_toggle_tower(&mut self, host: &mut dyn AppShellHost) {
        self.state.tower_mode = !self.state.tower_mode;
        host.set_tower_mode(self.state.tower_mode);
    }

    // 77. errorMessageOf
    pub fn error_message_of(err: &str) -> String {
        err.to_string()
    }

    // 78. resolveAppModel
    pub fn resolve_app_model(&self, value: &str) -> Option<&AppShellModelEntry> {
        let target = value.trim();
        if target.is_empty() {
            return None;
        }
        self.state.models.iter().find(|m| m.id == target || m.model == target)
    }

    // 79. resolveModel
    pub fn resolve_model(&self, value: &str) -> Option<&AppShellModelEntry> {
        self.resolve_app_model(value)
    }

    // 80. downloadMarkdownFile
    pub fn download_markdown_file(&self, host: &mut dyn AppShellHost, filename: &str, markdown: &str) -> bool {
        host.save_markdown_download(filename, markdown)
    }

    // 81. handleHelpSelectCommand
    pub fn handle_help_select_command(&mut self, host: &mut dyn AppShellHost, cmd: &str, has_arg_hint: bool) {
        self.state.show_help_dialog = false;
        if has_arg_hint {
            host.load_composer_for_edit(&format!("{cmd} "), &[]);
            self.focus_composer_after_draft(host);
        } else {
            self.handle_command(host, cmd, &[]);
        }
    }

    // 82. handleSelectSkillCommand
    pub fn handle_select_skill_command(&mut self, host: &mut dyn AppShellHost, cmd: &str) {
        self.state.show_skills_dialog = false;
        host.load_composer_for_edit(&format!("{cmd} "), &[]);
        self.focus_composer_after_draft(host);
    }

    // 83. runHelloWorldSubcommand
    pub fn run_hello_world_subcommand(&mut self, host: &mut dyn AppShellHost, kind: &str, arg: &str) -> bool {
        if kind == "status" {
            self.state.show_hello_world_dialog = true;
            return true;
        }
        if kind == "waive" && arg.is_empty() {
            host.notify("warning", &host.translate("commands.helloWorld.usage"));
            return false;
        }
        true
    }

    // 84. startHelloWorldTask
    pub fn start_hello_world_task(&mut self, host: &mut dyn AppShellHost, task: &str) -> bool {
        if !self.pass_command_gates(host, task, &[], false) {
            return false;
        }
        if !self.state.hello_world_mode {
            if !host.set_hello_world_mode(true, Some(task)) {
                host.notify("warning", &host.translate("commands.helloWorld.enableFailed"));
                return false;
            }
            self.state.hello_world_mode = true;
        }
        let outcome = host.send_prompt(task, false);
        outcome != "rejected"
    }

    // 85. handleCommand
    pub fn handle_command(&mut self, host: &mut dyn AppShellHost, raw_cmd: &str, attachments: &[Value]) {
        let trimmed = raw_cmd.trim();
        let (token, arg) = match trimmed.find(' ') {
            Some(idx) => (&trimmed[..idx], trimmed[idx + 1..].trim()),
            None => (trimmed, ""),
        };
        match token {
            "/model" => {
                if arg.is_empty() {
                    host.open_model_picker(self.state.active_session_id.as_deref());
                } else if let Some(m) = self.resolve_app_model(arg).cloned() {
                    host.select_model(&m.id);
                    self.state.current_model_id = Some(m.id);
                } else {
                    host.notify("warning", &host.translate("commands.model.unknownModel"));
                }
            }
            "/plan" => match arg {
                "on" => host.set_plan_mode(true),
                "off" => host.set_plan_mode(false),
                "" => host.set_plan_mode(true),
                _ => host.notify("warning", &host.translate("commands.plan.unknownSubcommand")),
            },
            "/spec" => match arg {
                "on" => {
                    self.state.spec_mode = true;
                    host.set_spec_mode(true);
                }
                "off" => {
                    self.state.spec_mode = false;
                    host.set_spec_mode(false);
                }
                "status" => self.state.show_spec_dialog = true,
                "" => {
                    self.state.spec_mode = !self.state.spec_mode;
                    host.set_spec_mode(self.state.spec_mode);
                }
                _ => {}
            },
            "/swarm" => {
                let next = match arg {
                    "on" => true,
                    "off" => false,
                    _ => !self.state.swarm_mode,
                };
                self.state.swarm_mode = next;
                host.set_swarm_mode(next);
            }
            "/tower" => {
                let next = match arg {
                    "on" => true,
                    "off" => false,
                    _ => !self.state.tower_mode,
                };
                self.state.tower_mode = next;
                host.set_tower_mode(next);
            }
            "/permission" => {
                let next = match arg {
                    "manual" | "auto" | "yolo" | "unrestricted" => arg,
                    _ => match self.state.permission.as_str() {
                        "manual" => "auto",
                        "auto" => "yolo",
                        "yolo" => "unrestricted",
                        _ => "manual",
                    },
                };
                self.state.permission = next.to_string();
                host.set_permission(next);
            }
            "/theme" => {
                let next = match arg {
                    "light" | "dark" | "system" => arg,
                    _ => "system",
                };
                self.set_color_scheme_from_settings(host, next, "settings");
            }
            "/new" | "/clear" => self.handle_create_session(host),
            "/sessions" => {
                if self.state.is_mobile {
                    self.state.show_mobile_switcher = true;
                }
            }
            "/stop" => self.handle_interrupt(host),
            "/undo" => {
                let _ = self.open_undo_selector(host);
            }
            "/status" => self.state.show_status_panel = true,
            "/cron" => self.state.show_cron_dialog = true,
            "/tasks" => self.state.show_tasks_dialog = true,
            "/import-sessions" => self.state.show_import_sessions_dialog = true,
            "/usage" => self.state.show_usage_dialog = true,
            "/help" => self.state.show_help_dialog = true,
            "/skills" => self.state.show_skills_dialog = true,
            "/settings" => self.open_settings_at(Some("general")),
            "/mcp" => self.open_settings_at(Some("mcp")),
            "/experiments" => self.open_settings_at(Some("lab")),
            "/superagent" => self.open_settings_at(Some("superagent")),
            "/remote-control" => self.open_settings_at(Some("remoteControl")),
            "/feedback" => {
                let _ = self.open_global_feedback(host, "command");
            }
            "/login" => host.open_login(),
            "/logout" => {
                let _ = self.confirm_logout(host);
            }
            "/worktree" => {
                self.state.worktree_workspace_id = self.state.active_workspace_id.clone();
                self.state.show_worktree_dialog = true;
            }
            "/btw" => {
                if arg.is_empty() {
                    self.toggle_btw_panel(host);
                } else {
                    let _ = host.open_side_chat_tab(Some(arg));
                }
            }
            "/yolo" => {
                let next = if self.state.permission == "yolo" { "manual" } else { "yolo" };
                self.state.permission = next.to_string();
                host.set_permission(next);
            }
            "/auto" => {
                let next = if self.state.permission == "auto" { "manual" } else { "auto" };
                self.state.permission = next.to_string();
                host.set_permission(next);
            }
            "/unrestricted" => {
                let next = if self.state.permission == "unrestricted" { "manual" } else { "unrestricted" };
                self.state.permission = next.to_string();
                host.set_permission(next);
            }
            "/version" => host.notify("info", &format!("{} ({})", self.state.server_version, self.state.backend)),
            _ => {
                let _ = attachments;
            }
        }
    }

    // 86. beginPromptDispatch
    pub fn begin_prompt_dispatch(&mut self) -> u64 {
        self.prompt_dispatch_sequence += 1;
        self.prompt_dispatch_in_flight = self.prompt_dispatch_sequence;
        self.prompt_dispatch_in_flight
    }

    // 87. releasePromptDispatch
    pub fn release_prompt_dispatch(&mut self, owner: u64) {
        if self.prompt_dispatch_in_flight == owner {
            self.prompt_dispatch_in_flight = 0;
        }
    }

    // 88. handleSteer
    pub fn handle_steer(&mut self, host: &mut dyn AppShellHost, text: &str, attachments: &[Value]) {
        if self.prompt_dispatch_in_flight != 0 {
            return;
        }
        let owner = self.begin_prompt_dispatch();
        self.handle_steer_dispatch(host, text, attachments, owner);
        self.release_prompt_dispatch(owner);
    }

    // 89. handleSteerDispatch
    pub fn handle_steer_dispatch(&mut self, host: &mut dyn AppShellHost, text: &str, attachments: &[Value], owner: u64) {
        self.send_generation += 1;
        let generation = self.send_generation;
        let origin_sid = self.state.active_session_id.clone();
        let verdict = host.ensure_chat_ready();
        if verdict != "ok" {
            if verdict != "server-auth-required" {
                self.act_on_gate_verdict(host, &verdict, origin_sid.as_deref());
            }
            self.restore_draft_at_origin(host, origin_sid.as_deref(), text, attachments);
            return;
        }
        self.release_prompt_dispatch(owner);
        host.clear_composer_after_dispatch();
        if host.steer_prompt(text) == "rejected" {
            self.restore_draft_after_failed_send(host, generation, origin_sid.as_deref(), text, attachments);
        }
    }

    // 90. handleSteerQueued
    pub fn handle_steer_queued(&mut self, host: &mut dyn AppShellHost, id: &str) -> bool {
        let verdict = host.ensure_chat_ready();
        if verdict != "ok" {
            if verdict != "server-auth-required" {
                self.act_on_gate_verdict(host, &verdict, self.state.active_session_id.as_deref());
            }
            return false;
        }
        self.send_generation += 1;
        host.steer_queued(id)
    }

    // 91. restoreDraftAtOrigin
    pub fn restore_draft_at_origin(&self, host: &mut dyn AppShellHost, origin_sid: Option<&str>, text: &str, attachments: &[Value]) {
        if self.state.active_session_id.as_deref() == origin_sid {
            host.load_composer_for_edit(text, attachments);
        }
    }

    // 92. restoreDraftAfterFailedSend
    pub fn restore_draft_after_failed_send(&self, host: &mut dyn AppShellHost, generation: u64, origin_sid: Option<&str>, text: &str, attachments: &[Value]) {
        if generation != self.send_generation {
            return;
        }
        self.restore_draft_at_origin(host, origin_sid, text, attachments);
    }

    // 93. handleSubmit
    pub fn handle_submit(&mut self, host: &mut dyn AppShellHost, text: &str, attachments: &[Value], force_queue: bool) {
        if self.prompt_dispatch_in_flight != 0 {
            return;
        }
        let owner = self.begin_prompt_dispatch();
        self.handle_submit_dispatch(host, text, attachments, force_queue, owner);
        self.release_prompt_dispatch(owner);
    }

    // 94. handleSubmitDispatch
    pub fn handle_submit_dispatch(&mut self, host: &mut dyn AppShellHost, text: &str, attachments: &[Value], force_queue: bool, owner: u64) {
        if !self.pass_auth_gate(host, text, attachments, false) {
            return;
        }
        if self.state.active_session_id.is_none() && self.state.active_workspace_id.is_none() {
            let pick = host.confirm(
                &host.translate("workspace.requiredTitle"),
                &host.translate("workspace.requiredMessage"),
                "primary",
            );
            if pick {
                self.request_workspace_dialog(None);
            }
            return;
        }
        if !force_queue {
            self.send_generation += 1;
        }
        let generation = self.send_generation;
        let origin_sid = self.state.active_session_id.clone();
        self.release_prompt_dispatch(owner);
        host.clear_composer_after_dispatch();
        if host.send_prompt(text, force_queue) == "rejected" {
            self.restore_draft_after_failed_send(host, generation, origin_sid.as_deref(), text, attachments);
        }
    }

    // 95. requestWorkspaceDialog
    pub fn request_workspace_dialog(&mut self, host_id: Option<&str>) {
        self.workspace_dialog = Some(AppShellWorkspaceDialogState {
            mode: "create".to_string(),
            id: None,
            name: String::new(),
            dirs: Vec::new(),
            host_id: host_id.map(str::to_string),
            primary_immutable: false,
        });
    }

    // 96. openWorkspaceEditor
    pub fn open_workspace_editor(&mut self, id: &str, name: &str, dirs: Vec<String>, host_id: Option<&str>, primary_immutable: bool) {
        self.workspace_dialog = Some(AppShellWorkspaceDialogState {
            mode: "edit".to_string(),
            id: Some(id.to_string()),
            name: name.to_string(),
            dirs,
            host_id: host_id.map(str::to_string),
            primary_immutable,
        });
    }

    // 97. importProjectConfigDirs
    pub fn import_project_config_dirs(&self, host: &dyn AppShellHost, primary: &str, host_id: Option<&str>) -> Vec<String> {
        host.fetch_project_config_dirs(primary, host_id)
    }

    // 98. pickMoreWorkspaceDirs
    pub fn pick_more_workspace_dirs(&self, host: &mut dyn AppShellHost) -> Vec<String> {
        host.pick_workspace_dirs()
    }

    // 99. closeWorkspaceDialog
    pub fn close_workspace_dialog(&mut self) {
        self.workspace_dialog = None;
    }

    // 100. onWorkspaceDialogSubmit
    pub fn on_workspace_dialog_submit(&mut self, host: &mut dyn AppShellHost, name: &str, dirs: &[String], host_id: Option<&str>) -> bool {
        let Some(dialog) = self.workspace_dialog.clone() else {
            return false;
        };
        self.workspace_dialog_busy = true;
        let ok = if dialog.mode == "create" {
            let created = host.create_workspace(name, dirs, host_id);
            if created.is_some() {
                host.track_event("native_feature_used", serde_json::json!({ "feature": "workspace_picker" }));
                true
            } else {
                false
            }
        } else {
            host.save_workspace(dialog.id.as_deref().unwrap_or(""), name, dirs)
        };
        if ok {
            self.workspace_dialog = None;
        }
        self.workspace_dialog_busy = false;
        ok
    }

    // 101. handleAddWorkspace
    pub fn handle_add_workspace(&mut self, host: &mut dyn AppShellHost, root: &str) -> bool {
        let added = host.add_workspace(root);
        if !added {
            self.state.add_workspace_error = Some(host.translate("workspace.addFailed"));
            self.state.show_add_workspace = true;
        }
        added
    }

    // 102. handleDropWorkspacePaths
    pub fn handle_drop_workspace_paths(&mut self, host: &mut dyn AppShellHost, paths: &[String]) {
        for path in paths {
            if !self.handle_add_workspace(host, path) {
                break;
            }
            host.track_event("native_feature_used", serde_json::json!({ "feature": "workspace_drop" }));
        }
    }

    // 103. openWorkspaceByRoot
    pub fn open_workspace_by_root(&mut self, host: &mut dyn AppShellHost, root: &str, new_chat: bool) {
        if new_chat {
            self.state.show_add_workspace = false;
        }
        if self.handle_add_workspace(host, root) && new_chat {
            self.focus_composer_after_draft(host);
        }
    }

    // 104. focusComposerAfterDraft
    pub fn focus_composer_after_draft(&self, host: &mut dyn AppShellHost) {
        host.focus_composer();
    }

    // 105. openSettingsFromButton
    pub fn open_settings_from_button(&mut self, host: &mut dyn AppShellHost) {
        if !self.state.show_settings {
            self.run_shortcut_action(host, "openSettings", "button");
        }
    }

    // 106. setColorSchemeFromSettings
    pub fn set_color_scheme_from_settings(&mut self, host: &mut dyn AppShellHost, scheme: &str, source_panel: &str) {
        self.state.color_scheme = scheme.to_string();
        host.set_color_scheme(scheme);
        host.track_event("settings_changed", serde_json::json!({ "key": "theme", "value": scheme, "source_panel": source_panel }));
    }

    // 107. setFontScaleFromSettings
    pub fn set_font_scale_from_settings(&mut self, host: &mut dyn AppShellHost, scale: &str, source_panel: &str) {
        self.state.font_scale = scale.to_string();
        host.set_font_scale(scale);
        host.track_event("settings_changed", serde_json::json!({ "key": "font-size", "value": scale, "source_panel": source_panel }));
    }

    // 108. handleCreateSession
    pub fn handle_create_session(&mut self, host: &mut dyn AppShellHost) {
        if host.create_session() {
            self.focus_composer_after_draft(host);
        }
    }

    // 109. handleCreateSessionInWorkspace
    pub fn handle_create_session_in_workspace(&mut self, host: &mut dyn AppShellHost, workspace_id: &str) {
        self.state.session_intent = Some("sidebar".to_string());
        if host.open_workspace_draft(workspace_id) {
            self.focus_composer_after_draft(host);
        }
    }

    // 110. handleDraftWorkspaceSelect
    pub fn handle_draft_workspace_select(&self, host: &mut dyn AppShellHost, workspace_id: &str) {
        if host.open_workspace_draft(workspace_id) {
            self.focus_composer_after_draft(host);
        }
    }

    // 111. handleSelectSession
    pub fn handle_select_session(&mut self, host: &mut dyn AppShellHost, session_id: &str, source: &str) {
        if host.select_session(session_id, source) {
            self.state.active_session_id = Some(session_id.to_string());
        }
    }

    // 112. openPr
    pub fn open_pr(&self, host: &mut dyn AppShellHost, url: &str) {
        if !url.is_empty() {
            host.open_external_url(url);
        }
    }

    // 113. bridge helper
    pub fn bridge(&self) -> bool {
        self.state.desktop_bridge
    }

    // 114. restore helper
    pub fn restore(&self, host: &mut dyn AppShellHost, origin_sid: Option<&str>, text: &str, attachments: &[Value]) {
        self.restore_draft_at_origin(host, origin_sid, text, attachments);
    }

    // 115. selectionContextMenuBridge helper
    pub fn selection_context_menu_bridge(&self, host: &mut dyn AppShellHost, text: &str) {
        if self.state.desktop_bridge {
            host.show_selection_context_menu(text);
        }
    }
}
