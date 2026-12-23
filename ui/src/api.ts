import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type {
  Child, Commit, Impact, Inspection, Knowledge, KnowledgeRecord, Report, SearchHit, SourceExcerpt, Status, TraceStep, View,
} from "./types";

export const api = {
  openLast: () => invoke<Report | null>("open_last"),
  openRepository: (path: string) => invoke<Report>("open_repository", { path }),
  pickRepository: () => invoke<string | null>("pick_repository"),
  status: () => invoke<Status>("status"),
  view: (id: string, keep: string | null) => invoke<View>("view", { id, keep }),
  children: (id: string) => invoke<Child[]>("children", { id }),
  inspect: (id: string) => invoke<Inspection>("inspect", { id }),
  search: (query: string) => invoke<SearchHit[]>("search", { query }),
  knowledge: () => invoke<Knowledge>("knowledge"),
  trace: (id: string) => invoke<TraceStep[]>("trace", { id }),
  impact: (id: string | null) => invoke<Impact>("impact", { id }),
  history: (id: string) => invoke<Commit[]>("history", { id }),
  recentCommits: () => invoke<Commit[]>("recent_commits"),
  source: (path: string, line: number | null, endLine: number | null) =>
    invoke<SourceExcerpt>("source", { path, line, endLine }),
  saveRecord: (record: KnowledgeRecord, before: KnowledgeRecord | null) => invoke<string>("save_record", { record, before }),
  deleteRecord: (before: KnowledgeRecord) => invoke<void>("delete_record", { before }),
  findQuote: (file: string, quote: string) => invoke<number | null>("find_quote", { file, quote }),
  findFiles: (query: string) => invoke<string[]>("find_files", { query }),
  openInEditor: (path: string, line: number | null) => invoke<void>("open_in_editor", { path, line }),
};

export function onRefreshed(handle: (report: Report) => void): () => void {
  const stop = listen<Report>("refreshed", (e) => handle(e.payload));
  return () => void stop.then((off) => off());
}

export function onRefreshFailed(handle: (message: string) => void): () => void {
  const stop = listen<string>("refresh-failed", (e) => handle(e.payload));
  return () => void stop.then((off) => off());
}
