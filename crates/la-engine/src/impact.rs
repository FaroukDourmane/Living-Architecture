use crate::{Engine, Result, Snapshot};
use la_graph::{Certainty, EdgeKind, NodeKind};
use la_knowledge::Record;
use serde::Serialize;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};

const MAX_DEPTH: usize = 4;
const MAX_LISTED: usize = 300;

/// What a change can reach, read from the graph.
#[derive(Debug, Serialize)]
pub struct Impact {
    pub changed: Vec<String>,
    /// Changed files the graph has no component for (documents, deleted files…).
    pub outside_graph: Vec<String>,
    pub affected: Vec<Affected>,
    pub affected_total: usize,
    /// Tables the changed code writes to or reads from.
    pub tables: Vec<String>,
    pub records: Vec<Record>,
    pub flows: Vec<(String, String)>,
    /// For every box at any level: how much changed or affected code it contains.
    pub boxes: BTreeMap<String, Marks>,
}

#[derive(Debug, Default, Clone, Copy, Serialize)]
pub struct Marks {
    pub changed: u32,
    pub affected: u32,
}

#[derive(Debug, Serialize)]
pub struct Affected {
    pub id: String,
    pub name: String,
    pub kind: NodeKind,
    pub path: Option<String>,
    /// 1 uses the changed code directly.
    pub depth: usize,
    /// Inferred when any step on the way is.
    pub certainty: Certainty,
}

impl Engine {
    /// The reach of the working tree's changes, or of a change to one component.
    pub fn impact(&self, of: Option<&str>) -> Result<Impact> {
        let s = self.snapshot();
        let mut outside_graph = Vec::new();
        let start: Vec<u32> = match of {
            Some(id) => vec![s.find(id)?],
            None => {
                let by_path = nodes_by_path(&s);
                let mut found = Vec::new();
                for c in &s.changes {
                    match by_path.get(c.path.as_str()) {
                        Some(nodes) => found.extend_from_slice(nodes),
                        None => outside_graph.push(c.path.clone()),
                    }
                }
                found
            }
        };
        Ok(reach(&s, &start, outside_graph))
    }
}

/// The outermost nodes of each file: the file itself, or the tables of a schema file.
fn nodes_by_path(s: &Snapshot) -> HashMap<&str, Vec<u32>> {
    let mut map: HashMap<&str, Vec<u32>> = HashMap::new();
    for (i, n) in s.graph.nodes().iter().enumerate() {
        let outer = n.kind == NodeKind::File || (n.kind == NodeKind::Table && n.id.starts_with("table:") && !n.id.starts_with("table:sql:"));
        if let Some(path) = n.path.as_deref().filter(|_| outer) {
            map.entry(path).or_default().push(i as u32);
        }
    }
    map
}

fn reach(s: &Snapshot, start: &[u32], outside_graph: Vec<String>) -> Impact {
    let g = &s.graph;
    let changed: HashSet<u32> = start.iter().flat_map(|&n| g.subtree(n)).collect();
    let mut found: HashMap<u32, (usize, Certainty)> = HashMap::new();
    let mut queue: VecDeque<(u32, usize, Certainty)> = changed.iter().map(|&n| (n, 0, Certainty::Verified)).collect();
    while let Some((n, depth, certainty)) = queue.pop_front() {
        if depth == MAX_DEPTH {
            continue;
        }
        for e in g.incoming(n) {
            // An import says a file may use another, not that a change travels further
            // through it: imports count once, calls and data access carry on.
            if e.kind == EdgeKind::DependsOn && depth > 0 {
                continue;
            }
            if changed.contains(&e.from) || g.node(e.from).is_test {
                continue;
            }
            let certainty = certainty.min(e.certainty);
            let better = found.get(&e.from).is_none_or(|(d, c)| depth + 1 == *d && certainty > *c);
            if better {
                found.insert(e.from, (depth + 1, certainty));
                queue.push_back((e.from, depth + 1, certainty));
            }
        }
    }

    let mut tables: Vec<String> = changed
        .iter()
        .flat_map(|&n| g.outgoing(n))
        .filter(|e| matches!(e.kind, EdgeKind::ReadsFrom | EdgeKind::WritesTo))
        .map(|e| g.node(e.to).id.clone())
        .collect();
    tables.sort();
    tables.dedup();

    let mut boxes: BTreeMap<String, Marks> = BTreeMap::new();
    for &n in start {
        for a in g.lineage(n) {
            boxes.entry(g.node(a).id.clone()).or_default().changed += 1;
        }
    }
    for &n in found.keys() {
        for a in g.lineage(n) {
            boxes.entry(g.node(a).id.clone()).or_default().affected += 1;
        }
    }

    let mut records: Vec<Record> = Vec::new();
    for &n in start {
        for r in s.knowledge.about(g, n) {
            if !records.iter().any(|known| known.id == r.id) {
                records.push(r.clone());
            }
        }
    }
    let flows = s
        .knowledge
        .flows
        .iter()
        .filter(|f| {
            f.steps.iter().filter_map(|st| g.find(&st.node)).any(|n| changed.contains(&n) || found.contains_key(&n))
        })
        .map(|f| (f.id.clone(), f.title.clone()))
        .collect();

    let mut affected: Vec<Affected> = found
        .into_iter()
        .map(|(n, (depth, certainty))| {
            let node = g.node(n);
            Affected { id: node.id.clone(), name: node.name.clone(), kind: node.kind, path: node.path.clone(), depth, certainty }
        })
        .collect();
    affected.sort_by(|a, b| (a.depth, std::cmp::Reverse(a.certainty), &a.id).cmp(&(b.depth, std::cmp::Reverse(b.certainty), &b.id)));
    let affected_total = affected.len();
    affected.truncate(MAX_LISTED);
    let mut changed: Vec<String> = start.iter().map(|&n| g.node(n).id.clone()).collect();
    changed.sort();
    Impact { changed, outside_graph, affected, affected_total, tables, records, flows, boxes }
}
