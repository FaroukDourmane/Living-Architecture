//! Decisions, policies and documented flows, tied to the graph and to their sources.
//!
//! Records live in JSON files a person can edit and review. Each one quotes where it was
//! taken from; the quote is looked up again on every load, so a record whose source moved on
//! is shown as outdated instead of being trusted.

mod edit;

pub use edit::{delete_record, save_record, Checks, EditError};

use la_graph::{Certainty, EdgeKind, Graph};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecordKind {
    Decision,
    Policy,
    BusinessRule,
    Invariant,
    Constraint,
}

/// `Confirmed` needs a source that a person wrote. Anything an assistant proposes is
/// `Suggested` until someone confirms it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Confirmed,
    Suggested,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Source {
    pub file: String,
    pub quote: String,
    /// Filled in on load; `None` when the quote is no longer in the file.
    #[serde(default)]
    pub line: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Record {
    pub id: String,
    pub kind: RecordKind,
    pub status: Status,
    pub title: String,
    pub statement: String,
    #[serde(default)]
    pub reason: Option<String>,
    #[serde(default)]
    pub alternatives: Vec<String>,
    pub affects: Vec<String>,
    pub sources: Vec<Source>,
    /// Ids in `affects` that no longer exist. Filled in on load.
    #[serde(default)]
    pub broken_links: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Flow {
    pub id: String,
    pub title: String,
    pub summary: String,
    pub steps: Vec<FlowStep>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FlowStep {
    pub title: String,
    pub detail: String,
    pub node: String,
    #[serde(default)]
    pub tables: Vec<String>,
    #[serde(default)]
    pub records: Vec<String>,
    #[serde(default)]
    pub on_failure: Option<String>,
    /// Filled in on load.
    #[serde(default)]
    pub exists: bool,
    /// How the code gets here from the step before; `None` when only the document says so.
    #[serde(default)]
    pub reached: Option<Certainty>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Knowledge {
    pub records: Vec<Record>,
    pub flows: Vec<Flow>,
    /// Files that could not be read, so a typo does not pass for an empty project.
    pub problems: Vec<String>,
}

const MAX_HOPS: usize = 5;

impl Knowledge {
    /// Reads `records.json` and `flows.json`; both are optional.
    pub fn load(dir: &Path) -> Self {
        let mut problems = Vec::new();
        let records = read(&dir.join("records.json"), &mut problems);
        let flows = read(&dir.join("flows.json"), &mut problems);
        Self { records, flows, problems }
    }

    /// Checks every link against the graph and every quote against the repository. Only files
    /// that `is_listed` accepts are read.
    #[must_use]
    pub fn checked(self, graph: &Graph, repository: &Path, is_listed: impl Fn(&str) -> bool) -> Self {
        let mut texts: HashMap<String, Option<String>> = HashMap::new();
        let records = self
            .records
            .into_iter()
            .map(|r| {
                let broken_links = r.affects.iter().filter(|id| graph.find(id).is_none()).cloned().collect();
                let sources = r
                    .sources
                    .into_iter()
                    .map(|s| {
                        let text = texts.entry(s.file.clone()).or_insert_with(|| is_listed(&s.file).then(|| std::fs::read_to_string(repository.join(&s.file)).ok()).flatten());
                        let line = text.as_deref().and_then(|t| line_of(t, &s.quote));
                        Source { line, ..s }
                    })
                    .collect();
                Record { broken_links, sources, ..r }
            })
            .collect();
        let flows = self.flows.into_iter().map(|f| check_flow(f, graph)).collect();
        Self { records, flows, problems: self.problems }
    }

    /// Records about a node, about something that contains it, or about something inside it.
    pub fn about(&self, graph: &Graph, at: u32) -> Vec<&Record> {
        let lineage = graph.lineage(at);
        self.records
            .iter()
            .filter(|r| {
                r.affects.iter().filter_map(|id| graph.find(id)).any(|n| lineage.contains(&n) || graph.lineage(n).contains(&at))
            })
            .collect()
    }
}

fn read<T: for<'d> Deserialize<'d>>(path: &Path, problems: &mut Vec<String>) -> Vec<T> {
    let Ok(text) = std::fs::read_to_string(path) else { return Vec::new() };
    serde_json::from_str(&text).unwrap_or_else(|e| {
        problems.push(format!("{}: {e}", path.display()));
        Vec::new()
    })
}

/// A line of text without the mark that makes it a comment.
fn unmarked(line: &str) -> &str {
    let line = line.trim_start();
    ["* ", "/// ", "//! ", "// "].iter().find_map(|mark| line.strip_prefix(mark)).unwrap_or(line)
}

/// A quote as one line, without the comment marks it was copied with.
fn tidy_quote(quote: &str) -> String {
    quote.lines().flat_map(|l| unmarked(l).split_whitespace()).collect::<Vec<_>>().join(" ")
}

/// Finds a quote even when the source wraps it over several lines.
pub fn line_of(text: &str, quote: &str) -> Option<u32> {
    let quote = tidy_quote(quote);
    let words: Vec<&str> = quote.split_whitespace().collect();
    let mut found: Vec<(&str, u32)> = Vec::new();
    for (i, l) in text.lines().enumerate() {
        found.extend(unmarked(l).split_whitespace().map(|w| (w, i as u32 + 1)));
    }
    if words.is_empty() {
        return None;
    }
    // A quote may start or end inside a word: `(like this)` or `like this;`.
    let last = words.len() - 1;
    let same = |i: usize, word: &str| match (i == 0, i == last) {
        (true, true) => word.contains(words[i]),
        (true, false) => word.ends_with(words[i]),
        (false, true) => word.starts_with(words[i]),
        (false, false) => word == words[i],
    };
    found.windows(words.len()).find(|w| w.iter().enumerate().all(|(i, x)| same(i, x.0))).map(|w| w[0].1)
}

fn check_flow(flow: Flow, graph: &Graph) -> Flow {
    let ids: Vec<String> = flow.steps.iter().map(|s| s.node.clone()).collect();
    let steps = flow
        .steps
        .into_iter()
        .enumerate()
        .map(|(i, step)| {
            let at = graph.find(&step.node);
            let before = (i > 0).then(|| graph.find(&ids[i - 1])).flatten();
            let reached = before.zip(at).and_then(|(from, to)| path_certainty(graph, from, to));
            FlowStep { exists: at.is_some(), reached, ..step }
        })
        .collect();
    Flow { steps, ..flow }
}

/// Whether the code leads from one node to another in a few calls, messages or table
/// accesses. The path is only as certain as its weakest edge.
fn path_certainty(graph: &Graph, from: u32, to: u32) -> Option<Certainty> {
    let search = |allow_inferred: bool| {
        let targets = graph.subtree(to);
        let mut queue: VecDeque<(u32, usize)> = graph.subtree(from).into_iter().map(|n| (n, 0)).collect();
        let mut seen: std::collections::HashSet<u32> = queue.iter().map(|q| q.0).collect();
        while let Some((n, hops)) = queue.pop_front() {
            if targets.contains(&n) {
                return true;
            }
            if hops == MAX_HOPS {
                continue;
            }
            for e in graph.outgoing(n) {
                let follow = !matches!(e.kind, EdgeKind::DependsOn | EdgeKind::Extends | EdgeKind::Implements)
                    && (allow_inferred || e.certainty == Certainty::Verified);
                if follow && seen.insert(e.to) {
                    queue.push_back((e.to, hops + 1));
                }
            }
        }
        false
    };
    if search(false) {
        Some(Certainty::Verified)
    } else if search(true) {
        Some(Certainty::Inferred)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_quote_is_found_across_wrapped_comment_lines_and_a_changed_one_is_not() {
        let text = "x\n * The id is the server's\n * idempotency key, so\n";
        assert_eq!(line_of(text, "the server's idempotency key,"), Some(2));
        assert_eq!(line_of(text, "the client's idempotency key"), None);
        let text = " * per table, too much. One run at a time (two pulls of one table\n * would race on its cursor); a request during a run\n";
        assert_eq!(line_of(text, "One run at a time (two pulls of one table would race on its cursor)"), Some(1));
        assert_eq!(line_of(text, "two pulls of one table"), Some(1));
        assert_eq!(line_of(text, "One run at a day"), None);
        assert_eq!(line_of(text, "(two pulls of one table\n * would race on"), Some(1), "copied with its comment marks");
    }
}
