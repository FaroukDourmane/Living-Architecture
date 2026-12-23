import { useEffect, useState } from "react";
import { api } from "./api";
import { CommitList } from "./Inspector";
import type { Commit, Impact, Report, Status } from "./types";
import { count, KIND_LABEL, plain, shortId } from "./words";

export interface Refresh { at: Date; report: Report }

interface Props {
  status: Status;
  version: number;
  refreshes: Refresh[];
  impact: Impact | null;
  impactOf: string | null;
  onGo: (id: string) => void;
}

type Tab = "changes" | "architecture" | "commits" | "coverage";
/** Rounded down, so that 100% means every one. */
const percent = (part: number, whole: number) => (whole ? `${Math.floor((part / whole) * 1000) / 10}%` : "none");

export function BottomPanel({ status, version, refreshes, impact, impactOf, onGo }: Props) {
  const [tab, setTab] = useState<Tab>("changes");
  // Asking for the reach of a change is a question for this tab.
  useEffect(() => { if (impactOf) setTab("changes"); }, [impactOf]);
  const tabs: [Tab, string][] = [
    ["changes", impactOf ? `If ${shortId(impactOf)} changes` : `Working changes (${status.changes.length})`],
    ["architecture", "Architecture changes"],
    ["commits", "Commits"],
    ["coverage", "Analysis coverage"],
  ];
  return (
    <div className="bottom">
      <div className="tabs" role="tablist">{tabs.map(([k, l]) => <button key={k} role="tab" aria-selected={tab === k} onClick={() => setTab(k)}>{l}</button>)}</div>
      <div className="tab-body" role="tabpanel">
        {tab === "changes" && <Reach impact={impact} status={status} what={impactOf} onGo={onGo} />}
        {tab === "architecture" && <Architecture refreshes={refreshes} onGo={onGo} />}
        {tab === "commits" && <Commits version={version} />}
        {tab === "coverage" && <Coverage status={status} />}
      </div>
    </div>
  );
}

function Reach({ impact, status, what, onGo }: { impact: Impact | null; status: Status; what: string | null; onGo: (id: string) => void }) {
  if (!what && !status.changes.length) return <p className="quiet">The working tree has no changes. Edit a file and what it affects lights up on the map.</p>;
  if (!impact) return <p className="quiet">Working out what this reaches…</p>;
  return (
    <div className="columns">
      <section>
        <h3>{what ? "Changed" : count(impact.changed.length, "changed component")}</h3>
        {impact.changed.map((id) => <button key={id} className="row" onClick={() => onGo(id)}>{shortId(id)}</button>)}
        {impact.outside_graph.map((p) => <p key={p} className="quiet mono">{p}</p>)}
      </section>
      <section className="wide">
        <h3>{count(impact.affected_total, "place")} can be affected</h3>
        {impact.affected.map((a) => (
          <button key={a.id} className="row" onClick={() => onGo(a.id)}>
            {a.id.startsWith("sym:") ? shortId(a.id) : a.name}
            <span>{KIND_LABEL[a.kind]}, {a.depth === 1 ? "uses it directly" : `${a.depth} steps away`}{a.certainty === "inferred" ? ", inferred" : ""}</span>
          </button>
        ))}
        {impact.affected_total > impact.affected.length && <p className="quiet">{plain(impact.affected_total - impact.affected.length)} more are not listed.</p>}
      </section>
      <section>
        <h3>Tables it touches</h3>
        {impact.tables.map((t) => <button key={t} className="row" onClick={() => onGo(t)}>{shortId(t)}</button>)}
        {!impact.tables.length && <p className="quiet">None found.</p>}
      </section>
      <section>
        <h3>Rules to keep</h3>
        {impact.records.map((r) => <p key={r.id}>{r.title}</p>)}
        {!impact.records.length && <p className="quiet">None recorded.</p>}
      </section>
    </div>
  );
}

function Architecture({ refreshes, onGo }: { refreshes: Refresh[]; onGo: (id: string) => void }) {
  const seen = refreshes.filter(({ report: { architecture: a } }) => a.added_nodes.length + a.removed_nodes.length + a.added_edges.length + a.removed_edges.length > 0);
  if (!seen.length) return <p className="quiet">The architecture has not changed since you opened the project.</p>;
  return (
    <>
      {seen.map(({ at, report: { architecture: a } }) => (
        <section key={at.getTime()} className="diff">
          <h3>{at.toLocaleTimeString("en")}</h3>
          {a.added_nodes.map((id) => <button key={id} className="row added" onClick={() => onGo(id)}>+ {shortId(id)}</button>)}
          {a.removed_nodes.map((id) => <p key={id} className="removed">− {shortId(id)}</p>)}
          {a.added_edges.map(([f, t]) => <p key={`${f}>${t}`} className="added">+ {shortId(f)} to {shortId(t)}</p>)}
          {a.removed_edges.map(([f, t]) => <p key={`${f}>${t}`} className="removed">− {shortId(f)} to {shortId(t)}</p>)}
          {a.not_listed > 0 && <p className="quiet">{plain(a.not_listed)} more are not listed.</p>}
        </section>
      ))}
    </>
  );
}

function Commits({ version }: { version: number }) {
  const [commits, setCommits] = useState<Commit[]>([]);
  const [problem, setProblem] = useState<string | null>(null);
  useEffect(() => {
    let current = true;
    api.recentCommits()
      .then((c) => { if (current) { setCommits(c); setProblem(null); } })
      .catch((e) => current && setProblem(String(e)));
    return () => void (current = false);
  }, [version]);
  return problem ? <p className="warning">{problem}</p> : <CommitList commits={commits} />;
}

function Coverage({ status: { stats: s, ...status } }: { status: Status }) {
  const rows: [string, string, string][] = [
    ["Source files read", plain(s.files), s.files_with_syntax_errors ? `${count(s.files_with_syntax_errors, "file")} had syntax the parser could not fully read` : "all parsed without errors"],
    ["API routes read", plain(s.endpoints), s.routes_unread ? `${count(s.routes_unread, "route")} left out: the path is not written where the route is declared` : "every path was written out"],
    ["Imports followed", percent(s.imports - s.missing_imports - s.asset_imports, s.imports - s.asset_imports), `${count(s.missing_imports, "import")} led to no known file`],
    ["Calls resolved to their exact target", percent(s.calls_resolved, s.calls), "the rest go to outside packages, built-in methods or values whose type is not written down"],
    ["Requests matched to an API route", percent(s.http_calls_matched, s.http_calls), s.http_calls_ambiguous ? `${s.http_calls_ambiguous} fit several routes and were left out` : "none was ambiguous"],
    ["Messages matched to a handler", percent(s.messages_matched, s.messages_sent), "matched by name"],
    ["Inferred connections", `${plain(status.inferred_edges)} of ${plain(status.edges)}`, "drawn as dashed lines"],
  ];
  return (
    <>
      <table className="coverage"><tbody>{rows.map(([a, b, c]) => <tr key={a}><th scope="row">{a}</th><td>{b}</td><td className="quiet">{c}</td></tr>)}</tbody></table>
      {status.knowledge_problems.map((p) => <p key={p} className="warning">{p}</p>)}
      {s.missing_import_samples.length > 0 && <details><summary>Imports that led nowhere</summary>{s.missing_import_samples.map((m) => <p key={m} className="mono">{m}</p>)}</details>}
    </>
  );
}
