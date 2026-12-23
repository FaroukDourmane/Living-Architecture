import ELK, { type ElkExtendedEdge, type ElkNode } from "elkjs/lib/elk-api";
import workerUrl from "elkjs/lib/elk-worker.min.js?url";
import { BOX, type Placed, type Point } from "./geometry";

// Laying out a graph can take a while; it runs in a worker so that the window stays free.
const elk = new ELK({ workerUrl });

export interface LayoutEdge { id: string; from: string; to: string }

export async function layered(ids: string[], edges: LayoutEdge[]): Promise<Placed> {
  const graph: ElkNode = {
    id: "root",
    layoutOptions: {
      "elk.algorithm": "layered",
      "elk.direction": "RIGHT",
      "elk.edgeRouting": "ORTHOGONAL",
      "elk.layered.spacing.nodeNodeBetweenLayers": "56",
      "elk.spacing.nodeNode": "24",
      "elk.layered.spacing.edgeNodeBetweenLayers": "18",
      "elk.layered.spacing.edgeEdgeBetweenLayers": "9",
      "elk.layered.crossingMinimization.strategy": "LAYER_SWEEP",
      "elk.layered.nodePlacement.strategy": "NETWORK_SIMPLEX",
      "elk.layered.considerModelOrder.strategy": "NODES_AND_EDGES",
      // Things with no connection would otherwise stretch the drawing into one long line.
      "elk.separateConnectedComponents": "true",
      "elk.spacing.componentComponent": "40",
      "elk.aspectRatio": "2",
    },
    children: ids.map((id) => ({ id, ...BOX })),
    edges: edges.map((e) => ({ id: e.id, sources: [e.from], targets: [e.to] })),
  };
  const result = await elk.layout(graph) as ElkNode;
  const boxes = new Map((result.children ?? []).map((c) => [c.id, { id: c.id, x: c.x ?? 0, y: c.y ?? 0, ...BOX }]));
  const lines = new Map(((result.edges ?? []) as ElkExtendedEdge[]).map((e) => [e.id, { id: e.id, points: pointsOf(e) }]));
  return { boxes, lines, width: result.width ?? 0, height: result.height ?? 0 };
}

function pointsOf(edge: ElkExtendedEdge): Point[] {
  return (edge.sections ?? []).flatMap((s) => [s.startPoint, ...(s.bendPoints ?? []), s.endPoint]);
}
