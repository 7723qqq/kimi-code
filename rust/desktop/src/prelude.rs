//! Shared crate prelude: platform + module re-exports used by the TS-mirrored modules.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

pub use gpui_kit::{
    component::input::{InputEvent, Textarea, TextareaState},
    prelude::FluentBuilder,
    *,
};
pub use gpui_webview::WebView;
pub use alacritty_terminal::{
    event::{Event as TermEvent, EventListener, WindowSize as TermWindowSize},
    term::{cell::Flags as CellFlags, Config as TermConfig, Term},
    vte::ansi::Processor as AnsiProcessor,
};
pub use portable_pty::{native_pty_system, ChildKiller, CommandBuilder, MasterPty, PtySize};
pub use serde_json::{json, Value};
pub use std::io::{BufRead, BufReader, Read, Write};
pub use std::net::TcpStream;
pub use std::path::{Path, PathBuf};
pub use std::process::{Child, Command, Stdio};
pub use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
pub use std::sync::mpsc::{channel, Receiver, Sender};
pub use std::sync::{Arc, OnceLock};
pub use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub use crate::apps::desktop::src::main::app::*;
pub use crate::apps::desktop::src::main::browser::*;
pub use crate::apps::desktop::src::main::diagnostics::*;
pub use crate::apps::desktop::src::main::home::*;
pub use crate::apps::desktop::src::main::ipc::*;
pub use crate::apps::desktop::src::main::release::*;
pub use crate::apps::desktop::src::main::screenshot::*;
pub use crate::apps::desktop::src::main::selftest::*;
pub use crate::apps::desktop::src::main::server::*;
pub use crate::apps::desktop::src::main::shell::*;
pub use crate::apps::desktop::src::main::system::*;
pub use crate::apps::desktop::src::main::terminal::*;
pub use crate::apps::desktop::src::main::window::*;
pub use crate::apps::desktop::src::renderer::app::Desktop;
pub use crate::apps::desktop::src::renderer::components::*;
pub use crate::packages::app_core::src::conversation;
pub use crate::apps::desktop::src::renderer::lib::*;
pub use crate::apps::desktop::src::renderer::screenshot::*;
pub use crate::apps::desktop::src::shared::*;

pub use crate::packages::app_core::src::api::*;
pub use crate::packages::app_core::src::client::*;
pub use crate::packages::app_core::src::composables::*;
pub use crate::packages::app_core::src::conversation::*;
pub use crate::packages::app_core::src::lib::*;
pub use crate::packages::app_client::src::client::*;
pub use crate::packages::app_client::src::composables::*;
pub use crate::packages::app_client::src::lib::*;
pub use crate::packages::app_client::src::stores::*;
pub use crate::packages::app_components::src::chat::*;
pub use crate::packages::app_components::src::composer::*;
pub use crate::packages::app_components::src::dialogs::*;
pub use crate::packages::app_components::src::mobile::*;
pub use crate::packages::app_components::src::settings::*;
pub use crate::packages::app_components::src::worktree::*;
pub use crate::packages::app_components::src::lib::*;
pub use crate::packages::app_components::src::file_preview_panel::*;
pub use crate::packages::app_components::src::files_panel::*;
pub use crate::packages::app_composer::src::model::*;
pub use crate::packages::app_i18n::src::i18n::{t, tr_fmt, tr_fmt_named, translate_text, Locale};
pub use crate::packages::app_markdown::src::lib::*;
pub use crate::packages::app_markdown::src::markdown::*;
pub use crate::packages::app_ui::src::theme::*;

pub use crate::apps::desktop::src::shared::runtime_environment as shared_runtime_environment;
