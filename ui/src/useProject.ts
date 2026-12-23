import { useCallback, useEffect, useState } from "react";
import { api, onRefreshed, onRefreshFailed } from "./api";
import type { Refresh } from "./BottomPanel";
import type { Knowledge, Status } from "./types";

const KEPT_REFRESHES = 30;

export interface Project {
  status: Status | null;
  knowledge: Knowledge | null;
  /** Goes up each time the code was read again. */
  version: number;
  refreshes: Refresh[];
  opening: boolean;
  problem: string | null;
  setProblem: (problem: string | null) => void;
  pick: () => Promise<void>;
  /** Asks the engine again, after a change made in this window. */
  reload: () => Promise<void>;
}

/** The open repository, kept up to date with the folder on disk. */
export function useProject(): Project {
  const [status, setStatus] = useState<Status | null>(null);
  const [knowledge, setKnowledge] = useState<Knowledge | null>(null);
  const [version, setVersion] = useState(0);
  const [refreshes, setRefreshes] = useState<Refresh[]>([]);
  const [opening, setOpening] = useState(true);
  const [problem, setProblem] = useState<string | null>(null);

  const reload = useCallback(async () => {
    const [nextStatus, nextKnowledge] = await Promise.all([api.status(), api.knowledge()]);
    setStatus(nextStatus);
    setKnowledge(nextKnowledge);
    setVersion((v) => v + 1);
  }, []);

  useEffect(() => {
    api.openLast().then((r) => (r ? reload() : undefined)).catch((e) => setProblem(String(e))).finally(() => setOpening(false));
  }, [reload]);

  useEffect(() => {
    const offDone = onRefreshed((report) => {
      setRefreshes((r) => [{ at: new Date(), report }, ...r].slice(0, KEPT_REFRESHES));
      reload().catch((e) => setProblem(String(e)));
    });
    const offFailed = onRefreshFailed(setProblem);
    return () => { offDone(); offFailed(); };
  }, [reload]);

  const pick = useCallback(async () => {
    // From the start: a record begun while choosing would be lost with the old project.
    setOpening(true);
    try {
      const path = await api.pickRepository();
      if (!path) return;
      await api.openRepository(path);
      setRefreshes([]);
      await reload();
    } catch (e) {
      setProblem(String(e));
    } finally {
      setOpening(false);
    }
  }, [reload]);

  return { status, knowledge, version, refreshes, opening, problem, setProblem, pick, reload };
}
