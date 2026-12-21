//! Desktop methods ported from settings/pluginErrorMessage.rs

#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;
use crate::conversation;
use crate::formatTokens;
use crate::i18n;
use crate::promptId;
use crate::api::*;
use crate::prelude::*;
use crate::prelude::*;
use crate::prelude::*;
use crate::pathEncoding::*;
use portable_pty::{native_pty_system, CommandBuilder, MasterPty, PtySize};

impl Desktop {

pub fn plugin_error_message(error: &str, locale: Locale) -> String {
    const INSTALL_FROM_PREFIX: &str = "Cannot install plugin from ";
    const MISSING_MANIFEST_SUFFIX: &str =
        ": No manifest at kimi.plugin.json or .kimi-plugin/plugin.json";
    if let Some(rest) = error.strip_prefix(INSTALL_FROM_PREFIX) {
        if let Some(source) = rest.strip_suffix(MISSING_MANIFEST_SUFFIX) {
            if !source.is_empty() {
                return tr_fmt_named(
                    locale,
                    "无法从 {source} 安装插件：缺少插件声明文件。请在插件根目录添加 kimi.plugin.json，或添加 .kimi-plugin/plugin.json 后重试。",
                    &[("source", source.to_string())],
                );
            }
        }
    }
    error.to_string()
}
}
