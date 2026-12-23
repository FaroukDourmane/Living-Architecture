import { useEffect, useId, useState, type FormEvent, type MouseEvent } from "react";
import { api } from "./api";
import { Finder } from "./Finder";
import { isChanged, isTooShort, MIN_QUOTE, recordOf, type Draft, type Editing } from "./records";
import type { RecordKind, SearchHit } from "./types";
import { KIND_LABEL, RECORD_LABEL, shortId, tone } from "./words";

interface Props {
  start: Editing;
  /** The component selected on the map, offered as one the record is about. */
  selected: string | null;
  onSaved: (id: string) => void;
  /** The file may hold something newer than the window shows. */
  onRefused: () => void;
  onClose: () => void;
}

/** What was pressed disappears, so the keyboard stays with the group it was in. */
const focusGroup = (e: MouseEvent<HTMLButtonElement>) => e.currentTarget.closest("fieldset")?.focus();

type Change = (part: Partial<Draft>) => void;

export function RecordForm({ start, selected, onSaved, onRefused, onClose }: Props) {
  const [draft, setDraft] = useState(start.draft);
  const [problem, setProblem] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const change: Change = (part) => { setDraft((d) => ({ ...d, ...part })); setProblem(null); };
  const save = async (e: FormEvent) => {
    e.preventDefault();
    setSaving(true);
    try {
      onSaved(await api.saveRecord(recordOf({ ...start, draft }), start.before));
    } catch (error) {
      setProblem(String(error));
      setSaving(false);
      onRefused();
    }
  };
  return (
    <form className="record-form" onSubmit={save}>
      <h2>{start.before ? "Edit record" : "New record"}</h2>
      <Texts draft={draft} change={change} />
      <Affects affects={draft.affects} selected={selected} change={change} />
      <Sources sources={draft.sources} change={change} />
      <StatusChoice status={draft.status} change={change} />
      <Buttons problem={problem} saving={saving} changed={isChanged(draft, start.draft)} onClose={onClose} />
    </form>
  );
}

function Texts({ draft, change }: { draft: Draft; change: Change }) {
  return (
    <>
      <label>Kind
        <select value={draft.kind} onChange={(e) => change({ kind: e.target.value as RecordKind })}>
          {Object.entries(RECORD_LABEL).map(([kind, label]) => <option key={kind} value={kind}>{label}</option>)}
        </select>
      </label>
      <label>Title<input value={draft.title} autoFocus onChange={(e) => change({ title: e.target.value })} /></label>
      <label>What it says<textarea rows={3} value={draft.statement} onChange={(e) => change({ statement: e.target.value })} /></label>
      <label>Why (optional)<textarea rows={2} value={draft.reason} onChange={(e) => change({ reason: e.target.value })} /></label>
      <label>Also considered (optional, one per line)<textarea rows={2} value={draft.alternatives} onChange={(e) => change({ alternatives: e.target.value })} /></label>
    </>
  );
}

const findComponents = (query: string) => api.search(query).then((hits) => hits.filter((h) => h.what === "node"));
const showHit = (h: SearchHit) => <>{h.kind && <i className={`dot ${tone(h.kind)}`} />}{h.name}<span>{h.kind && KIND_LABEL[h.kind]}</span></>;

function Affects({ affects, selected, change }: { affects: string[]; selected: string | null; change: Change }) {
  const add = (id: string) => affects.includes(id) || change({ affects: [...affects, id] });
  return (
    <fieldset tabIndex={-1}>
      <legend>About these components</legend>
      <div className="chips">
        {affects.map((id) => <button type="button" key={id} title={id} aria-label={`Remove ${shortId(id)}`} onClick={(e) => { focusGroup(e); change({ affects: affects.filter((a) => a !== id) }); }}>{shortId(id)} ×</button>)}
      </div>
      {selected && !affects.includes(selected) && <button type="button" onClick={(e) => { focusGroup(e); add(selected); }}>Add {shortId(selected)}, selected on the map</button>}
      <Finder label="Add a component" placeholder="Search, or select one on the map" find={findComponents} keyOf={(h) => h.id} show={showHit} onPick={(h) => add(h.id)} />
    </fieldset>
  );
}

const findFiles = (query: string) => api.findFiles(query);

function Sources({ sources, change }: { sources: Draft["sources"]; change: Change }) {
  return (
    <fieldset tabIndex={-1}>
      <legend>Where the project says so</legend>
      {sources.map((s, i) => (
        <SourceField
          key={i} file={s.file} quote={s.quote}
          onQuote={(quote) => change({ sources: sources.map((o, at) => (at === i ? { ...o, quote } : o)) })}
          onRemove={() => change({ sources: sources.filter((_, at) => at !== i) })}
        />
      ))}
      <Finder label="Quote a file" placeholder="Search a file by name" find={findFiles} keyOf={(f) => f} show={(f) => <span className="mono">{f}</span>} onPick={(file) => change({ sources: [...sources, { file, quote: "" }] })} />
    </fieldset>
  );
}

const CHECK_MS = 300;

function SourceField({ file, quote, onQuote, onRemove }: { file: string; quote: string; onQuote: (quote: string) => void; onRemove: () => void }) {
  const id = useId();
  const [result, setResult] = useState<{ found: boolean; text: string } | null>(null);
  useEffect(() => {
    setResult(null);
    if (!quote.trim()) return;
    if (isTooShort(quote)) {
      setResult({ found: false, text: `Quote at least ${MIN_QUOTE} characters.` });
      return;
    }
    let current = true;
    const timer = setTimeout(() => {
      api.findQuote(file, quote)
        .then((line) => current && setResult(line ? { found: true, text: `Found at line ${line}.` } : { found: false, text: "This text is not in the file. Copy it word for word." }))
        .catch((e) => current && setResult({ found: false, text: String(e) }));
    }, CHECK_MS);
    return () => { current = false; clearTimeout(timer); };
  }, [file, quote]);
  return (
    <div className="source">
      <div className="source-head"><label htmlFor={id} className="mono">{file}</label><button type="button" onClick={(e) => { focusGroup(e); onRemove(); }}>Remove</button></div>
      <textarea id={id} rows={3} value={quote} placeholder="Paste the words that say it" onChange={(e) => onQuote(e.target.value)} />
      {result && <p className={result.found ? "added" : "warning"} role="status">{result.text}</p>}
    </div>
  );
}

function StatusChoice({ status, change }: { status: Draft["status"]; change: Change }) {
  return (
    <fieldset>
      <legend>Status</legend>
      <label className="choice"><input type="radio" name="status" checked={status === "suggested"} onChange={() => change({ status: "suggested" })} />Suggested: still to be checked</label>
      <label className="choice"><input type="radio" name="status" checked={status === "confirmed"} onChange={() => change({ status: "confirmed" })} />Confirmed: true, and quoted above</label>
    </fieldset>
  );
}

function Buttons({ problem, saving, changed, onClose }: { problem: string | null; saving: boolean; changed: boolean; onClose: () => void }) {
  const [asking, setAsking] = useState(false);
  if (asking) {
    return <div className="actions" role="alert"><p>Discard what you wrote?</p><button type="button" autoFocus onClick={() => setAsking(false)}>Keep writing</button><button type="button" className="danger" onClick={onClose}>Discard</button></div>;
  }
  return (
    <div className="actions">
      {problem && <p className="warning" role="alert">{problem}</p>}
      <button className="primary" disabled={saving}>{saving ? "Saving…" : "Save"}</button>
      <button type="button" disabled={saving} onClick={() => (changed ? setAsking(true) : onClose())}>Cancel</button>
    </div>
  );
}
