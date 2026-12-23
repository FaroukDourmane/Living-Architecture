use crate::{Engine, EngineError, Result, Snapshot};
use la_graph::{Certainty, Edge, EdgeKind, Evidence, Graph, Node, NodeKind};
use la_knowledge::Record;
use serde::Serialize;
use std::collections::{BTreeSet, HashMap, HashSet};

const MAX_NEIGHBOURS: usize = 60;
const MAX_CONTENTS: usize = 200;
const MAX_HITS: usize = 40;
const MAX_EXCERPT_LINES: u32 = 160;

/// Everything the right-hand panel shows about one component.
#[derive(Debug, Serialize)]
pub struct Inspection {
    pub node: Node,
    pub breadcrumb: Vec<(String, String)>,
    pub incoming: Vec<Neighbour>,
    pub outgoing: Vec<Neighbour>,
    pub incoming_total: usize,
    pub outgoing_total: usize,
    pub contents: Vec<Item>,
    pub contents_total: usize,
    pub records: Vec<Record>,
    /// Documented flows with a step in this component.
    pub flows: Vec<(String, String)>,
}

#[derive(Debug, Serialize)]
pub struct Item {
    pub id: String,
    pub name: String,
    pub kind: NodeKind,
}

#[derive(Debug, Serialize)]
pub struct Neighbour {
    pub id: String,
    pub name: String,
    pub kind: NodeKind,
    pub path: Option<String>,
    pub count: u32,
    pub kinds: BTreeSet<EdgeKind>,
    pub certainty: Certainty,
    pub evidence: Vec<Evidence>,
}

#[derive(Debug, Serialize)]
pub struct SearchHit {
    /// `node`, `record` or `flow`.
    pub what: &'static str,
    pub id: String,
    pub name: String,
    pub detail: String,
    pub kind: Option<NodeKind>,
}

#[derive(Debug, Serialize)]
pub struct SourceExcerpt {
    pub path: String,
    pub first_line: u32,
    pub lines: Vec<String>,
    pub total_lines: usize,
}

fn is_group(kind: NodeKind) -> bool {
    matches!(kind, NodeKind::Project | NodeKind::Application | NodeKind::Library | NodeKind::Module | NodeKind::Database)
}

impl Engine {
    pub fn inspect(&self, id: &str) -> Result<Inspection> {
        let s = self.snapshot();
        let at = s.find(id)?;
        let g = &s.graph;
        let (incoming, incoming_total) = neighbours(g, at, false);
        let (outgoing, outgoing_total) = neighbours(g, at, true);
        let children: Vec<u32> = g.children_of(at).iter().copied().filter(|&c| !g.node(c).is_test).collect();
        let flows = s
            .knowledge
            .flows
            .iter()
            .filter(|f| f.steps.iter().filter_map(|st| g.find(&st.node)).any(|n| g.lineage(n).contains(&at)))
            .map(|f| (f.id.clone(), f.title.clone()))
            .collect();
        Ok(Inspection {
            node: g.node(at).clone(),
            breadcrumb: g.lineage(at).iter().rev().map(|&n| (g.node(n).id.clone(), g.node(n).name.clone())).collect(),
            incoming,
            outgoing,
            incoming_total,
            outgoing_total,
            contents_total: children.len(),
            contents: children
                .into_iter()
                .take(MAX_CONTENTS)
                .map(|c| Item { id: g.node(c).id.clone(), name: g.node(c).name.clone(), kind: g.node(c).kind })
                .collect(),
            records: s.knowledge.about(g, at).into_iter().cloned().collect(),
            flows,
        })
    }

    pub fn search(&self, query: &str) -> Vec<SearchHit> {
        let wanted = query.trim().to_lowercase();
        if wanted.len() < 2 {
            return Vec::new();
        }
        let s = self.snapshot();
        let mut hits: Vec<((u8, usize), SearchHit)> = Vec::new();
        let mut offer = |name: &str, extra: &str, bias: u8, hit: SearchHit| {
            let lower = name.to_lowercase();
            let rank = if lower == wanted {
                0
            } else if lower.starts_with(&wanted) {
                1
            } else if lower.contains(&wanted) {
                2
            } else if extra.to_lowercase().contains(&wanted) {
                3
            } else {
                return;
            };
            hits.push(((rank * 2 + bias, name.len()), hit));
        };
        for r in &s.knowledge.records {
            let hit = SearchHit { what: "record", id: r.id.clone(), name: r.title.clone(), detail: r.statement.clone(), kind: None };
            offer(&r.title, &r.statement, 0, hit);
        }
        for f in &s.knowledge.flows {
            let hit = SearchHit { what: "flow", id: f.id.clone(), name: f.title.clone(), detail: f.summary.clone(), kind: None };
            offer(&f.title, &f.summary, 0, hit);
        }
        for n in s.graph.nodes().iter().filter(|n| !n.is_test) {
            // Test against the cheap fields first: a large repository has tens of thousands.
            let path = n.path.as_deref().unwrap_or("");
            // A method goes by `Class.method`: its own name alone, "handle" say, tells nothing.
            let name = n.id.strip_prefix("sym:").and_then(|id| id.split_once('#')).map_or(n.name.as_str(), |(_, symbol)| symbol);
            let hit = SearchHit { what: "node", id: n.id.clone(), name: name.to_owned(), detail: path.to_owned(), kind: Some(n.kind) };
            offer(name, path, u8::from(!is_group(n.kind)), hit);
        }
        hits.sort_by(|a, b| (a.0, &a.1.name).cmp(&(b.0, &b.1.name)));
        hits.into_iter().take(MAX_HITS).map(|(_, h)| h).collect()
    }

