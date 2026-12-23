//! Turns source files into facts, and facts into the architecture graph.
//!
//! Two stages, so that a change to one file costs one file:
//! 1. [`analyze`] parses a single file into [`FileFacts`]. It looks at nothing else, which
//!    makes its result cacheable by content.
//! 2. [`link`] resolves all facts together (imports, calls, endpoints, tables) into a graph.

mod compose;
mod facts;
mod lang;
mod link;
mod project;
mod resolve;

pub use facts::*;
pub use lang::{analyze, analyzer_for, LanguageAnalyzer, FACTS_VERSION};
pub use link::{link, LinkStats, Linked};
pub use project::is_manifest;
