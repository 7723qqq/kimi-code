//! Port of `apps/desktop/src/renderer/lib/embeddedServerAuth.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/lib/embeddedServerAuth.ts";
pub const TS_LINES: usize = 8;

pub const TS_FUNCTIONS: &[&str] = &["clearEmbeddedServerCredential"];

pub trait EmbeddedServerAuthDeps {
    fn init_server_auth(&mut self);
    fn clear_credential(&mut self);
}

pub fn clear_embedded_server_credential(
    search: &str,
    deps: &mut dyn EmbeddedServerAuthDeps,
) -> bool {
    let query = search.strip_prefix('?').unwrap_or(search);
    let is_embedded = query
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .any(|(k, v)| decode_component(k) == "kimi_embedded" && decode_component(v) == "1");
    if !is_embedded {
        return false;
    }
    deps.init_server_auth();
    deps.clear_credential();
    true
}

fn decode_component(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let bytes = raw.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("");
                if let Ok(v) = u8::from_str_radix(hex, 16) {
                    out.push(v as char);
                    i += 3;
                } else {
                    out.push('%');
                    i += 1;
                }
            }
            _ => {
                if let Some(ch) = raw[i..].chars().next() {
                    out.push(ch);
                    i += ch.len_utf8();
                } else {
                    break;
                }
            }
        }
    }
    out
}

pub struct DesktopEmbeddedServerAuthDeps {
    pub origin: Option<String>,
    pub cleared: bool,
}

impl Default for DesktopEmbeddedServerAuthDeps {
    fn default() -> Self {
        Self { origin: None, cleared: false }
    }
}

impl EmbeddedServerAuthDeps for DesktopEmbeddedServerAuthDeps {
    fn init_server_auth(&mut self) {
        crate::apps::desktop::src::main::server::server_auth::set_embedded_server_origin(
            self.origin.clone(),
        );
    }

    fn clear_credential(&mut self) {
        crate::apps::desktop::src::main::server::server_auth::set_embedded_server_origin(None);
        self.cleared = true;
    }
}

#[cfg(test)]
mod tests {
    use super::{clear_embedded_server_credential, EmbeddedServerAuthDeps};

    #[derive(Default)]
    struct Deps {
        inited: usize,
        cleared: usize,
    }
    impl EmbeddedServerAuthDeps for Deps {
        fn init_server_auth(&mut self) {
            self.inited += 1;
        }
        fn clear_credential(&mut self) {
            self.cleared += 1;
        }
    }

    #[test]
    fn clears_only_when_embedded_flag_is_one() {
        let mut d = Deps::default();
        assert!(!clear_embedded_server_credential("?foo=1", &mut d));
        assert_eq!((d.inited, d.cleared), (0, 0));
        assert!(clear_embedded_server_credential("?a=b&kimi_embedded=1", &mut d));
        assert_eq!((d.inited, d.cleared), (1, 1));
    }
}