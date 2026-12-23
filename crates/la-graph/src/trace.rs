use crate::{Certainty, EdgeKind, Evidence, Graph};
use serde::Serialize;
use std::collections::HashSet;

pub const MAX_TRACE_STEPS: usize = 60;

/// One hop of a code-derived flow.
#[derive(Debug, Serialize)]
pub struct TraceStep {
    pub from: String,
    pub to: String,
    pub kind: EdgeKind,
    pub certainty: Certainty,
    pub evidence: Evidence,
    pub depth: usize,
}

impl Graph {
    /// Follows calls, messages and table access from a node, depth first, in source order.
    /// This is what the code *can* do, read statically: branches are not evaluated, and each
    /// function is opened once.
    pub fn trace(&self, start: u32, max_depth: usize) -> Vec<TraceStep> {
        let mut steps = Vec::new();
        let mut opened = HashSet::new();
        self.trace_into(start, 1, max_depth, &mut opened, &mut steps);
        steps
    }

    fn trace_into(&self, at: u32, depth: usize, max: usize, opened: &mut HashSet<u32>, steps: &mut Vec<TraceStep>) {
        if depth > max || !opened.insert(at) {
            return;
        }
        let mut hops: Vec<_> = self
            .outgoing(at)
            .filter(|e| !matches!(e.kind, EdgeKind::DependsOn | EdgeKind::Extends | EdgeKind::Implements))
            .filter(|e| !self.node(e.to).is_test)
            .collect();
        hops.sort_by_key(|e| e.evidence[0].line);
        for e in hops {
            if steps.len() >= MAX_TRACE_STEPS {
                return;
            }
            steps.push(TraceStep {
                from: self.node(e.from).id.clone(),
                to: self.node(e.to).id.clone(),
                kind: e.kind,
                certainty: e.certainty,
                evidence: e.evidence[0].clone(),
                depth,
            });
            self.trace_into(e.to, depth + 1, max, opened, steps);
        }
    }
}
