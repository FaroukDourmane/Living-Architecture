// Where boxes and lines go. No layout engine and no page here, so that it can be tested alone.

export interface Point { x: number; y: number }
export interface Box extends Point { id: string; width: number; height: number }
export interface Line { id: string; points: Point[] }
export interface Placed { boxes: Map<string, Box>; lines: Map<string, Line>; width: number; height: number }

export const BOX = { width: 196, height: 62 };

const LANE = { left: 24, gap: 44, column: BOX.width + 64, height: BOX.height + 58 };

export interface Lane { name: string; y: number; height: number }

/**
 * A documented flow as lanes: one row per application, one column per step, so reading left
 * to right is reading in time. A component used twice keeps its first place.
 */
export function lanes(steps: { node: string; area: string }[]): Placed & { lanes: Lane[] } {
  const areas = [...new Set(steps.map((s) => s.area))];
  const boxes = new Map<string, Box>();
  steps.forEach((s, i) => {
    if (boxes.has(s.node)) return;
    const row = areas.indexOf(s.area);
    boxes.set(s.node, {
      id: s.node,
      x: LANE.left + i * LANE.column,
      // Neighbours alternate in height, which leaves room for the lines between them.
      y: row * (LANE.height * 2 + LANE.gap) + LANE.gap + (i % 2) * LANE.height,
      ...BOX,
    });
  });
  const lines = new Map<string, Line>();
  steps.slice(1).forEach((s, i) => {
    const from = boxes.get(steps[i]!.node)!;
    const to = boxes.get(s.node)!;
    lines.set(`step-${i + 1}`, { id: `step-${i + 1}`, points: between(from, to) });
  });
  return {
    boxes,
    lines,
    width: LANE.left * 2 + steps.length * LANE.column,
    height: areas.length * (LANE.height * 2 + LANE.gap),
    lanes: areas.map((name, i) => ({ name, y: i * (LANE.height * 2 + LANE.gap), height: LANE.height * 2 + LANE.gap - 10 })),
  };
}

function between(a: Box, b: Box): Point[] {
  const middle = (box: Box) => box.y + box.height / 2;
  if (b.x > a.x) {
    const start = { x: a.x + a.width, y: middle(a) };
    const end = { x: b.x, y: middle(b) };
    const turn = b.x - 32;
    return [start, { x: turn, y: start.y }, { x: turn, y: end.y }, end];
  }
  // Going back in time: leave from below and come in from below.
  const floor = Math.max(a.y + a.height, b.y + b.height) + 26;
  return [
    { x: a.x + a.width / 2, y: a.y + a.height },
    { x: a.x + a.width / 2, y: floor },
    { x: b.x + b.width / 2, y: floor },
    { x: b.x + b.width / 2, y: b.y + b.height },
  ];
}

/** A line with softened corners. */
export function pathOf(points: Point[]): string {
  const [first, ...rest] = points;
  if (!first) return "";
  let d = `M${first.x},${first.y}`;
  rest.forEach((p, i) => {
    const next = rest[i + 1];
    if (!next) {
      d += `L${p.x},${p.y}`;
      return;
    }
    const before = points[i]!;
    const r = Math.min(8, Math.hypot(p.x - before.x, p.y - before.y) / 2, Math.hypot(next.x - p.x, next.y - p.y) / 2);
    const enter = toward(p, before, r);
    const leave = toward(p, next, r);
    d += `L${enter.x},${enter.y}Q${p.x},${p.y} ${leave.x},${leave.y}`;
  });
  return d;
}

function toward(from: Point, to: Point, distance: number): Point {
  const length = Math.hypot(to.x - from.x, to.y - from.y) || 1;
  return { x: from.x + ((to.x - from.x) / length) * distance, y: from.y + ((to.y - from.y) / length) * distance };
}

/** The middle of the longest stretch of a line, where a label has the most room. */
export function labelPoint(points: Point[]): Point | null {
  let best: { length: number; at: Point } | null = null;
  points.slice(1).forEach((p, i) => {
    const q = points[i]!;
    const length = Math.hypot(p.x - q.x, p.y - q.y);
    if (!best || length > best.length) best = { length, at: { x: (p.x + q.x) / 2, y: (p.y + q.y) / 2 } };
  });
  return (best as { at: Point } | null)?.at ?? null;
}

export const EDGE_GAP = 40;

/** Where to move the drawing so that `at` is in the middle, without showing emptiness past its ends. */
export function centred(at: number, frame: number, drawing: number, zoom: number): number {
  const size = drawing * zoom;
  if (size + EDGE_GAP * 2 <= frame) return (frame - size) / 2;
  return Math.min(EDGE_GAP, Math.max(frame - size - EDGE_GAP, frame / 2 - at * zoom));
}
