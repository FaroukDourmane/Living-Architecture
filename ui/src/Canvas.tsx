import { useCallback, useEffect, useLayoutEffect, useRef, useState, type KeyboardEvent, type PointerEvent, type ReactNode } from "react";
import { centred, EDGE_GAP, labelPoint, pathOf, type Lane, type Placed } from "./geometry";
import type { Certainty, NodeKind } from "./types";
import { KIND_LABEL, tone } from "./words";

export interface CanvasNode {
  id: string;
  name: string;
  kind: NodeKind;
  caption: string;
  outside?: boolean;
  canOpen?: boolean;
  missing?: boolean;
  mark?: "changed" | "affected" | null;
}

export interface CanvasEdge {
  id: string;
  from: string;
  to: string;
  count: number;
  /** `none`: only the documentation says so. */
  certainty: Certainty | "none";
  label?: string;
}

interface Props {
  nodes: CanvasNode[];
  edges: CanvasEdge[];
  placed: Placed;
  lanes?: Lane[];
  /** The drawing is fitted to the window whenever this changes. */
  fitKey: string;
  selected: string | null;
  /** Flow mode: the step being shown. */
  activeEdge?: string | null;
  activeNode?: string | null;
  passed?: Set<string>;
  onSelect: (id: string | null) => void;
  onOpen: (id: string) => void;
  children?: ReactNode;
}

interface Camera { x: number; y: number; zoom: number }

const ZOOM = { min: 0.15, max: 2.5 };
/** More labels than this cover each other; the lines then answer when pointed at. */
const MAX_LABELS = 3;
const FLOW_ZOOM = 0.8;
const DOUBLE_CLICK_MS = 500;
const clamp = (z: number) => Math.min(ZOOM.max, Math.max(ZOOM.min, z));

