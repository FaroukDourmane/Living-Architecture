import { useCallback, useEffect, useState } from "react";
import { api } from "./api";
import { flowDiagram, mapDiagram, sceneKey, traceDiagram, type Diagram, type Scene } from "./diagram";
import type { Player } from "./FlowBar";
import type { DocumentedFlow, Impact, Knowledge, TraceStep, View } from "./types";

export const HOME: Scene = { kind: "map", focus: "project", keep: null };
const STEP_MS = 3800;
const START: Player = { step: 0, playing: false };

interface Drawn { diagram: Diagram; view: View | null; trace: TraceStep[] }

async function draw(scene: Scene, flow: DocumentedFlow | undefined): Promise<Drawn> {
  const key = sceneKey(scene);
  if (scene.kind === "flow") {
    if (!flow) throw new Error("This flow is no longer documented.");
    return { diagram: flowDiagram(flow, key), view: null, trace: [] };
  }
  if (scene.kind === "trace") {
    const trace = await api.trace(scene.root);
    return { diagram: await traceDiagram(scene.root, trace, key), view: null, trace };
  }
  const view = await api.view(scene.focus, scene.keep);
  return { diagram: await mapDiagram(view, key), view, trace: [] };
}

/** What is on the canvas, drawn again when it or the code changes, and the step being played. */
export function useScene(knowledge: Knowledge | null, version: number, fail: (e: unknown) => void) {
  const [scene, setScene] = useState<Scene>(HOME);
  const [drawn, setDrawn] = useState<Drawn | null>(null);
  const [wanted, setPlayer] = useState<Player>(START);
  const flow = scene.kind === "flow" ? knowledge?.flows.find((f) => f.id === scene.id) : undefined;

  useEffect(() => {
    let current = true;
    draw(scene, flow).then((d) => current && setDrawn(d)).catch((e) => {
      if (!current) return;
      fail(e);
      // The place being shown may have been deleted.
      if (scene.kind !== "map" || scene.focus !== "project") setScene(HOME);
    });
    return () => void (current = false);
  }, [scene, version, flow, fail]);

  const ready = drawn?.diagram.key === sceneKey(scene);
  const trace = ready && drawn ? drawn.trace : [];
  const total = scene.kind === "flow" ? (flow?.steps.length ?? 0) : trace.length;
  // The flow may have become shorter since the step was chosen.
  const player = { ...wanted, step: Math.min(wanted.step, Math.max(0, total - 1)) };

  const { playing, step } = player;
  useEffect(() => {
    if (!playing || !total) return;
    if (step >= total - 1) {
      setPlayer({ step, playing: false });
      return;
    }
    const timer = setTimeout(() => setPlayer({ step: step + 1, playing: true }), STEP_MS);
    return () => clearTimeout(timer);
  }, [playing, step, total]);

  const show = useCallback((next: Scene) => { setScene(next); setPlayer(START); }, []);
  return { scene, show, flow, trace, player, setPlayer, ready, diagram: drawn?.diagram ?? null, view: drawn?.view ?? null };
}

/** What a change to one component, or the uncommitted changes, would reach. */
export function useImpact(changes: number, version: number, fail: (e: unknown) => void) {
  const [impact, setImpact] = useState<Impact | null>(null);
  const [impactOf, setImpactOf] = useState<string | null>(null);
  useEffect(() => {
    if (!impactOf && !changes) {
      setImpact(null);
      return;
    }
    let current = true;
    api.impact(impactOf).then((i) => current && setImpact(i)).catch((e) => {
      if (!current) return;
      setImpact(null);
      // The component asked about is gone; go back to the uncommitted changes.
      if (impactOf) setImpactOf(null);
      else fail(e);
    });
    return () => void (current = false);
  }, [version, impactOf, changes, fail]);
  return { impact, impactOf, setImpactOf };
}
