import { useState } from "react";
import { canConfirm, usedIn } from "./records";
import type { DocumentedFlow, KnowledgeRecord } from "./types";
import { RECORD_LABEL, shortId } from "./words";

/** What can be done with a record, wherever its card is shown. */
export interface RecordTools {
  /** Another project is being opened; nothing can be changed meanwhile. */
  locked: boolean;
  flows: DocumentedFlow[];
  onEdit: (record: KnowledgeRecord) => void;
  onConfirm: (record: KnowledgeRecord) => Promise<void>;
  onDelete: (record: KnowledgeRecord) => Promise<void>;
}

interface Props {
  record: KnowledgeRecord;
  tools: RecordTools;
  onGo: (id: string) => void;
  onOpen: (path: string, line: number | null) => void;
}

export function RecordCard({ record, tools, onGo, onOpen }: Props) {
  const outdated = record.sources.some((s) => s.line === null);
  return (
    <article className="record">
      <p className="kind">
        {RECORD_LABEL[record.kind]}
        <span className={`status ${record.status}`}>{record.status === "confirmed" ? "Confirmed" : "Suggested, not confirmed"}</span>
        {outdated && <span className="status stale">Source changed</span>}
      </p>
      <h3>{record.title}</h3>
      <p className="prose">{record.statement}</p>
      {record.reason && <p className="prose"><strong>Why: </strong>{record.reason}</p>}
      {record.alternatives.length > 0 && <p><strong>Also considered: </strong>{record.alternatives.join("; ")}</p>}
      {record.sources.map((s) => (
        <button key={`${s.file}:${s.quote}`} className="evidence" onClick={() => onOpen(s.file, s.line)}>
          <span className="mono">{s.file}{s.line ? `:${s.line}` : ""}</span>
          {s.line ? `“${s.quote}”` : "The quoted text is no longer in this file."}
        </button>
      ))}
      {!record.sources.length && <p className="quiet">No place in the project is quoted for this yet.</p>}
      <div className="chips">{record.affects.filter((a) => !record.broken_links.includes(a)).map((a) => <button key={a} onClick={() => onGo(a)}>{shortId(a)}</button>)}</div>
      {record.broken_links.length > 0 && <p className="warning">No longer in the code: {record.broken_links.map(shortId).join(", ")}</p>}
      <Actions record={record} tools={tools} />
    </article>
  );
}

function Actions({ record, tools }: { record: KnowledgeRecord; tools: RecordTools }) {
  const [asking, setAsking] = useState(false);
  const [working, setWorking] = useState(false);
  const busy = working || tools.locked;
  const run = (work: (record: KnowledgeRecord) => Promise<void>) => {
    setWorking(true);
    void work(record).finally(() => { setWorking(false); setAsking(false); });
  };
  if (asking) {
    const flows = usedIn(tools.flows, record.id);
    return (
      <div className="actions" role="alert">
        <p>Delete this record?{flows.length > 0 && ` It is shown in: ${flows.join("; ")}.`}</p>
        <button autoFocus disabled={busy} onClick={() => setAsking(false)}>Keep it</button>
        <button className="danger" disabled={busy} onClick={() => run(tools.onDelete)}>Delete</button>
      </div>
    );
  }
  return (
    <div className="actions">
      {canConfirm(record) && <button className="primary" disabled={busy} onClick={() => run(tools.onConfirm)}>Confirm</button>}
      <button disabled={busy} onClick={() => tools.onEdit(record)}>Edit</button>
      <button disabled={busy} onClick={() => setAsking(true)}>Delete</button>
    </div>
  );
}
