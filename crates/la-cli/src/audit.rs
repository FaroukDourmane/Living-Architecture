//! Checks the graph against the source: does the line given as evidence name the target?

use la_engine::Engine;
use serde::Serialize;
use std::collections::{BTreeMap, HashMap};

const SAMPLES: usize = 12;

#[derive(Default, Serialize)]
pub struct RuleAudit {
    checked: usize,
    named: usize,
    /// Lines that do not name the target. An import under another name is a usual cause.
    unnamed_samples: Vec<String>,
}

/// Only rules whose evidence line should hold the target's own name.
fn is_checked(rule: &str) -> bool {
    matches!(rule, "call" | "constructs" | "renders" | "heritage" | "prisma-client" | "prisma-client-by-name" | "sql-text")
}

pub fn audit(engine: &Engine) -> BTreeMap<String, RuleAudit> {
    let snapshot = engine.snapshot();
    let graph = &snapshot.graph;
    let mut files: HashMap<&str, Vec<String>> = HashMap::new();
    let mut result: BTreeMap<String, RuleAudit> = BTreeMap::new();
    for edge in graph.edges() {
        let target = &graph.nodes()[edge.to as usize];
        for e in edge.evidence.iter().filter(|e| is_checked(&e.rule)) {
            let lines = files.entry(&e.file).or_insert_with(|| {
                let text = std::fs::read_to_string(engine.repo().root().join(&e.file)).unwrap_or_default();
                text.lines().map(str::to_lowercase).collect()
            });
            let line = lines.get((e.line as usize).saturating_sub(1)).map_or("", String::as_str);
            let entry = result.entry(e.rule.clone()).or_default();
            entry.checked += 1;
            if line.contains(&target.name.to_lowercase()) {
                entry.named += 1;
            } else if entry.unnamed_samples.len() < SAMPLES {
                entry.unnamed_samples.push(format!("{}:{} names {}: {}", e.file, e.line, target.id, line.trim()));
            }
        }
    }
    result
}
