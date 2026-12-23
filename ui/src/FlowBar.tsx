import type { DocumentedFlow, KnowledgeRecord, TraceStep } from "./types";
import { EDGE_LABEL, RULE_LABEL, shortId } from "./words";

export interface Player { step: number; playing: boolean }

interface Shared {
  player: Player;
  onPlayer: (player: Player) => void;
  onClose: () => void;
  onSelect: (id: string) => void;
}

const REACHED = {
  verified: "The code connects the previous step to this one.",
  inferred: "The code suggests the link from the previous step, by a name or pattern.",
  none: "Only the written description links this step to the previous one. The analysis found no such link.",
};

export function FlowBar({ flow, records, onRecord, ...shared }: Shared & { flow: DocumentedFlow; records: KnowledgeRecord[]; onRecord: (id: string) => void }) {
  const { player, onSelect } = shared;
  const step = flow.steps[player.step];
  if (!step) return <Bar {...shared} title={flow.title} total={0} note="Written flow"><p className="quiet">No step is written for this flow yet.</p></Bar>;
  return (
    <Bar {...shared} title={flow.title} total={flow.steps.length} note="Written flow, checked against the code">
      <div className="step-main">
        <h3>{step.title}</h3>
        <p>{step.detail}</p>
        {!step.exists && <p className="warning">{shortId(step.node)} is no longer in the code.</p>}
        {player.step > 0 && <p className={`reach ${step.reached ?? "none"}`}>{REACHED[step.reached ?? "none"]}</p>}
      </div>
      <div className="step-side">
        {step.on_failure && <p><strong>If it fails: </strong>{step.on_failure}</p>}
        <div className="chips">
          {step.tables.map((t) => <button key={t} className="table-chip" onClick={() => onSelect(t)}>{shortId(t)}</button>)}
          {records.filter((r) => step.records.includes(r.id)).map((r) => <button key={r.id} onClick={() => onRecord(r.id)}>{r.title}</button>)}
        </div>
      </div>
    </Bar>
  );
}

export function TraceBar({ root, steps, onOpen, ...shared }: Shared & { root: string; steps: TraceStep[]; onOpen: (path: string, line: number) => void }) {
  const step = steps[shared.player.step];
  return (
    <Bar {...shared} title={`Calls from ${shortId(root)}`} total={steps.length} note="Read from the code, not from a running program">
      {step ? (
        <div className="step-main">
          <h3>{shortId(step.from)} {EDGE_LABEL[step.kind]} {shortId(step.to)}</h3>
          <button className="evidence" onClick={() => onOpen(step.evidence.file, step.evidence.line)}>
            <span className="mono">{step.evidence.file}:{step.evidence.line}</span>{RULE_LABEL[step.evidence.rule] ?? step.evidence.rule}{step.certainty === "inferred" ? ", inferred" : ""}
          </button>
        </div>
      ) : <p className="quiet">The analysis found no call that leaves this component.</p>}
    </Bar>
  );
}

function Bar({ title, note, total, player, onPlayer, onClose, children }: Shared & { title: string; note: string; total: number; children: React.ReactNode }) {
  const go = (step: number) => onPlayer({ step: Math.max(0, Math.min(total - 1, step)), playing: false });
  const last = player.step >= total - 1;
  return (
    <section className="flow-bar" aria-label={title}>
      <header>
        <div><h2>{title}</h2><p className="quiet">{note}</p></div>
        <div className="player">
          <button onClick={() => go(player.step - 1)} disabled={player.step === 0}>Back</button>
          <button className="primary" disabled={total < 2} onClick={() => onPlayer(player.playing ? { ...player, playing: false } : { step: last ? 0 : player.step, playing: true })}>
            {player.playing ? "Pause" : last && total > 1 ? "Replay" : "Play"}
          </button>
          <button onClick={() => go(player.step + 1)} disabled={last}>Next</button>
          <span className="step-count">{total ? player.step + 1 : 0} of {total}</span>
          <button onClick={onClose}>Close</button>
        </div>
      </header>
      <div className="step" aria-live="polite">{children}</div>
    </section>
  );
}
