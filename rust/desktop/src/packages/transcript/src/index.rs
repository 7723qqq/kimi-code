//! Port of packages/transcript/src/index.ts (barrel re-exports).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables, ambiguous_glob_reexports)]

pub const TS_SOURCE: &str = "packages/transcript/src/index.ts";

pub use super::model::ids::*;
pub use super::model::turn::*;
pub use super::model::frame::*;
pub use super::model::interaction::*;
pub use super::model::attachment::*;
pub use super::model::item::*;
pub use super::model::task::*;
pub use super::model::prompt::*;
pub use super::ops::operation::*;
pub use super::store::agentTranscript::*;
pub use super::store::transcriptStore::*;
pub use super::granularity::grade::*;
pub use super::granularity::filterOps::*;
pub use super::view::registry::*;
pub use super::pagination::paginate::*;
pub use super::history::groupTurns::*;
pub use super::history::foldFacts::*;
pub use super::history::foldPrompts::*;
pub use super::projector::wireProjector::*;
pub use super::contract::schema::*;
pub use super::contract::events::*;
pub use super::contract::mediaRef::*;
pub use super::contract::promptContent::*;
pub use super::contract::origin::*;
pub use super::contract::projections::*;


pub const EXPORT_SURFACE: &[&str] = &[
    "super::model::ids::*",
    "super::model::turn::*",
    "super::model::frame::*",
    "super::model::interaction::*",
    "super::model::attachment::*",
    "super::model::item::*",
    "super::model::task::*",
    "super::model::prompt::*",
    "super::ops::operation::*",
    "super::store::agentTranscript::*",
    "super::store::transcriptStore::*",
    "super::granularity::grade::*",
    "super::granularity::filterOps::*",
    "super::view::registry::*",
    "super::pagination::paginate::*",
    "super::history::groupTurns::*",
    "super::history::foldFacts::*",
    "super::history::foldPrompts::*",
    "super::projector::wireProjector::*",
    "super::contract::schema::*",
    "super::contract::events::*",
    "super::contract::mediaRef::*",
    "super::contract::promptContent::*",
    "super::contract::origin::*",
    "super::contract::projections::*"
];

pub fn export_surface() -> &'static [&'static str] {
    EXPORT_SURFACE
}
