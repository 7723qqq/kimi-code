//! Desktop methods ported from chat/MediaRail.rs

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

    pub fn queue_media_fetches(&mut self) {
        let mut to_fetch: Vec<String> = Vec::new();
        for line in &self.lines {
            for mid in &line.media_ids {
                if !mid.starts_with("v:")
                    && !self.media_cache.contains_key(mid)
                    && !self.media_fetching.contains(mid)
                    && !self.media_failed.contains(mid)
                {
                    self.media_fetching.insert(mid.clone());
                    to_fetch.push(mid.clone());
                }
            }
        }
        for mid in to_fetch {
            if self.cmd_tx.send(UiCmd::FetchMedia(mid.clone())).is_err() {
                self.media_fetching.remove(&mid);
            }
        }
    }
}
