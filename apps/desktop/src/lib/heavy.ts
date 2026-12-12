/**
 * The long job that is running (narration now; assembly later), kept outside any screen so
 * leaving the stage and coming back still shows it. Only one runs at a time: the Rust core holds
 * a heavy-job lock and refuses a second one. Progress comes from the worker's `worker-progress`
 * events; the store only remembers the latest stage of the running job.
 */
import { useSyncExternalStore } from "react";
import { listen } from "@tauri-apps/api/event";
import type { WorkerProgress } from "@/lib/ipc";

export interface HeavyRun {
  /** Job folder the work is for. */
  job: string;
  /** What runs, e.g. "narration". */
  kind: string;
  /** Latest stage the worker reported as started, if any. */
  stage: string | null;
  /** `Date.now()` when it began, for the elapsed-time readout. */
  startedAt: number;
}

let current: HeavyRun | null = null;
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
      set({ ...current, stage: payload.stage });
    }
  }).catch(() => {
    listening = false; // not in the Tauri window (e.g. a browser preview): no progress events
  });
}

/** Run `work` as the job's long task; the store shows it until it settles either way. */
export async function runHeavy<T>(job: string, kind: string, work: () => Promise<T>): Promise<T> {
  ensureListening();
  set({ job, kind, stage: null, startedAt: Date.now() });
  try {
    return await work();
  } finally {
    set(null);
  }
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
