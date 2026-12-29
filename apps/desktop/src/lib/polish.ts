/**
 * The small model that fixes text in the message box and translates what goes to a model, and the word diff shown before a fix is
 * applied. The model is chosen in Settings and kept on this computer; the default is Claude Haiku.
 */
import { appLanguage } from "@/i18n";
import { setTextChoices, type CliTool } from "@/lib/ipc";

export interface Helper {
  tool: CliTool;
  model: string;
}

const KEY = "takeforge.polish.helper";
const DEFAULT: Helper = { tool: "claude", model: "haiku" };

export function savedHelper(): Helper {
  try {
    const value = JSON.parse(localStorage.getItem(KEY) ?? "");
    if (typeof value?.tool === "string" && typeof value?.model === "string") return value;
  } catch {
    /* none chosen yet */
  }
  return DEFAULT;
}

export function saveHelper(helper: Helper) {
  localStorage.setItem(KEY, JSON.stringify(helper));
  tellCore();
}

/** Tell the core which small model translates and what language answers are read in. */
export function tellCore() {
  // Without it the core uses Claude Haiku and answers in English.
  setTextChoices(savedHelper(), appLanguage()).catch(() => undefined);
}

export interface Piece {
  text: string;
  kind: "same" | "removed" | "added";
}

/** Words and the spaces between them, so joining the pieces gives the text back. */
const words = (text: string) => text.match(/\s+|[^\s]+/g) ?? [];

/** Word-level difference between `before` and `after` (longest common subsequence). */
export function diff(before: string, after: string): Piece[] {
  const a = words(before);
  const b = words(after);
  const width = b.length + 1;
  const table = new Array<number>((a.length + 1) * width).fill(0);
  const cell = (i: number, j: number) => table[i * width + j] ?? 0;
  for (let i = a.length - 1; i >= 0; i--)
    for (let j = b.length - 1; j >= 0; j--)
      table[i * width + j] = a[i] === b[j] ? cell(i + 1, j + 1) + 1 : Math.max(cell(i + 1, j), cell(i, j + 1));
  const out: Piece[] = [];
  const push = (kind: Piece["kind"], text: string | undefined) => {
    const last = out[out.length - 1];
    if (last?.kind === kind) last.text += text ?? "";
    else out.push({ kind, text: text ?? "" });
  };
  let i = 0;
  let j = 0;
  while (i < a.length || j < b.length) {
    if (i < a.length && j < b.length && a[i] === b[j]) {
      push("same", a[i]);
      i++;
      j++;
    } else if (j < b.length && (i === a.length || cell(i, j + 1) >= cell(i + 1, j))) {
      push("added", b[j++]);
    } else {
      push("removed", a[i++]);
    }
  }
  return out;
}
