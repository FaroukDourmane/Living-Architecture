mod common;
mod prisma;
mod rust;
pub(crate) mod typescript;

use crate::FileFacts;

/// Raise this when an analyzer's output changes: cached facts of older versions are ignored.
pub const FACTS_VERSION: u32 = 5;

/// Support for one language. Add one by implementing this and listing it in [`ANALYZERS`];
/// linking, storage and the user interface need no change.
pub trait LanguageAnalyzer: Sync {
    fn name(&self) -> &'static str;
    fn accepts(&self, path: &str) -> bool;
    fn analyze(&self, path: &str, source: &str) -> FileFacts;
}

const ANALYZERS: &[&dyn LanguageAnalyzer] = &[&typescript::TypeScript, &rust::Rust, &prisma::Prisma];

pub fn analyzer_for(path: &str) -> Option<&'static dyn LanguageAnalyzer> {
    ANALYZERS.iter().copied().find(|a| a.accepts(path))
}

pub fn analyze(path: &str, source: &str) -> Option<FileFacts> {
    analyzer_for(path).map(|a| a.analyze(path, source))
}
