use crate::{Certainty, EdgeKind, Graph, NodeKind};
use serde::Serialize;
use std::collections::{BTreeMap, HashMap, HashSet};

/// One screen of the diagram: the children of a focused node, the outside things they talk
/// to, and the relationships between them, each summed up from everything underneath.
#[derive(Debug, Serialize)]
pub struct View {
    pub focus: String,
    pub breadcrumb: Vec<Crumb>,
    pub nodes: Vec<ViewNode>,
    pub edges: Vec<ViewEdge>,
    /// Never dropped silently: the screen says how many nodes were left out.
    pub hidden_children: usize,
    pub hidden_outside: usize,
}

#[derive(Debug, Serialize)]
pub struct Crumb {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Serialize)]
pub struct ViewNode {
    pub id: String,
    pub name: String,
    pub kind: NodeKind,
    pub tech: Option<String>,
    pub description: Option<String>,
    /// Outside the focus: shown as context.
    pub outside: bool,
    pub child_count: usize,
    pub file_count: usize,
}

#[derive(Debug, Serialize)]
pub struct ViewEdge {
    pub from: String,
    pub to: String,
    pub count: u32,
    pub kinds: BTreeMap<EdgeKind, u32>,
    pub certainty: Certainty,
    pub inferred_count: u32,
}

#[derive(Debug, Clone, Copy)]
pub struct ViewOptions {
    pub max_children: usize,
    pub max_outside: usize,
    pub include_tests: bool,
    /// A child to show whatever its rank.
    pub keep: Option<u32>,
}

impl Default for ViewOptions {
    fn default() -> Self {
        Self { max_children: 40, max_outside: 12, include_tests: false, keep: None }
    }
}

struct Sum {
    count: u32,
    inferred: u32,
    kinds: BTreeMap<EdgeKind, u32>,
}

impl Graph {
    pub fn view(&self, focus: u32, options: ViewOptions) -> View {
        let path = self.lineage(focus);
        let slots = self.slots(focus, &path);
        let sums = self.sum_edges(&slots, focus, options.include_tests);

        let mut weight: HashMap<u32, u32> = HashMap::new();
        for ((from, to), sum) in &sums {
            *weight.entry(*from).or_default() += sum.count;
            *weight.entry(*to).or_default() += sum.count;
        }
        let ranked = |mut ids: Vec<u32>| {
            ids.sort_by_key(|&n| {
                (std::cmp::Reverse(weight.get(&n).copied().unwrap_or(0)), self.node(n).name.clone())
            });
            ids
        };

        let mut children = ranked(
            self.children_of(focus)
                .iter()
                .copied()
                .filter(|&n| options.include_tests || !self.node(n).is_test)
                .collect(),
        );
        let hidden_children = children.len().saturating_sub(options.max_children);
        let kept = options.keep.filter(|k| children.iter().position(|c| c == k).is_some_and(|i| i >= options.max_children));
        children.truncate(options.max_children);
        if let Some(kept) = kept {
            children.pop();
            children.push(kept);
        }
        let shown: HashSet<u32> = children.iter().copied().collect();

        // Outside things are worth showing only when a child that is on screen touches them.
        let mut touched: HashSet<u32> = HashSet::new();
        for (from, to) in sums.keys() {
            if shown.contains(from) && !self.is_child(*to, focus) {
                touched.insert(*to);
            }
            if shown.contains(to) && !self.is_child(*from, focus) {
                touched.insert(*from);
            }
        }
        let mut outside = ranked(touched.into_iter().collect());
        let hidden_outside = outside.len().saturating_sub(options.max_outside);
        outside.truncate(options.max_outside);
        let outside_set: HashSet<u32> = outside.iter().copied().collect();

        let mut edges: Vec<ViewEdge> = sums
            .into_iter()
            .filter(|((f, t), _)| {
                let known = |n: &u32| shown.contains(n) || outside_set.contains(n);
                known(f) && known(t) && (shown.contains(f) || shown.contains(t))
            })
            .map(|((f, t), sum)| ViewEdge {
                from: self.node(f).id.clone(),
                to: self.node(t).id.clone(),
                count: sum.count,
                certainty: if sum.inferred == sum.count { Certainty::Inferred } else { Certainty::Verified },
                inferred_count: sum.inferred,
                kinds: sum.kinds,
            })
            .collect();
        edges.sort_by(|a, b| (&a.from, &a.to).cmp(&(&b.from, &b.to)));

        View {
            focus: self.node(focus).id.clone(),
            breadcrumb: path
                .iter()
                .rev()
                .map(|&n| Crumb { id: self.node(n).id.clone(), name: self.node(n).name.clone() })
                .collect(),
            nodes: children
                .iter()
                .map(|&n| self.view_node(n, false))
                .chain(outside.iter().map(|&n| self.view_node(n, true)))
                .collect(),
            edges,
            hidden_children,
            hidden_outside,
        }
    }

    fn is_child(&self, n: u32, focus: u32) -> bool {
        self.parent_of(n) == Some(focus)
    }

    fn view_node(&self, at: u32, outside: bool) -> ViewNode {
        let node = self.node(at);
        ViewNode {
            id: node.id.clone(),
            name: node.name.clone(),
            kind: node.kind,
            tech: node.tech.clone(),
            description: node.description.clone(),
            outside,
            child_count: self.children_of(at).iter().filter(|&&c| !self.node(c).is_test).count(),
            file_count: self
                .subtree(at)
                .iter()
                .filter(|&&n| self.node(n).kind == NodeKind::File && !self.node(n).is_test)
                .count(),
        }
    }

