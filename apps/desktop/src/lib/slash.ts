/**
 * The `/` menu of the message box: built-in commands and the user's saved templates. Both only
 * put text into the box; nothing runs until the user sends it. Templates are kept on this
 * computer and managed in Settings.
 */

export interface Slash {
  /** What is typed after the slash. */
  name: string;
  /** What it puts in the box. */
  text: string;
  /** Shown beside the name. */
  note: string;
  /** Saved by the user (can be deleted). */
  saved: boolean;
}

const BUILT_IN: Slash[] = [
  { name: "new-video", text: "Create a new video about: ", note: "Start a video from a topic", saved: false },
  { name: "scenario", text: "Write the scenario for this video and save it.", note: "Write and save the scenario", saved: false },
  { name: "check", text: "Check this video and tell me what needs fixing.", note: "Quality report", saved: false },
  { name: "cast", text: "Propose a look for every cast entry of this video and ask me to approve them.", note: "Cast approval", saved: false },
  { name: "voice", text: "Record the narration for this video.", note: "Narration", saved: false },
  { name: "build", text: "Build the video.", note: "Final video", saved: false },
];

const KEY = "takeforge.templates";

/** The user's saved templates. */
export function savedTemplates(): Slash[] {
  try {
    const list = JSON.parse(localStorage.getItem(KEY) ?? "[]");
    if (!Array.isArray(list)) return [];
    return list
      .filter((t) => typeof t?.name === "string" && typeof t?.text === "string")
      .map((t) => ({ name: t.name, text: t.text, note: "Your template", saved: true }));
  } catch {
    return [];
  }
}

/** A name that can be typed after the slash: lower case, no spaces. */
export function slugOf(name: string): string {
  return name
    .trim()
    .toLowerCase()
    .replace(/[^\p{L}\p{N}]+/gu, "-")
    .replace(/^-+|-+$/g, "")
    .slice(0, 30);
}

/** Save (or replace) a template. Returns the saved list. */
export function saveTemplate(name: string, text: string): Slash[] {
  const slug = slugOf(name);
  if (!slug || !text.trim()) return savedTemplates();
  const rest = savedTemplates().filter((t) => t.name !== slug);
  const next = [...rest, { name: slug, text, note: "Your template", saved: true }];
  localStorage.setItem(KEY, JSON.stringify(next.map(({ name, text }) => ({ name, text }))));
  return next;
}

export function deleteTemplate(name: string): Slash[] {
  const next = savedTemplates().filter((t) => t.name !== name);
  localStorage.setItem(KEY, JSON.stringify(next.map(({ name, text }) => ({ name, text }))));
  return next;
}

/**
 * What the box offers for `draft`: only while it is a lone `/word`; saved templates come first
 * so a template can be named like a built-in one and win.
 */
export function slashMatches(draft: string): Slash[] {
  if (!/^\/[^\s/]*$/.test(draft)) return [];
  const typed = draft.slice(1).toLowerCase();
  const saved = savedTemplates();
  const all = [...saved, ...BUILT_IN.filter((b) => !saved.some((s) => s.name === b.name))];
  return all.filter((s) => s.name.startsWith(typed));
}
