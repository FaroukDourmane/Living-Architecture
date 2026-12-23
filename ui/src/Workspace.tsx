import { useCallback, useMemo, useState } from "react";
import { api } from "./api";
import { BottomPanel } from "./BottomPanel";
import { Canvas } from "./Canvas";
import { marked } from "./diagram";
import { Explorer } from "./Explorer";
import { FlowBar, TraceBar } from "./FlowBar";
import { Inspector } from "./Inspector";
import { RecordCard } from "./RecordCard";
import { RecordForm } from "./RecordForm";
import { blank } from "./records";
import { Search } from "./Search";
import type { SearchHit, Status, View } from "./types";
import type { Project } from "./useProject";
import { useRecords } from "./useRecords";
import { HOME, useImpact, useScene } from "./useScene";
import { plain } from "./words";

export function Workspace({ project, status }: { project: Project; status: Status }) {
  const { knowledge, version, setProblem } = project;
  const [selected, setSelected] = useState<string | null>(null);
  const [record, setRecord] = useState<string | null>(null);
  const fail = useCallback((e: unknown) => setProblem(e instanceof Error ? e.message : String(e)), [setProblem]);
  const { scene, show, flow, trace, player, setPlayer, ready, diagram, view } = useScene(knowledge, version, fail);
  const { impact, impactOf, setImpactOf } = useImpact(status.changes.length, version, fail);

  const { form, setForm, tools } = useRecords(project, fail);
  const saved = (id: string) => {
    setForm(null);
    setRecord(id);
    void project.reload().catch(fail);
  };

  const select = useCallback((id: string | null) => { setSelected(id); setRecord(null); }, []);
  const open = useCallback((id: string) => { show({ kind: "map", focus: id, keep: null }); select(id); }, [show, select]);
  /** Shows a component where it lives: its parent is opened with it inside. */
  const go = useCallback(async (id: string) => {
    if (id === "project") return open(id);
    try {
      const { node } = await api.inspect(id);
      show({ kind: "map", focus: node.parent ?? "project", keep: id });
      select(id);
    } catch (e) {
      fail(e);
    }
  }, [open, show, select, fail]);
  const showFlow = useCallback((id: string) => { show({ kind: "flow", id }); select(null); }, [show, select]);
  const openFile = (path: string, line: number | null) => void api.openInEditor(path, line).catch(fail);
  const close = () => show(HOME);

  const pickHit = (hit: SearchHit) => {
    if (hit.what === "node") void go(hit.id);
    else if (hit.what === "flow") showFlow(hit.id);
    else setRecord(hit.id);
  };
  const pickOnCanvas = (id: string | null) => {
    select(id);
    const at = id ? (flow?.steps.findIndex((s) => s.node === id) ?? -1) : -1;
    if (at >= 0 && flow?.steps[player.step]?.node !== id) setPlayer({ step: at, playing: false });
  };

  const nodes = useMemo(() => marked(diagram?.nodes ?? [], impact), [diagram, impact]);
  const inFlow = scene.kind !== "map";
  const prefix = scene.kind === "flow" ? "step" : "trace";
  const passed = useMemo(() => new Set(Array.from({ length: player.step + 1 }, (_, i) => `${prefix}-${i}`)), [prefix, player.step]);
  const activeNode = !inFlow || !ready ? null : ((flow ? flow.steps[player.step]?.node : trace[player.step]?.to) ?? null);
  const shownRecord = record ? knowledge?.records.find((r) => r.id === record) : undefined;
  const bar = { player, onPlayer: setPlayer, onClose: close, onSelect: select };

  return (
    <div className="app">
      <TopBar status={status} opening={project.opening} writing={!!form} onPick={project.pick} onHit={pickHit} />
      <aside className="left"><Explorer name={status.name} version={version} knowledge={knowledge} selected={selected} onGo={go} onFlow={showFlow} onRecord={setRecord} onWrite={form || project.opening ? null : () => setForm(blank(selected ? [selected] : []))} /></aside>
      <main>
        <div className="canvas-area">
          {diagram && (
            <Canvas
              nodes={nodes} edges={diagram.edges} placed={diagram.placed} lanes={diagram.lanes} fitKey={diagram.key}
              selected={selected} activeEdge={inFlow && ready ? `${prefix}-${player.step}` : undefined} activeNode={activeNode} passed={passed}
              onSelect={pickOnCanvas} onOpen={open}
            />
          )}
          {!inFlow && view && <Crumbs view={view} onOpen={open} />}
          <Legend view={inFlow ? null : view} described={scene.kind === "flow"} />
          {!inFlow && !selected && !record && <p className="hint">Click a component for its details. Double-click to go inside.</p>}
          {impactOf && <button className="impact-note" onClick={() => setImpactOf(null)}>Showing what a change would reach. Stop</button>}
          {!inFlow && diagram && !diagram.nodes.length && <p className="canvas-empty">Nothing inside this one connects to anything.</p>}
        </div>
        {flow && <FlowBar {...bar} flow={flow} records={knowledge?.records ?? []} onRecord={setRecord} />}
        {scene.kind === "trace" && <TraceBar {...bar} root={scene.root} steps={trace} onOpen={openFile} />}
        {!inFlow && <BottomPanel status={status} version={version} refreshes={project.refreshes} impact={impact} impactOf={impactOf} onGo={go} />}
      </main>
      {(form || shownRecord || selected) && (
        <aside className="right">
          {form ? <RecordForm start={form} selected={selected} onSaved={saved} onRefused={() => void project.reload().catch(fail)} onClose={() => setForm(null)} /> : shownRecord ? <RecordCard key={shownRecord.id} record={shownRecord} tools={tools} onGo={go} onOpen={openFile} /> : selected && (
            <Inspector
              key={selected} id={selected} version={version} onGo={go} onFlow={showFlow} onError={setProblem}
              tools={tools} onWrite={(source) => setForm(blank([selected], source))}
              onTrace={(root) => show({ kind: "trace", root })}
              onImpact={(id) => { setImpactOf(id); if (inFlow) void go(id); }}
            />
          )}
        </aside>
      )}
    </div>
  );
}

function TopBar({ status, opening, writing, onPick, onHit }: { status: Status; opening: boolean; writing: boolean; onPick: () => void; onHit: (hit: SearchHit) => void }) {
  return (
    <header className="top">
      <button className="project" disabled={opening || writing} onClick={onPick} title={writing ? "Save or cancel the record first" : `${status.root}. Open another repository`}>{status.name}</button>
      <span className="branch-name">{status.head.branch ?? "no branch"}<small className="mono">{status.head.commit?.hash.slice(0, 8)}</small></span>
      <Search onPick={onHit} />
      <span className="sum">{plain(status.nodes)} components, {plain(status.edges)} connections{opening && ", reading…"}</span>
    </header>
  );
}

function Crumbs({ view, onOpen }: { view: View; onOpen: (id: string) => void }) {
  return (
    <nav className="crumbs" aria-label="Where you are">
      {view.breadcrumb.map((c) => <button key={c.id} aria-current={c.id === view.focus ? "page" : undefined} onClick={() => onOpen(c.id)}>{c.name}</button>)}
    </nav>
  );
}

function Legend({ view, described }: { view: View | null; described: boolean }) {
  const hidden = view ? view.hidden_children + view.hidden_outside : 0;
  return (
    <div className="legend">
      <span className="line verified">Found in the code</span>
      <span className="line inferred">Inferred</span>
      {described && <span className="line none">Only in the description</span>}
      {hidden > 0 && <span>{plain(hidden)} smaller items are not drawn</span>}
    </div>
  );
}