    /// For every node, the box that stands for it on this screen: the child of the focus it
    /// sits in, or, outside the focus, the highest group that does not contain the focus.
    fn slots(&self, focus: u32, path: &[u32]) -> Vec<Option<u32>> {
        let on_path: HashSet<u32> = path.iter().copied().collect();
        let mut slots: Vec<Option<u32>> = vec![None; self.nodes().len()];
        let mut stack: Vec<(u32, Option<u32>)> = (0..self.nodes().len() as u32)
            .filter(|&n| self.parent_of(n).is_none())
            .map(|n| (n, None))
            .collect();
        while let Some((n, inherited)) = stack.pop() {
            let slot = match inherited {
                Some(slot) => Some(slot),
                None if on_path.contains(&n) || n == focus => None,
                None => Some(n),
            };
            slots[n as usize] = slot;
            stack.extend(self.children_of(n).iter().map(|&c| (c, slot)));
        }
        slots
    }

    fn sum_edges(&self, slots: &[Option<u32>], focus: u32, tests: bool) -> HashMap<(u32, u32), Sum> {
        let mut sums: HashMap<(u32, u32), Sum> = HashMap::new();
        for e in self.edges() {
            if !tests && (self.node(e.from).is_test || self.node(e.to).is_test) {
                continue;
            }
            let (Some(from), Some(to)) = (slots[e.from as usize], slots[e.to as usize]) else { continue };
            if from == to || !(self.is_child(from, focus) || self.is_child(to, focus)) {
                continue;
            }
            let sum = sums
                .entry((from, to))
                .or_insert_with(|| Sum { count: 0, inferred: 0, kinds: BTreeMap::new() });
            sum.count += e.count;
            if e.certainty == Certainty::Inferred {
                sum.inferred += e.count;
            }
            *sum.kinds.entry(e.kind).or_default() += e.count;
        }
        sums
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use crate::*;

    fn evidence(line: u32) -> Evidence {
        Evidence { file: "x.ts".into(), line, rule: "import".into() }
    }

    fn sample() -> Graph {
        let mut b = GraphBuilder::default();
        for (id, kind, parent) in [
            ("p", NodeKind::Project, None),
            ("a", NodeKind::Application, Some("p")),
            ("a1", NodeKind::File, Some("a")),
            ("a2", NodeKind::File, Some("a")),
            ("b", NodeKind::Application, Some("p")),
            ("b1", NodeKind::File, Some("b")),
        ] {
            b.add_node(Node::new(id, kind, id, parent));
        }
        b.add_edge("a1", "a2", EdgeKind::DependsOn, Certainty::Verified, evidence(1));
        b.add_edge("a1", "b1", EdgeKind::CommunicatesWith, Certainty::Inferred, evidence(2));
        b.add_edge("a2", "b1", EdgeKind::DependsOn, Certainty::Verified, evidence(3));
        b.build()
    }

    #[test]
    fn overview_sums_edges_between_applications_and_drops_inner_ones() {
        let g = sample();
        let v = g.view(g.find("p").unwrap(), ViewOptions::default());
        assert_eq!(v.nodes.len(), 2);
        assert_eq!(v.edges.len(), 1);
        assert_eq!((v.edges[0].count, v.edges[0].inferred_count), (2, 1));
        assert_eq!(v.edges[0].certainty, Certainty::Verified);
    }

    #[test]
    fn drilling_in_shows_children_and_the_outside_app_as_one_box() {
        let g = sample();
        let v = g.view(g.find("a").unwrap(), ViewOptions::default());
        let outside: Vec<_> = v.nodes.iter().filter(|n| n.outside).map(|n| n.id.as_str()).collect();
        assert_eq!(outside, ["b"]);
        assert_eq!(v.edges.len(), 3);
        let inferred = v.edges.iter().find(|e| e.from == "a1" && e.to == "b").unwrap();
        assert_eq!(inferred.certainty, Certainty::Inferred);
    }

    #[test]
    fn a_capped_view_says_how_much_it_hides() {
        let g = sample();
        let v = g.view(g.find("a").unwrap(), ViewOptions { max_children: 1, ..Default::default() });
        assert_eq!(v.hidden_children, 1);
    }

    #[test]
    fn repeated_edges_merge_and_keep_the_strongest_certainty() {
        let mut b = GraphBuilder::default();
        b.add_node(Node::new("a", NodeKind::File, "a", None));
        b.add_node(Node::new("b", NodeKind::File, "b", None));
        b.add_edge("a", "b", EdgeKind::Calls, Certainty::Inferred, evidence(1));
        b.add_edge("a", "b", EdgeKind::Calls, Certainty::Verified, evidence(2));
        assert!(!b.add_edge("a", "missing", EdgeKind::Calls, Certainty::Verified, evidence(3)));
        let g = b.build();
        assert_eq!(g.edges().len(), 1);
        assert_eq!((g.edges()[0].certainty, g.edges()[0].count), (Certainty::Verified, 2));
    }

    #[test]
    fn trace_follows_calls_in_source_order_and_survives_cycles() {
        let mut b = GraphBuilder::default();
        for id in ["a", "b", "c"] {
            b.add_node(Node::new(id, NodeKind::Function, id, None));
        }
        b.add_edge("a", "c", EdgeKind::Calls, Certainty::Verified, evidence(9));
        b.add_edge("a", "b", EdgeKind::Calls, Certainty::Verified, evidence(2));
        b.add_edge("b", "a", EdgeKind::Calls, Certainty::Verified, evidence(5));
        let g = b.build();
        let steps = g.trace(g.find("a").unwrap(), 5);
        let order: Vec<_> = steps.iter().map(|s| (s.from.as_str(), s.to.as_str())).collect();
        assert_eq!(order, [("a", "b"), ("b", "a"), ("a", "c")]);
    }
}
