import { useEffect, useState, type ReactNode } from "react";
import { api } from "./api";
import type { Commit, Inspection, KnowledgeRecord, Neighbour, SourceExcerpt } from "./types";
import { count, EDGE_LABEL, KIND_LABEL, RECORD_LABEL, RULE_LABEL, shortId, tone, when } from "./words";

interface Props {
  id: string;
  version: number;
  onGo: (id: string) => void;
  onFlow: (id: string) => void;
  onTrace: (id: string) => void;
  onImpact: (id: string) => void;
  onError: (message: string) => void;
}

type Tab = "about" | "links" | "rules" | "code" | "history";
const TABS: [Tab, string][] = [["about", "About"], ["links", "Links"], ["rules", "Rules"], ["code", "Code"], ["history", "History"]];
const TRACEABLE = ["function", "api_endpoint", "component", "job"];

export function Inspector({ id, version, onGo, onFlow, onTrace, onImpact, onError }: Props) {
  const [data, setData] = useState<Inspection | null>(null);
  const [gone, setGone] = useState(false);
  const [tab, setTab] = useState<Tab>("about");

  useEffect(() => {
    let current = true;
    api.inspect(id).then((d) => { if (current) { setData(d); setGone(false); } }).catch(() => current && setGone(true));
    return () => void (current = false);
  }, [id, version]);

  if (gone) return <div className="panel-empty"><h2>{shortId(id)}</h2><p>This component is not in the code any more.</p></div>;
  if (!data) return <div className="panel-empty">Loading…</div>;
  const { node } = data;
  const open = (path: string, line: number | null) => api.openInEditor(path, line).catch((e) => onError(String(e)));

  return (
    <div className="inspector">
      <header>
        <p className="kind"><i className={`dot ${tone(node.kind)}`} />{node.tech ?? KIND_LABEL[node.kind]}</p>
        <h2>{node.name}</h2>
        <nav className="trail" aria-label="Location">
          {data.breadcrumb.slice(0, -1).map(([crumb, name]) => <button key={crumb} onClick={() => onGo(crumb)}>{name}</button>)}
        </nav>
        <div className="actions">
          {TRACEABLE.includes(node.kind) && <button className="primary" onClick={() => onTrace(id)}>Follow the calls</button>}
          <button onClick={() => onImpact(id)}>What if this changes?</button>
        </div>
      </header>
      <div className="tabs" role="tablist">
        {TABS.map(([key, label]) => (
          <button key={key} role="tab" aria-selected={tab === key} onClick={() => setTab(key)}>
            {label}{key === "rules" && data.records.length > 0 && <b>{data.records.length}</b>}
          </button>
        ))}
      </div>
      <div className="tab-body" role="tabpanel">
        {tab === "about" && <About data={data} onGo={onGo} onFlow={onFlow} />}
        {tab === "links" && (
          <>
            <Links title="Uses" list={data.outgoing} total={data.outgoing_total} empty="This uses nothing outside itself that the analysis can see." onGo={onGo} onOpen={open} />
            <Links title="Used by" list={data.incoming} total={data.incoming_total} empty="Nothing the analysis can see uses this." onGo={onGo} onOpen={open} />
          </>
        )}
        {tab === "rules" && (data.records.length ? data.records.map((r) => <RecordCard key={r.id} record={r} onGo={onGo} onOpen={open} />) : <p className="quiet">No decision or rule is recorded for this component yet.</p>)}
        {tab === "code" && <Code key={id} data={data} onOpen={open} />}
        {tab === "history" && <History id={id} version={version} />}
      </div>
    </div>
  );
}

function About({ data, onGo, onFlow }: { data: Inspection; onGo: (id: string) => void; onFlow: (id: string) => void }) {
  const { node } = data;
  return (
    <>
      {node.description ? (
        <Block title="In the code's own words"><p className="prose">{node.description}</p></Block>
      ) : (
        <p className="quiet">The code has no comment that describes this.</p>
      )}
      {node.path && <Block title="Location"><p className="mono">{node.path}{node.line ? `:${node.line}` : ""}</p></Block>}
      {data.flows.length > 0 && (
        <Block title="Part of these flows">
          {data.flows.map(([flow, title]) => <button key={flow} className="row" onClick={() => onFlow(flow)}>{title}</button>)}
        </Block>
      )}
      {data.contents.length > 0 && (
        <Block title={`Contains ${count(data.contents_total, "item")}`}>
          {data.contents.map((c) => (
            <button key={c.id} className="row" onClick={() => onGo(c.id)}><i className={`dot ${tone(c.kind)}`} />{c.name}<span>{KIND_LABEL[c.kind]}</span></button>
          ))}
          {data.contents_total > data.contents.length && <p className="quiet">{data.contents_total - data.contents.length} more are not listed.</p>}
        </Block>
      )}
    </>
  );
}

