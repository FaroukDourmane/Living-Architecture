import { useEffect, useState } from "react";
import { api } from "./api";
import type { Child, Knowledge } from "./types";
import { count, RECORD_LABEL, tone } from "./words";

interface Props {
  name: string;
  version: number;
  knowledge: Knowledge | null;
  selected: string | null;
  onGo: (id: string) => void;
  onFlow: (id: string) => void;
  onRecord: (id: string) => void;
  /** `null` while a record is being written. */
  onWrite: (() => void) | null;
}

export function Explorer({ name, version, knowledge, selected, onGo, onFlow, onRecord, onWrite }: Props) {
  return (
    <div className="explorer">
      <section>
        <h3>Flows</h3>
        {knowledge?.flows.map((f) => <button key={f.id} className="row" onClick={() => onFlow(f.id)}>{f.title}<span>{f.steps.length} steps</span></button>)}
        {knowledge && !knowledge.flows.length && <p className="quiet">No flow is documented for this project. Select a function and choose “Follow the calls”.</p>}
      </section>
      <section>
        <h3>Structure</h3>
        <button className={`row ${selected === "project" ? "on" : ""}`} onClick={() => onGo("project")}><i className="dot tone-app" />{name}</button>
        <Branch id="project" version={version} depth={1} selected={selected} onGo={onGo} />
      </section>
      <section>
        <h3>Decisions and rules</h3>
        {knowledge?.records.map((r) => (
          <button key={r.id} className="row stacked" onClick={() => onRecord(r.id)}>{r.title}<span>{RECORD_LABEL[r.kind]}, {count(r.affects.length, "component")}</span></button>
        ))}
        {knowledge && !knowledge.records.length && <p className="quiet">Nothing is recorded for this project yet.</p>}
        <button className="write" disabled={!onWrite} onClick={() => onWrite?.()}>Write a record</button>
      </section>
    </div>
  );
}

interface BranchProps { id: string; version: number; depth: number; selected: string | null; onGo: (id: string) => void }

/** Children are asked for when a branch is opened: the whole tree has tens of thousands. */
function Branch({ id, version, depth, selected, onGo }: BranchProps) {
  const [children, setChildren] = useState<Child[]>([]);
  const [open, setOpen] = useState<ReadonlySet<string>>(new Set());
  useEffect(() => {
    let current = true;
    // The branch may have just been deleted; its parent then drops it on the same refresh.
    api.children(id).then((c) => current && setChildren(c)).catch(() => current && setChildren([]));
    return () => void (current = false);
  }, [id, version]);
  const toggle = (child: string) => setOpen((o) => new Set(o.has(child) ? [...o].filter((x) => x !== child) : [...o, child]));
  return (
    <ul className="branch">
      {children.map((c) => (
        <li key={c.id}>
          <div className={`tree-row ${selected === c.id ? "on" : ""}`} style={{ paddingLeft: depth * 12 }}>
            {c.has_children ? (
              <button className="twist" aria-expanded={open.has(c.id)} aria-label={`${open.has(c.id) ? "Close" : "Open"} ${c.name}`} onClick={() => toggle(c.id)}>{open.has(c.id) ? "▾" : "▸"}</button>
            ) : <span className="twist" />}
            <button className="tree-name" onClick={() => onGo(c.id)}><i className={`dot ${tone(c.kind)}`} />{c.name}</button>
          </div>
          {open.has(c.id) && <Branch id={c.id} version={version} depth={depth + 1} selected={selected} onGo={onGo} />}
        </li>
      ))}
    </ul>
  );
}
