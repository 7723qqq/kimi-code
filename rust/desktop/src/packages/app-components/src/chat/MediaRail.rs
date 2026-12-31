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

    pub fn transcript_media_origin(&self) -> AttachmentOrigin {
        let row = self.selected.as_ref().and_then(|id| self.sessions.iter().find(|row| &row.id == id));
        AttachmentOrigin {
            session_id: self.selected.clone(),
            workspace_root: row.map(|row| if row.workspace_root.is_empty() { row.cwd.clone() } else { row.workspace_root.clone() }).unwrap_or_else(workspace_root),
            host_id: row.map(|row| row.host_id.clone()).filter(|host| !host.is_empty()),
            channel: format!("main:{}", self.view_agent),
            generation: self.attachment_generation,
        }
    }

    pub fn queue_media_fetches(&mut self) {
        let origin = self.transcript_media_origin();
        let mut to_fetch: Vec<String> = Vec::new();
        for line in &self.lines {
            for mid in &line.media_ids {
                let key = origin.media_key(mid);
                if !mid.starts_with("v:")
                    && !self.media_cache.contains_key(&key)
                    && !self.media_fetching.contains(&key)
                    && !self.media_failed.contains(&key)
                {
                    self.media_fetching.insert(key);
                    to_fetch.push(mid.clone());
                }
            }
        }
        for mid in to_fetch {
            if self.cmd_tx.send(UiCmd::FetchMedia(mid.clone(), origin.clone())).is_err() {
                self.media_fetching.remove(&origin.media_key(&mid));
            }
        }
    }
}

pub fn media_rail_el(items: Vec<AnyElement>, th: Theme) -> Div {
    let _ = th;
    let mut rail = div().flex().flex_row().flex_wrap().items_center().gap(px(8.));
    for item in items {
        rail = rail.child(item);
    }
    rail
}
