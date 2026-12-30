/**
 * Presentation helpers for jobs shared by the library, the rail and the stage: step labels and
 * badge colours, where each step sits in the stage's progress bar, and the date in a folder name.
 * Pure functions only; the job data itself comes from `listJobs` in `lib/ipc`.
 */
import { dateLocale } from "@/i18n";
import type { JobStep } from "@/lib/ipc";

export type StepVariant = "secondary" | "warning" | "info" | "success" | "destructive";

/** Badge label and colour role for each step. */
export const STEP_BADGE: Record<JobStep, { label: string; variant: StepVariant }> = {
  damaged: { label: "Damaged", variant: "destructive" },
  scenario: { label: "Scenario", variant: "secondary" },
  quality: { label: "Review", variant: "warning" },
  narration: { label: "Narration", variant: "info" },
  clips: { label: "Clips", variant: "info" },
  assemble: { label: "Assemble", variant: "info" },
  done: { label: "Done", variant: "success" },
};

/** Stops of the stage's progress bar, in flow order. */
export const STAGE_STEPS = ["Topic", "Scenario", "Review", "Cast", "Voice", "Clips", "Video"] as const;

/** Index into `STAGE_STEPS` for a job's step; `STAGE_STEPS.length` means every stop is done. */
export function stageIndex(step: JobStep): number {
  switch (step) {
    case "damaged":
      return 0;
    case "scenario":
      return 1;
    case "quality":
      return 2;
    case "narration":
      return 4;
    case "clips":
      return 5;
    case "assemble":
      return 6;
    case "done":
      return STAGE_STEPS.length;
  }
}

/** Date and time from the `YYYYMMDD-HHMM_` (a picture's has seconds too) folder prefix; empty if the name has none. */
export function jobDate(id: string): string {
  const m = /^(\d{4})(\d{2})(\d{2})-(\d{2})(\d{2})(?:\d{2})?_/.exec(id);
  if (!m) return "";
  const [y, mo, d, h, mi] = m.slice(1).map(Number) as [number, number, number, number, number];
  const date = new Date(y, mo - 1, d, h, mi);
  if (Number.isNaN(date.getTime())) return "";
  return date.toLocaleString(dateLocale(), { dateStyle: "medium", timeStyle: "short" });
}
