import assert from "node:assert/strict";
import { test } from "node:test";
import { blank, canConfirm, editing, isChanged, isTooShort, recordOf, usedIn } from "../src/records.ts";
import type { DocumentedFlow, KnowledgeRecord } from "../src/types.ts";

const record: KnowledgeRecord = {
  id: "once", kind: "policy", status: "suggested", title: "Once", statement: "s", reason: null, alternatives: ["a", "b"],
  affects: ["file:a.ts"], sources: [{ file: "a.md", quote: "only once", line: 4 }], broken_links: ["file:a.ts"],
};

test("opening a record and saving it unchanged gives the same record, without what is worked out", () => {
  const form = editing(record);
  assert.deepEqual(recordOf(form), { ...record, sources: [{ file: "a.md", quote: "only once", line: null }], broken_links: [] });
  assert.equal(isChanged(form.draft, editing(record).draft), false);
  assert.equal(isChanged({ ...form.draft, title: "Twice" }, form.draft), true);
});

test("a new record has no id and drops what was left empty", () => {
  const form = blank(["file:a.ts"], { file: "", quote: " " });
  const made = recordOf({ ...form, draft: { ...form.draft, reason: " ", alternatives: " x \n\n" } });
  assert.deepEqual([made.id, made.status, made.reason, made.alternatives, made.sources], ["", "suggested", null, ["x"], []]);
});

test("only a suggestion whose quotes are all found can be confirmed at once", () => {
  assert.equal(canConfirm(record), true);
  assert.equal(canConfirm({ ...record, status: "confirmed" }), false);
  assert.equal(canConfirm({ ...record, sources: [] }), false);
  assert.equal(canConfirm({ ...record, sources: [{ file: "a.md", quote: "gone", line: null }] }), false);
});

test("deleting names the flow steps that show the record", () => {
  const step = (records: string[]) => ({ title: "", detail: "", node: "", tables: [], records, on_failure: null, exists: true, reached: null });
  const flow: DocumentedFlow = { id: "f", title: "Order", summary: "", steps: [step([]), step(["once"])] };
  assert.deepEqual(usedIn([flow], "once"), ["Order, step 2"]);
});

test("spaces do not make a quote long enough", () => {
  assert.equal(isTooShort("  a   b  "), true);
  assert.equal(isTooShort("never twice"), false);
});
