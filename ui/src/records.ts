import type { DocumentedFlow, KnowledgeRecord, RecordKind } from "./types";

/** A record as it is typed: every text is there, and alternatives are one per line. */
export interface Draft {
  kind: RecordKind;
  status: KnowledgeRecord["status"];
  title: string;
  statement: string;
  reason: string;
  alternatives: string;
  affects: string[];
  sources: { file: string; quote: string }[];
}

/** `before` is the record as it was when editing began; a new record has none. */
export interface Editing { before: KnowledgeRecord | null; draft: Draft }

export function blank(affects: string[], source?: { file: string; quote: string }): Editing {
  const draft: Draft = { kind: "business_rule", status: "suggested", title: "", statement: "", reason: "", alternatives: "", affects, sources: source ? [source] : [] };
  return { before: null, draft };
}

export function editing(record: KnowledgeRecord): Editing {
  const { kind, status, title, statement, reason, alternatives, affects, sources } = record;
  const draft = { kind, status, title, statement, reason: reason ?? "", alternatives: alternatives.join("\n"), affects, sources: sources.map(({ file, quote }) => ({ file, quote })) };
  return { before: record, draft };
}

export function recordOf({ before, draft }: Editing): KnowledgeRecord {
  return {
    ...draft,
    id: before?.id ?? "",
    reason: draft.reason.trim() || null,
    alternatives: draft.alternatives.split("\n").map((a) => a.trim()).filter(Boolean),
    // A source that was added and left empty was not meant.
    sources: draft.sources.filter((s) => s.file.trim() || s.quote.trim()).map((s) => ({ ...s, line: null })),
    broken_links: [],
  };
}

/** The engine refuses shorter quotes: they are found anywhere. */
export const MIN_QUOTE = 8;
export const isTooShort = (quote: string) => quote.trim().replace(/\s+/g, " ").length < MIN_QUOTE;

export const isChanged = (a: Draft, b: Draft) => JSON.stringify(a) !== JSON.stringify(b);

/** A suggestion can be confirmed as it stands when all its quotes are in the project. */
export const canConfirm = (r: KnowledgeRecord) => r.status === "suggested" && r.sources.length > 0 && r.sources.every((s) => s.line !== null);

/** Where flows refer to a record, for the question before deleting it. */
export function usedIn(flows: DocumentedFlow[], id: string): string[] {
  return flows.flatMap((f) => f.steps.flatMap((s, i) => (s.records.includes(id) ? [`${f.title}, step ${i + 1}`] : [])));
}
