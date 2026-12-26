/**
 * The long job that is running (narration now; assembly later), kept outside any screen so
 * leaving the stage and coming back still shows it. Only one runs at a time: the Rust core holds
 * a heavy-job lock and refuses a second one. Progress comes from the worker's `worker-progress`
 * events; the store only remembers the latest stage of the running job.
 */
import { useSyncExternalStore } from "react";
import { listen } from "@tauri-apps/api/event";
import { workEnded } from "@/lib/attention";
import type { WorkerProgress } from "@/lib/ipc";

export interface HeavyRun {
  /** Job folder the work is for. */
  job: string;
  /** What runs, e.g. "narration". */
  kind: string;
  /** Latest stage the worker reported as started, if any. */
  stage: string | null;
  /** Within a stage that goes item by item (assembly's `fit`): which one, of how many. */
  index?: number;
  total?: number;
  /** `Date.now()` when it began, for the elapsed-time readout. */
  startedAt: number;
}

let current: HeavyRun | null = null;
/** Why a run failed, per job and kind, kept until its screen reads it (it may have been left). */
const failures = new Map<string, string>();
const failureKey = (job: string, kind: string) => `${kind}\u0000${job}`;
const listeners = new Set<() => void>();
let listening = false;

function set(next: HeavyRun | null) {
  current = next;
  listeners.forEach((l) => l());
}

function ensureListening() {
  if (listening) return;
  listening = true;
  void listen<WorkerProgress>("worker-progress", ({ payload }) => {
    if (current && payload.job === current.job && payload.state === "started") {
      set({ ...current, stage: payload.stage, index: payload.index, total: payload.total });
    }
  }).catch(() => {
    listening = false; // not in the Tauri window (e.g. a browser preview): no progress events
  });
}

/**
 * Run `work` as the job's long task; the store shows it until it settles either way. A failure
 * other than `ignore` (the cancel message) is also kept for `takeFailure`, so a screen opened
 * after the run ended can still say why.
 */
export async function runHeavy<T>(
  job: string,
  kind: string,
  work: () => Promise<T>,
  ignore?: string,
): Promise<T> {
  ensureListening();
  // A new run of the same work replaces its old failure; other jobs' failures stay until seen.
  failures.delete(failureKey(job, kind));
  const startedAt = Date.now();
  set({ job, kind, stage: null, startedAt });
  try {
    return await work();
  } catch (e) {
    if (String(e) !== ignore) failures.set(failureKey(job, kind), String(e));
    throw e;
  } finally {
    set(null);
    workEnded(startedAt);
  }
}

/** The failure message of the last `kind` run for `job`, once; null if it did not fail. */
export function takeFailure(job: string, kind: string): string | null {
  const key = failureKey(job, kind);
  const message = failures.get(key) ?? null;
  failures.delete(key);
  return message;
}

/** The running long job, or null. Re-renders when it starts, moves on or ends. */
export function useHeavyRun(): HeavyRun | null {
  return useSyncExternalStore(
    (onChange) => {
      listeners.add(onChange);
      return () => listeners.delete(onChange);
    },
    () => current,
  );
}
