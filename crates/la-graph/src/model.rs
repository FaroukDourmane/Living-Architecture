use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NodeKind {
    Project,
    Application,
    Library,
    Module,
    File,
    Service,
    Controller,
    Component,
    Class,
    Interface,
    Function,
    Job,
    ApiEndpoint,
    Database,
    Table,
    Infrastructure,
    ExternalService,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EdgeKind {
    DependsOn,
    Calls,
    CommunicatesWith,
    ReadsFrom,
    WritesTo,
    Implements,
    Extends,
}

/// How a relationship is known. The order matters: when two pieces of evidence support the
/// same edge, the strongest wins.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Certainty {
    /// Matched by a named heuristic (a string, a naming convention). Plausible, not proven.
    Inferred,
    /// Parsed from source and resolved to its exact target.
    Verified,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Evidence {
    pub file: String,
    pub line: u32,
    /// The analysis rule that produced the edge, e.g. `import` or `http-path-match`.
    pub rule: String,
}

/// Ids are built from what an entity *is* (`file:a/b.ts`, `sym:a/b.ts#Class.method`,
/// `table:Product`), never from a counter, so they survive re-analysis.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Node {
    pub id: String,
    pub kind: NodeKind,
    pub name: String,
    pub parent: Option<String>,
    pub path: Option<String>,
    pub line: Option<u32>,
    pub end_line: Option<u32>,
    pub tech: Option<String>,
    /// Taken from the code's own doc comment; never generated.
    pub description: Option<String>,
    pub is_test: bool,
}

impl Node {
    pub fn new(id: impl Into<String>, kind: NodeKind, name: impl Into<String>, parent: Option<&str>) -> Self {
        Self {
            id: id.into(),
            kind,
            name: name.into(),
            parent: parent.map(str::to_owned),
            path: None,
            line: None,
            end_line: None,
            tech: None,
            description: None,
            is_test: false,
        }
    }

    #[must_use]
    pub fn at(self, path: &str, line: Option<u32>, end_line: Option<u32>) -> Self {
        Self { path: Some(path.to_owned()), line, end_line, ..self }
    }

    #[must_use]
    pub fn with_tech(self, tech: Option<String>) -> Self {
        Self { tech, ..self }
    }

    #[must_use]
    pub fn described(self, description: Option<String>) -> Self {
        Self { description, ..self }
    }

    #[must_use]
    pub fn test(self, is_test: bool) -> Self {
        Self { is_test, ..self }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Edge {
    pub from: u32,
    pub to: u32,
    pub kind: EdgeKind,
    pub certainty: Certainty,
    pub evidence: Vec<Evidence>,
    /// Occurrences in the code; `evidence` keeps only the first few of them.
    pub count: u32,
}

const MAX_EVIDENCE: usize = 12;

#[derive(Default)]
pub struct GraphBuilder {
    nodes: Vec<Node>,
    index: HashMap<String, u32>,
    edges: Vec<Edge>,
    edge_index: HashMap<(u32, u32, EdgeKind), usize>,
}

impl GraphBuilder {
    /// Adds a node; the first definition of an id wins (TypeScript overloads repeat a name).
    pub fn add_node(&mut self, node: Node) {
        if self.index.contains_key(&node.id) {
            return;
        }
        self.index.insert(node.id.clone(), self.nodes.len() as u32);
        self.nodes.push(node);
    }

    pub fn contains(&self, id: &str) -> bool {
        self.index.contains_key(id)
    }

    /// Adds an edge if both ends exist and differ; returns whether it did.
    pub fn add_edge(&mut self, from: &str, to: &str, kind: EdgeKind, certainty: Certainty, evidence: Evidence) -> bool {
        let (Some(&from), Some(&to)) = (self.index.get(from), self.index.get(to)) else {
            return false;
        };
        if from == to {
            return false;
        }
        if let Some(&at) = self.edge_index.get(&(from, to, kind)) {
            let edge = &mut self.edges[at];
            edge.certainty = edge.certainty.max(certainty);
            edge.count += 1;
            if edge.evidence.len() < MAX_EVIDENCE && !edge.evidence.contains(&evidence) {
                edge.evidence.push(evidence);
            }
            return true;
        }
        self.edge_index.insert((from, to, kind), self.edges.len());
        self.edges.push(Edge { from, to, kind, certainty, evidence: vec![evidence], count: 1 });
        true
    }

    pub fn build(self) -> Graph {
        Graph::assemble(self.nodes, self.index, self.edges)
    }
}

#[derive(Clone)]
pub struct Graph {
    nodes: Vec<Node>,
    index: HashMap<String, u32>,
    edges: Vec<Edge>,
    parent: Vec<Option<u32>>,
    children: Vec<Vec<u32>>,
    outgoing: Vec<Vec<u32>>,
    incoming: Vec<Vec<u32>>,
}

impl Graph {
    fn assemble(nodes: Vec<Node>, index: HashMap<String, u32>, edges: Vec<Edge>) -> Self {
        let parent: Vec<Option<u32>> =
            nodes.iter().map(|n| n.parent.as_ref().and_then(|p| index.get(p)).copied()).collect();
        let mut children = vec![Vec::new(); nodes.len()];
        for (i, p) in parent.iter().enumerate() {
            if let Some(p) = p {
                children[*p as usize].push(i as u32);
            }
        }
        let mut outgoing = vec![Vec::new(); nodes.len()];
        let mut incoming = vec![Vec::new(); nodes.len()];
        for (i, e) in edges.iter().enumerate() {
            outgoing[e.from as usize].push(i as u32);
            incoming[e.to as usize].push(i as u32);
        }
        Self { nodes, index, edges, parent, children, outgoing, incoming }
    }

    pub fn nodes(&self) -> &[Node] {
        &self.nodes
    }
    pub fn edges(&self) -> &[Edge] {
        &self.edges
    }
    pub fn find(&self, id: &str) -> Option<u32> {
        self.index.get(id).copied()
    }
    pub fn node(&self, at: u32) -> &Node {
        &self.nodes[at as usize]
    }
    pub fn parent_of(&self, at: u32) -> Option<u32> {
        self.parent[at as usize]
    }
    pub fn children_of(&self, at: u32) -> &[u32] {
        &self.children[at as usize]
    }
    pub fn outgoing(&self, at: u32) -> impl Iterator<Item = &Edge> {
        self.outgoing[at as usize].iter().map(|&i| &self.edges[i as usize])
    }
    pub fn incoming(&self, at: u32) -> impl Iterator<Item = &Edge> {
        self.incoming[at as usize].iter().map(|&i| &self.edges[i as usize])
    }

    /// The node and its ancestors, nearest first.
    pub fn lineage(&self, at: u32) -> Vec<u32> {
        std::iter::successors(Some(at), |&n| self.parent_of(n)).collect()
    }

    /// The node and everything inside it.
    pub fn subtree(&self, at: u32) -> Vec<u32> {
        let mut all = vec![at];
        let mut next = 0;
        while next < all.len() {
            all.extend_from_slice(self.children_of(all[next]));
            next += 1;
        }
        all
    }
}
