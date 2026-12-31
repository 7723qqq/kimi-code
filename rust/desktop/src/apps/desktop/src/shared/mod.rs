#[path = "browser-annotation.rs"]
pub mod browser_annotation;
#[path = "browser-user-agent.rs"]
pub mod browser_user_agent;
#[path = "runtime-environment.rs"]
pub mod runtime_environment;
pub use browser_annotation::*;
pub use browser_user_agent::*;
pub use runtime_environment::*;

#[path = "browser.rs"]
pub mod browser;
#[path = "browser-data.rs"]
pub mod browser_data;
#[path = "browser-overlay-model.rs"]
pub mod browser_overlay_model;
#[path = "browser-overlay.rs"]
pub mod browser_overlay;
pub use browser::*;
pub use browser_data::*;
pub use browser_overlay_model::*;
pub use browser_overlay::*;

#[path = "browser-download-status.rs"]
pub mod browser_download_status;
pub use browser_download_status::*;

#[path = "quit-confirm.rs"]
pub mod quit_confirm;
pub use quit_confirm::*;

#[path = "screenshot-pin.rs"]
pub mod screenshot_pin;
pub use screenshot_pin::*;

#[path = "terminal-activity.rs"]
pub mod terminal_activity;

#[path = "browser-sound.rs"]
pub mod browser_sound;
pub use browser_sound::*;

#[path = "browser-autoplay.rs"]
pub mod browser_autoplay;
pub use browser_autoplay::*;

#[path = "browser-zoom.rs"]
pub mod browser_zoom;

#[path = "error-signature.rs"]
pub mod error_signature;
pub use error_signature::*;

#[path = "action-ids.rs"]
pub mod action_ids;
pub use action_ids::*;

#[path = "browser-search.rs"]
pub mod browser_search;
pub use browser_search::*;

#[path = "browser-run.rs"]
pub mod browser_run;
pub use browser_run::*;

#[path = "browser-panel-state.rs"]
pub mod browser_panel_state;
pub use browser_panel_state::*;

#[path = "browser-sites.rs"]
pub mod browser_sites;
pub use browser_sites::*;

#[path = "browser-dialogs.rs"]
pub mod browser_dialogs;
pub use browser_dialogs::*;

#[path = "browser-automation-ui.rs"]
pub mod browser_automation_ui;
pub use browser_automation_ui::*;

#[path = "msys2.rs"]
pub mod msys2;
pub use msys2::*;

#[path = "screenshot-guidance.rs"]
pub mod screenshot_guidance;
pub use screenshot_guidance::*;

#[path = "browser-data-records.rs"]
pub mod browser_data_records;
pub use browser_data_records::*;

#[path = "browser-schema.rs"]
pub mod browser_schema;
#[path = "browser-validator.rs"]
pub mod browser_validator;
pub use browser_validator::*;
#[path = "browser-bounds.rs"]
pub mod browser_bounds;
pub use browser_bounds::*;
#[path = "browser-receipt.rs"]
pub mod browser_receipt;
pub use browser_receipt::*;
#[path = "browser-annotation-details.rs"]
pub mod browser_annotation_details;
pub use browser_annotation_details::*;
#[path = "browser-local-file.rs"]
pub mod browser_local_file;
pub use browser_local_file::*;
#[path = "browser-control.rs"]
pub mod browser_control;
#[path = "global-shortcut.rs"]
pub mod global_shortcut;
pub use global_shortcut::*;
#[path = "identity.rs"]
pub mod identity;
#[path = "prevent-sleep.rs"]
pub mod prevent_sleep;
#[path = "failure-feedback.rs"]
pub mod failure_feedback;
pub use failure_feedback::*;
#[path = "feedback-diagnostics.rs"]
pub mod feedback_diagnostics;
pub use feedback_diagnostics::*;
#[path = "browser-device.rs"]
pub mod browser_device;
pub use browser_device::*;
#[path = "pr-preview.rs"]
pub mod pr_preview;
pub use pr_preview::*;
#[path = "browser-automation.rs"]
pub mod browser_automation;
#[path = "track-events.rs"]
pub mod track_events;
#[path = "feedback-proxy.rs"]
pub mod feedback_proxy;
pub use feedback_proxy::*;