export function Canvas(props: Props) {
  const { nodes, edges, placed, lanes, fitKey, selected, activeEdge, activeNode, passed, onSelect, onOpen, children } = props;
  const frame = useRef<HTMLDivElement>(null);
  const [camera, setCamera] = useState<Camera>({ x: 0, y: 0, zoom: 1 });
  const [hovered, setHovered] = useState<string | null>(null);
  const drag = useRef<{ x: number; y: number; moved: boolean } | null>(null);
  /** A drag that ends on a box must not count as a click on it. */
  const panned = useRef(false);

  const fit = useCallback(() => {
    const box = frame.current?.getBoundingClientRect();
    if (!box || !placed.width) return;
    const margin = EDGE_GAP;
    const zoom = clamp(Math.min((box.width - margin * 2) / placed.width, (box.height - margin * 2) / placed.height, 1.15));
    setCamera({ zoom, x: (box.width - placed.width * zoom) / 2, y: (box.height - placed.height * zoom) / 2 });
  }, [placed]);

  // A live refresh draws the same place again; only another place moves the camera.
  const fitted = useRef<string | null>(null);
  const shown = useRef<string | null>(null);
  useLayoutEffect(() => {
    if (fitted.current === fitKey) return;
    fitted.current = fitKey;
    shown.current = null;
    fit();
  }, [fitKey, fit]);

  // React's wheel handler cannot stop the page from scrolling, so this one is added by hand.
  useEffect(() => {
    const el = frame.current;
    if (!el) return;
    const wheel = (e: WheelEvent) => {
      e.preventDefault();
      const box = el.getBoundingClientRect();
      const at = { x: e.clientX - box.left, y: e.clientY - box.top };
      setCamera((c) => {
        const zoom = clamp(c.zoom * Math.exp(-e.deltaY * 0.0014));
        const ratio = zoom / c.zoom;
        return { zoom, x: at.x - (at.x - c.x) * ratio, y: at.y - (at.y - c.y) * ratio };
      });
    };
    el.addEventListener("wheel", wheel, { passive: false });
    return () => el.removeEventListener("wheel", wheel);
  }, []);

  const bringIntoView = useCallback((id: string, minZoom: number) => {
    const target = placed.boxes.get(id);
    const box = frame.current?.getBoundingClientRect();
    if (!target || !box) return;
    setCamera((c) => {
      const zoom = Math.max(c.zoom, minZoom);
      const x = target.x * zoom + c.x;
      const y = target.y * zoom + c.y;
      const inside = zoom === c.zoom && x > 8 && y > 40 && x + target.width * zoom < box.width - 8 && y + target.height * zoom < box.height - 40;
      if (inside) return c;
      return {
        zoom,
        x: centred(target.x + target.width / 2, box.width, placed.width, zoom),
        y: centred(target.y + target.height / 2, box.height, placed.height, zoom),
      };
    });
  }, [placed]);

  // Bring the current step, or the component just selected, into view: once, so that a live
  // refresh does not undo the user's own panning.
  const focus = activeNode ?? selected;
  const clicked = useRef(false);
  useLayoutEffect(() => {
    if (!focus) shown.current = null;
    if (!focus || shown.current === focus || !placed.boxes.has(focus)) return;
    shown.current = focus;
    const show = () => bringIntoView(focus, activeNode ? FLOW_ZOOM : 0);
    const wait = clicked.current && !activeNode;
    clicked.current = false;
    if (!wait) return show();
    // A second click may follow; the box must still be under the pointer then.
    const timer = setTimeout(show, DOUBLE_CLICK_MS);
    return () => clearTimeout(timer);
  }, [focus, activeNode, placed, bringIntoView]);

  const down = (e: PointerEvent) => {
    panned.current = false;
    if (e.button !== 0) return;
    drag.current = { x: e.clientX, y: e.clientY, moved: false };
  };
  const move = (e: PointerEvent) => {
    const d = drag.current;
    if (!d) return;
    const dx = e.clientX - d.x;
    const dy = e.clientY - d.y;
    if (!d.moved && Math.hypot(dx, dy) < 4) return;
    panned.current = true;
    if (!d.moved) frame.current?.setPointerCapture(e.pointerId);
    drag.current = { x: e.clientX, y: e.clientY, moved: true };
    setCamera((c) => ({ ...c, x: c.x + dx, y: c.y + dy }));
  };
  const up = (e: PointerEvent) => {
    const d = drag.current;
    drag.current = null;
    if (d && !d.moved && !(e.target as Element).closest("[data-node]")) onSelect(null);
  };

  // The first click opens the details panel, which can slide under the pointer: the second
  // click then lands on the panel, so it is listened for on the whole window.
  const lastClick = useRef<{ id: string | null; at: number }>({ id: null, at: 0 });
  useEffect(() => {
    const twice = () => {
      const { id, at } = lastClick.current;
      if (id && performance.now() - at < DOUBLE_CLICK_MS) onOpen(id);
    };
    window.addEventListener("dblclick", twice);
    return () => window.removeEventListener("dblclick", twice);
  }, [onOpen]);

  const zoomBy = (factor: number) => {
    const box = frame.current!.getBoundingClientRect();
    setCamera((c) => {
      const zoom = clamp(c.zoom * factor);
      const ratio = zoom / c.zoom;
      return { zoom, x: box.width / 2 - (box.width / 2 - c.x) * ratio, y: box.height / 2 - (box.height / 2 - c.y) * ratio };
    });
  };

  const inFlow = activeEdge !== undefined;
  // The place being looked at from inside is selected too, but is not drawn itself.
  const lit = [hovered, inFlow ? null : selected].find((id) => id && placed.boxes.has(id)) ?? null;
  const near = new Set(lit ? edges.filter((e) => e.from === lit || e.to === lit).flatMap((e) => [e.from, e.to]) : []);
  // Lit lines are drawn last, above the others.
  const ordered = [...edges].sort((a, b) => rank(a) - rank(b));
  function rank(e: CanvasEdge) {
    return e.id === activeEdge ? 2 : lit && (e.from === lit || e.to === lit) ? 1 : 0;
  }

  const labelled = ordered.filter((e) => e.label && rank(e) > 0);

  return (
    <div className="canvas" ref={frame} onPointerDown={down} onPointerMove={move} onPointerUp={up} onPointerCancel={() => (drag.current = null)} onScroll={(e) => e.currentTarget.scrollTo(0, 0)}>
      <svg className="canvas-svg" role="group" aria-label="Architecture diagram">
        <defs>
          {["quiet", "lit", "active"].map((k) => (
            <marker key={k} id={`arrow-${k}`} className={`arrow ${k}`} viewBox="0 0 8 8" refX="7" refY="4" markerWidth="7" markerHeight="7" markerUnits="userSpaceOnUse" orient="auto">
              <path d="M0,0.6 L7.4,4 L0,7.4 Z" />
            </marker>
          ))}
        </defs>
        <g transform={`translate(${camera.x},${camera.y}) scale(${camera.zoom})`}>
          {lanes?.map((l) => (
            <g key={l.name}>
              <rect className="lane" x={0} y={l.y} width={placed.width} height={l.height} rx={10} />
              <text className="lane-name" x={16} y={l.y + 22}>{l.name}</text>
            </g>
          ))}
          {ordered.map((e) => {
            const line = placed.lines.get(e.id);
            if (!line?.points.length) return null;
            const active = e.id === activeEdge;
            const isLit = active || (!!lit && (e.from === lit || e.to === lit));
            const dim = !isLit && (!!lit || (inFlow && !passed?.has(e.id)));
            const state = active ? "active" : isLit ? "lit" : "quiet";
            const d = pathOf(line.points);
            const width = 1.1 + Math.min(2.6, Math.log10(Math.max(1, e.count)) * 0.8);
            return (
              <g key={e.id} className={`edge ${state} ${e.certainty} ${dim ? "dim" : ""}`}>
                {e.label && <path d={d} className="touch"><title>{e.label}</title></path>}
                <path d={d} strokeWidth={active ? 2.6 : width} markerEnd={`url(#arrow-${state})`} />
                {(active || (isLit && !inFlow)) && <path d={d} className="current" strokeWidth={active ? 3 : 2} />}
                {active && (
                  <circle className="pulse" r={6}>
                    <animateMotion dur="1.5s" repeatCount="indefinite" path={d} calcMode="spline" keyTimes="0;1" keySplines="0.4 0 0.2 1" />
                  </circle>
                )}
              </g>
            );
          })}
          {nodes.map((n) => {
            const box = placed.boxes.get(n.id);
            if (!box) return null;
            const dim = lit ? lit !== n.id && !near.has(n.id) : false;
            const classes = ["node", tone(n.kind), n.outside && "outside", selected === n.id && "selected", activeNode === n.id && "active", dim && "dim", n.missing && "missing", n.mark];
            const key = (e: KeyboardEvent) => {
              if (e.key !== "Enter" && e.key !== " ") return;
              e.preventDefault();
              if (selected === n.id && n.canOpen) onOpen(n.id);
              else onSelect(n.id);
            };
            return (
              <foreignObject key={n.id} x={box.x} y={box.y} width={box.width} height={box.height} className="node-frame">
                <div
                  data-node
                  className={classes.filter(Boolean).join(" ")}
                  role="button"
                  tabIndex={0}
                  aria-pressed={selected === n.id}
                  aria-label={`${n.name}, ${KIND_LABEL[n.kind]}`}
                  title={n.name}
                  onClick={() => {
                    if (panned.current) return;
                    clicked.current = selected !== n.id;
                    lastClick.current = { id: n.canOpen ? n.id : null, at: performance.now() };
                    onSelect(n.id);
                  }}
                  onFocus={(e) => e.currentTarget.matches(":focus-visible") && bringIntoView(n.id, 0)}
                  onKeyDown={key}
                  onPointerEnter={() => setHovered(n.id)}
                  onPointerLeave={() => setHovered(null)}
                >
                  <span className="node-name">{n.name}</span>
                  <span className="node-caption">{n.caption}</span>
                  {n.mark && <span className="node-mark">{n.mark}</span>}
                </div>
              </foreignObject>
            );
          })}
          {labelled.length <= MAX_LABELS && labelled.map((e) => {
            const points = placed.lines.get(e.id)?.points ?? [];
            const at = labelPoint(points);
            return at && <text key={e.id} className="edge-label" x={at.x} y={at.y - 5} textAnchor="middle">{e.label}</text>;
          })}
        </g>
      </svg>
      <div className="zoom" onPointerDown={(e) => e.stopPropagation()} onPointerUp={(e) => e.stopPropagation()}>
        <button onClick={() => zoomBy(1.25)} aria-label="Zoom in">+</button>
        <button onClick={() => zoomBy(0.8)} aria-label="Zoom out">−</button>
        <button onClick={fit}>Fit</button>
      </div>
      {children}
    </div>
  );
}
