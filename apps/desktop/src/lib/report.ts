/**
 * Sums of the token ledger for the Dashboard (TF-00204): per video, step and day. Pure
 * functions; the ledger comes from `usageReport` and which video is in which library from the shell.
 */
import type { DayPart } from "@/lib/ipc";

/** The steps that ask an AI, in the order of the work, with the colour each keeps in every chart.
 *  Voice and Video are made on this computer and use no tokens. */
export const STEPS = [
  { kind: "ideas", label: "Topic", color: "chart-1" },
  { kind: "writing", label: "Scenario", color: "chart-2" },
  { kind: "checking", label: "Review", color: "chart-3" },
  { kind: "drawing", label: "Clips and pictures", color: "chart-4" },
  { kind: "chat", label: "Chat", color: "chart-5" },
  { kind: "translation", label: "Translation", color: "chart-6" },
  { kind: "text_fix", label: "Text fixes", color: "chart-7" },
  { kind: "other", label: "Other", color: "muted-foreground" },
] as const;

/** Work this screen does not know by name is shown as Other, so the steps always add up. */
const stepOf = (kind: string) => (STEPS.some((s) => s.kind === kind) ? kind : "other");

export interface Sum {
  tokens: number;
  calls: number;
  ms: number;
}
export interface Use extends Sum {
  steps: Record<string, Sum>;
}

const nothing = (): Sum => ({ tokens: 0, calls: 0, ms: 0 });
const add = (to: Sum, part: Sum) => {
  to.tokens += part.tokens;
  to.calls += part.calls;
  to.ms += part.ms;
};

/** All of `parts`, and split by step. */
export function useOf(parts: DayPart[]): Use {
  const use: Use = { ...nothing(), steps: {} };
  for (const part of parts) {
    add(use, part);
    add((use.steps[stepOf(part.kind)] ??= nothing()), part);
  }
  return use;
}

const dayKey = (d: Date) =>
  [d.getFullYear(), String(d.getMonth() + 1).padStart(2, "0"), String(d.getDate()).padStart(2, "0")].join("-");

/** A row per day of the last `count` days up to `today`, with the tokens of each step. */
export function lastDays(parts: DayPart[], count: number, today = new Date()): Record<string, string | number>[] {
  const rows = new Map<string, Record<string, string | number>>();
  for (let back = count - 1; back >= 0; back--) {
    const day = dayKey(new Date(today.getFullYear(), today.getMonth(), today.getDate() - back));
    rows.set(day, { day, ...Object.fromEntries(STEPS.map((s) => [s.kind, 0])) });
  }
  for (const { day, kind, tokens } of parts) {
    const row = rows.get(day);
    if (row) row[stepOf(kind)] = Number(row[stepOf(kind)]) + tokens;
  }
  return [...rows.values()];
}
