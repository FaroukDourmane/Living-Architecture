import type { CanvasEdge, CanvasNode } from "./Canvas";
import { lanes, type Lane, type Placed } from "./geometry";
import { layered } from "./layout";
import type { DocumentedFlow, EdgeKind, Impact, NodeKind, TraceStep, View, ViewEdge, ViewNode } from "./types";
import { areaOf, count, EDGE_LABEL, KIND_LABEL, pathOfId, plain, shortId } from "./words";

/** What the canvas is asked to show. */
export type Scene =
  | { kind: "map"; focus: string; keep: string | null }
  | { kind: "flow"; id: string }
  | { kind: "trace"; root: string };

export const sceneKey = (s: Scene) => (s.kind === "map" ? `map:${s.focus}:${s.keep ?? ""}` : s.kind === "flow" ? `flow:${s.id}` : `trace:${s.root}`);

export interface Diagram {
  key: string;
  nodes: CanvasNode[];
  edges: CanvasEdge[];
  placed: Placed;
  lanes?: Lane[];
}

const caption = (n: ViewNode) => {
  const what = n.tech ?? KIND_LABEL[n.kind];
  return n.file_count > 1 ? `${what}, ${count(n.file_count, "file")}` : what;
};

function edgeLabel(e: ViewEdge): string {
  const parts = Object.entries(e.kinds) as [EdgeKind, number][];
  return parts.sort((a, b) => b[1] - a[1]).map(([k, n]) => `${EDGE_LABEL[k]} ×${plain(n)}`).join(", ");
}

export async function mapDiagram(view: View, key: string): Promise<Diagram> {
  const edges: CanvasEdge[] = view.edges.map((e) => ({
    id: `${e.from}>${e.to}`, from: e.from, to: e.to, count: e.count, certainty: e.certainty, label: edgeLabel(e),
  }));
  const nodes: CanvasNode[] = view.nodes.map((n) => ({
    id: n.id, name: n.name, kind: n.kind, caption: caption(n), outside: n.outside, canOpen: n.child_count > 0,
  }));
  return { key, nodes, edges, placed: await layered(nodes.map((n) => n.id), edges) };
}

/** Flow steps and traces carry ids only; the id says what the node is. */
function kindOfId(id: string): NodeKind {
  if (id.startsWith("table:")) return "table";
  if (id.startsWith("db:")) return "database";
  if (id.startsWith("api:")) return "api_endpoint";
  if (id.startsWith("ext:")) return "external_service";
  if (id.startsWith("file:")) return "file";
  if (id.startsWith("dir:")) return "module";
  return "function";
}

function fromId(id: string): CanvasNode {
  const kind = kindOfId(id);
  if (!id.startsWith("sym:")) return { id, name: shortId(id), kind, caption: KIND_LABEL[kind] };
  // A method shows its class below its own name, a function its file.
  const parts = shortId(id).split(".");
  const name = parts.pop() ?? "";
  return { id, name, kind, caption: parts.join(".") || (pathOfId(id).split("/").pop() ?? "") };
}

export function flowDiagram(flow: DocumentedFlow, key: string): Diagram {
  const { lanes: rows, ...placed } = lanes(flow.steps.map((s) => ({ node: s.node, area: areaOf(s.node) })));
  const nodes = [...new Map(flow.steps.map((s) => [s.node, { ...fromId(s.node), missing: !s.exists }])).values()];
  const edges: CanvasEdge[] = flow.steps.slice(1).map((s, i) => ({
    id: `step-${i + 1}`, from: flow.steps[i]!.node, to: s.node, count: 1, certainty: s.reached ?? "none",
  }));
  return { key, nodes, edges, placed, lanes: rows };
}

export async function traceDiagram(root: string, steps: TraceStep[], key: string): Promise<Diagram> {
  const ids = [...new Set([root, ...steps.flatMap((s) => [s.from, s.to])])];
  const edges: CanvasEdge[] = steps.map((s, i) => ({
    id: `trace-${i}`, from: s.from, to: s.to, count: 1, certainty: s.certainty, label: EDGE_LABEL[s.kind],
  }));
  return { key, nodes: ids.map(fromId), edges, placed: await layered(ids, edges) };
}

export function marked(nodes: CanvasNode[], impact: Impact | null): CanvasNode[] {
  if (!impact) return nodes;
  return nodes.map((n) => {
    const box = impact.boxes[n.id];
    return box ? { ...n, mark: box.changed > 0 ? "changed" : "affected" } : n;
  });
}
