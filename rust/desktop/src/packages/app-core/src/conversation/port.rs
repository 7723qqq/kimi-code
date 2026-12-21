//! Conversation reducer: re-export of the canonical port in `port-conversation`
//! (1245 recorded cases against `packages/app-core/src/conversation/reducer.ts`:
//! 1229 passing + 16 documented known-diffs; replay requires the out-of-repo
//! `rust-anything` tool, see `port-conversation/README.md`). This module
//! previously held a hand-copied duplicate; the port crate is now the single
//! source.

pub use conversation_rs::js::is_undefined;
// The full reducer surface is re-exported even where the UI does not call a
// function yet, so the port stays the single source of truth.
#[allow(unused_imports)]
pub use conversation_rs::port::{
    apply_conversation_frame, empty_conversation, find_prompt_message, merge_latest_page,
    prepend_older_page, turn_result, undoable_opener, CONVERSATION_FRAME_TYPES,
};