    /// Lines of a repository file.
    pub fn source(&self, path: &str, line: Option<u32>, end_line: Option<u32>) -> Result<SourceExcerpt> {
        let text = self.listed_text(&self.snapshot(), path)?;
        let first = line.unwrap_or(1).max(1);
        let last = end_line.unwrap_or(u32::MAX).clamp(first, first.saturating_add(MAX_EXCERPT_LINES));
        let all: Vec<&str> = text.lines().collect();
        let lines = all.iter().skip(first as usize - 1).take((last - first + 1) as usize).map(|l| (*l).to_owned()).collect();
        Ok(SourceExcerpt { path: path.to_owned(), first_line: first, lines, total_lines: all.len() })
    }

    /// The text of a repository file. Only files Git lists can be read, so a crafted path
    /// cannot reach outside the repository or into ignored files such as `.env`.
    pub(crate) fn listed_text(&self, s: &Snapshot, path: &str) -> Result<String> {
        if !s.files.contains(path) || crate::size_of_file(&self.repo().root().join(path)).is_none() {
            return Err(EngineError::UnknownFile(path.to_owned()));
        }
        let read = |source| EngineError::Read { path: path.to_owned(), source };
        // A folder on the way may still be a link to somewhere else.
        let file = self.repo().root().join(path).canonicalize().map_err(read)?;
        if !file.starts_with(self.repo().root().canonicalize().map_err(read)?) {
            return Err(EngineError::UnknownFile(path.to_owned()));
        }
        std::fs::read_to_string(file).map_err(read)
    }
}

impl Snapshot {
    pub fn is_repository_file(&self, path: &str) -> bool {
        self.files.contains(path)
    }
}

struct Group<'g> {
    count: u32,
    kinds: BTreeSet<EdgeKind>,
    certainty: Certainty,
    evidence: Vec<&'g Evidence>,
}

/// What a component touches outside itself. For a folder or application the other ends are
/// summed up per folder; for a file or symbol they are named exactly.
fn neighbours(g: &Graph, at: u32, outgoing: bool) -> (Vec<Neighbour>, usize) {
    let inside: HashSet<u32> = g.subtree(at).into_iter().collect();
    let by_group = is_group(g.node(at).kind);
    let mut groups: HashMap<u32, Group> = HashMap::new();
    for &n in &inside {
        let edges: Vec<&Edge> = if outgoing { g.outgoing(n).collect() } else { g.incoming(n).collect() };
        for e in edges {
            let other = if outgoing { e.to } else { e.from };
            if inside.contains(&other) || g.node(other).is_test || g.node(n).is_test {
                continue;
            }
            let key = if by_group {
                g.lineage(other).into_iter().find(|&a| is_group(g.node(a).kind) && g.node(a).kind != NodeKind::Project).unwrap_or(other)
            } else {
                other
            };
            let group = groups.entry(key).or_insert_with(|| Group {
                count: 0,
                kinds: BTreeSet::new(),
                certainty: Certainty::Inferred,
                evidence: Vec::new(),
            });
            group.count += e.count;
            group.kinds.insert(e.kind);
            group.certainty = group.certainty.max(e.certainty);
            if group.evidence.len() < 3 {
                group.evidence.extend(e.evidence.first());
            }
        }
    }
    let total = groups.len();
    let mut list: Vec<Neighbour> = groups
        .into_iter()
        .map(|(n, group)| {
            let node = g.node(n);
            Neighbour {
                id: node.id.clone(),
                name: node.name.clone(),
                kind: node.kind,
                path: node.path.clone(),
                count: group.count,
                kinds: group.kinds,
                certainty: group.certainty,
                evidence: group.evidence.into_iter().cloned().collect(),
            }
        })
        .collect();
    list.sort_by(|a, b| (std::cmp::Reverse(a.count), &a.id).cmp(&(std::cmp::Reverse(b.count), &b.id)));
    list.truncate(MAX_NEIGHBOURS);
    (list, total)
}
