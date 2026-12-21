//! KAP daemon client modules (packages/app-core/src/api/daemon/*).

pub mod client;
#[path = "eventReducer.rs"]
pub mod event_reducer;
#[path = "sliceEquality.rs"]
pub mod slice_equality;
#[path = "backgroundRequests.rs"]
pub mod background_requests;
#[path = "superagentWs.rs"]
pub mod superagent_ws;
pub mod http;
pub mod ws;

pub use client::*;
pub use event_reducer::*;
pub use slice_equality::*;
pub use background_requests::*;
pub use superagent_ws::*;
pub use http::*;
pub use ws::*;
pub mod mappers;
pub mod wire;
