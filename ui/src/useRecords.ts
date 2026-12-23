import { useMemo, useState } from "react";
import { api } from "./api";
import type { RecordTools } from "./RecordCard";
import { editing, type Editing } from "./records";
import type { Project } from "./useProject";

/** The record being written, and what can be done with the saved ones. */
export function useRecords(project: Project, fail: (e: unknown) => void) {
  const { knowledge, reload, opening } = project;
  const [form, setForm] = useState<Editing | null>(null);
  const tools: RecordTools = useMemo(() => ({
    locked: opening,
    flows: knowledge?.flows ?? [],
    onEdit: (record) => setForm(editing(record)),
    onConfirm: (record) => api.saveRecord({ ...record, status: "confirmed" }, record).catch(fail).then(reload).catch(fail),
    onDelete: (record) => api.deleteRecord(record).catch(fail).then(reload).catch(fail),
  }), [knowledge, reload, opening, fail]);
  return { form, setForm, tools };
}