function Links(props: { title: string; list: Neighbour[]; total: number; empty: string; onGo: (id: string) => void; onOpen: (path: string, line: number) => void }) {
  const { title, list, total, empty, onGo, onOpen } = props;
  return (
    <Block title={title}>
      {list.length === 0 && <p className="quiet">{empty}</p>}
      {list.map((n) => (
        <details key={n.id} className="link">
          <summary>
            <i className={`dot ${tone(n.kind)}`} />
            <span className="link-name">{n.id.startsWith("sym:") ? shortId(n.id) : n.name}</span>
            <span>{n.kinds.map((k) => EDGE_LABEL[k]).join(", ")}{n.count > 1 ? ` ×${n.count}` : ""}</span>
            {n.certainty === "inferred" && <em>inferred</em>}
          </summary>
          <button className="row" onClick={() => onGo(n.id)}>Show it on the map</button>
          {n.evidence.map((e) => (
            <button key={`${e.file}:${e.line}`} className="evidence" onClick={() => onOpen(e.file, e.line)}>
              <span className="mono">{e.file}:{e.line}</span>{RULE_LABEL[e.rule] ?? e.rule}
            </button>
          ))}
        </details>
      ))}
      {total > list.length && <p className="quiet">{total - list.length} more are not listed.</p>}
    </Block>
  );
}

export function RecordCard({ record, onGo, onOpen }: { record: KnowledgeRecord; onGo: (id: string) => void; onOpen: (path: string, line: number | null) => void }) {
  const outdated = record.sources.some((s) => s.line === null);
  return (
    <article className="record">
      <p className="kind">
        {RECORD_LABEL[record.kind]}
        <span className={`status ${record.status}`}>{record.status === "confirmed" ? "Confirmed" : "Suggested, not confirmed"}</span>
        {outdated && <span className="status stale">Source changed</span>}
      </p>
      <h3>{record.title}</h3>
      <p>{record.statement}</p>
      {record.reason && <p><strong>Why: </strong>{record.reason}</p>}
      {record.alternatives.length > 0 && <p><strong>Also considered: </strong>{record.alternatives.join("; ")}</p>}
      {record.sources.map((s) => (
        <button key={s.quote} className="evidence" onClick={() => onOpen(s.file, s.line)}>
          <span className="mono">{s.file}{s.line ? `:${s.line}` : ""}</span>
          {s.line ? `“${s.quote}”` : "The quoted text is no longer in this file."}
        </button>
      ))}
      <div className="chips">{record.affects.filter((a) => !record.broken_links.includes(a)).map((a) => <button key={a} onClick={() => onGo(a)}>{shortId(a)}</button>)}</div>
      {record.broken_links.length > 0 && <p className="warning">No longer in the code: {record.broken_links.map(shortId).join(", ")}</p>}
    </article>
  );
}

function Code({ data, onOpen }: { data: Inspection; onOpen: (path: string, line: number | null) => void }) {
  const { node } = data;
  const [excerpt, setExcerpt] = useState<SourceExcerpt | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const isFolder = node.id.startsWith("dir:") || node.id.startsWith("tables:");
  useEffect(() => {
    if (!node.path || isFolder) return;
    let current = true;
    api.source(node.path, node.line, node.end_line)
      .then((x) => { if (current) { setExcerpt(x); setProblem(null); } })
      .catch((e) => current && setProblem(String(e)));
    return () => void (current = false);
  }, [node, isFolder]);
  if (!node.path || isFolder) return <p className="quiet">Select a file or something inside one to read its code.</p>;
  if (problem) return <p className="warning">{problem}</p>;
  if (!excerpt) return <p className="quiet">Loading…</p>;
  const last = excerpt.first_line + excerpt.lines.length - 1;
  return (
    <>
      <div className="code-head"><span className="mono">{excerpt.path}</span><button onClick={() => onOpen(excerpt.path, node.line)}>Open in VS Code</button></div>
      <pre className="code"><ol start={excerpt.first_line}>{excerpt.lines.map((l, i) => <li key={i} value={excerpt.first_line + i}>{l || " "}</li>)}</ol></pre>
      <p className="quiet">Lines {excerpt.first_line} to {last} of {excerpt.total_lines}</p>
    </>
  );
}

function History({ id, version }: { id: string; version: number }) {
  const [commits, setCommits] = useState<Commit[] | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  useEffect(() => {
    let current = true;
    api.history(id)
      .then((c) => { if (current) { setCommits(c); setProblem(null); } })
      .catch((e) => current && setProblem(String(e)));
    return () => void (current = false);
  }, [id, version]);
  if (problem) return <p className="warning">{problem}</p>;
  if (!commits) return <p className="quiet">Loading…</p>;
  if (!commits.length) return <p className="quiet">No commit is linked to this component.</p>;
  return <CommitList commits={commits} />;
}

export function CommitList({ commits }: { commits: Commit[] }) {
  return (
    <ul className="commits">
      {commits.map((c) => <li key={c.hash}><span className="mono">{c.hash.slice(0, 8)}</span><p>{c.subject}</p><small>{c.author}, {when(c.date)}</small></li>)}
    </ul>
  );
}

function Block({ title, children }: { title: string; children: ReactNode }) {
  return <section className="block"><h3>{title}</h3>{children}</section>;
}
