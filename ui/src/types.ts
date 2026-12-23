// The shapes the Rust commands return (crates/la-graph, la-engine, la-knowledge, la-git).

export type NodeKind =
  | "project" | "application" | "library" | "module" | "file" | "service" | "controller" | "component"
  | "class" | "interface" | "function" | "job" | "api_endpoint" | "database" | "table" | "infrastructure"
  | "external_service";

export type EdgeKind =
  | "depends_on" | "calls" | "communicates_with" | "reads_from" | "writes_to" | "implements" | "extends";

export type Certainty = "inferred" | "verified";

export interface Evidence { file: string; line: number; rule: string }

export interface ViewNode {
  id: string;
  name: string;
  kind: NodeKind;
  tech: string | null;
  description: string | null;
  outside: boolean;
  child_count: number;
  file_count: number;
}

export interface ViewEdge {
  from: string;
  to: string;
  count: number;
  kinds: Partial<Record<EdgeKind, number>>;
  certainty: Certainty;
  inferred_count: number;
}

export interface View {
  focus: string;
  breadcrumb: { id: string; name: string }[];
  nodes: ViewNode[];
  edges: ViewEdge[];
  hidden_children: number;
  hidden_outside: number;
}

export interface GraphNode {
  id: string;
  kind: NodeKind;
  name: string;
  parent: string | null;
  path: string | null;
  line: number | null;
  end_line: number | null;
  tech: string | null;
  description: string | null;
}

export interface Neighbour {
  id: string;
  name: string;
  kind: NodeKind;
  path: string | null;
  count: number;
  kinds: EdgeKind[];
  certainty: Certainty;
  evidence: Evidence[];
}

export interface Item { id: string; name: string; kind: NodeKind }
export interface Child extends Item { has_children: boolean }

export type RecordKind = "decision" | "policy" | "business_rule" | "invariant" | "constraint";

export interface KnowledgeRecord {
  id: string;
  kind: RecordKind;
  status: "confirmed" | "suggested";
  title: string;
  statement: string;
  reason: string | null;
  alternatives: string[];
  affects: string[];
  sources: { file: string; quote: string; line: number | null }[];
  broken_links: string[];
}

export interface FlowStep {
  title: string;
  detail: string;
  node: string;
  tables: string[];
  records: string[];
  on_failure: string | null;
  exists: boolean;
  reached: Certainty | null;
}

export interface DocumentedFlow { id: string; title: string; summary: string; steps: FlowStep[] }
export interface Knowledge { records: KnowledgeRecord[]; flows: DocumentedFlow[]; problems: string[] }

export interface Inspection {
  node: GraphNode;
  breadcrumb: [string, string][];
  incoming: Neighbour[];
  outgoing: Neighbour[];
  incoming_total: number;
  outgoing_total: number;
  contents: Item[];
  contents_total: number;
  records: KnowledgeRecord[];
  flows: [string, string][];
}

export interface SearchHit { what: "node" | "record" | "flow"; id: string; name: string; detail: string; kind: NodeKind | null }

export interface TraceStep { from: string; to: string; kind: EdgeKind; certainty: Certainty; evidence: Evidence; depth: number }

export interface Commit { hash: string; author: string; date: string; subject: string }
export interface Change { kind: "added" | "modified" | "deleted" | "renamed"; path: string; old_path: string | null }

export interface Stats {
  files: number;
  files_with_syntax_errors: number;
  endpoints: number;
  routes_unread: number;
  symbols: number;
  tables: number;
  imports: number;
  asset_imports: number;
  missing_imports: number;
  missing_import_samples: string[];
  calls: number;
  calls_resolved: number;
  http_calls: number;
  http_calls_matched: number;
  http_calls_ambiguous: number;
  messages_sent: number;
  messages_matched: number;
}

export interface Status {
  name: string;
  root: string;
  head: { branch: string | null; commit: Commit | null };
  changes: Change[];
  stats: Stats;
  nodes: number;
  edges: number;
  inferred_edges: number;
  knowledge_problems: string[];
}

export interface Report {
  files_read: number;
  files_parsed: number;
  files_removed: number;
  total_ms: number;
  unchanged: boolean;
  architecture: {
    added_nodes: string[];
    removed_nodes: string[];
    added_edges: [string, string][];
    removed_edges: [string, string][];
    not_listed: number;
  };
}

export interface Impact {
  changed: string[];
  outside_graph: string[];
  affected: { id: string; name: string; kind: NodeKind; path: string | null; depth: number; certainty: Certainty }[];
  affected_total: number;
  tables: string[];
  records: KnowledgeRecord[];
  flows: [string, string][];
  boxes: Record<string, { changed: number; affected: number }>;
}

export interface SourceExcerpt { path: string; first_line: number; lines: string[]; total_lines: number }
