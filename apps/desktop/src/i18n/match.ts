/** Finds the translation of a text drawn on screen, also when values are already in it. */

const KNOWN_MAX = 5000;
/** Names, file names and times may stand in a short text: "Open Gemini", "Missing clip 1.mp4". */
const NAME =
  /^(Gemini|Gemini \(.+\)|Google Gemini|Google Flow( \(Veo\))?|Sora( \(ChatGPT\))?|Runway|Luma Dream Machine|Kling|Claude|Claude Code|Codex|Antigravity|OpenAI|Anthropic|OpenRouter|Ollama|LM Studio|Local model|\S+\.\w{2,4}|.*\d(:\d\d|[ap]m).*)$/;
const LETTER = /\p{L}/u;
const escape = (s: string) => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");

/** What the user or a model wrote, such as the titles of the videos: never translated, also when it
 *  happens to be the text of a button. */
const kept = new Set<string>();
export const keepText = (...texts: string[]) => texts.forEach((text) => kept.add(text));

/** `dictionary` maps English to the other language; `{}` in both stands for a value. */
export function translator(dictionary: Record<string, string>) {
  // The longest first, so the most exact one wins.
  const patterns = Object.entries(dictionary)
    .filter(([key]) => key.includes("{}"))
    .sort(([a], [b]) => b.length - a.length)
    .map(([key, value]) => ({
      find: new RegExp(`^${key.split("{}").map(escape).join("([\\s\\S]*?)")}$`),
      put: value.split("{}"),
      // "Remove {}" also fits a video called "Remove a wine stain": with so few own words, only
      // numbers and names may be the values.
      weak: !/[“”:·(]/.test(key) && key.replace(/[^\p{L}]/gu, "").length < 10,
    }));
  // What was asked before (a miss too): the same texts are drawn again and again.
  const known = new Map<string, string>();

  function find(body: string): string | undefined {
    if (Object.hasOwn(dictionary, body)) return dictionary[body];
    if (!/\p{L}{2}/u.test(body)) return undefined;
    // Short parts on one line, each a text of its own: "save as 1.mp4 · narration 4.2 s".
    const parts = body.split(" · ");
    if (parts.length > 1) {
      const all = parts.map((part) => (LETTER.test(part) ? find(part) : part));
      if (all.every((part) => part !== undefined)) return all.join(" · ");
    }
    for (const { find, put, weak } of patterns) {
      const values = find.exec(body)?.slice(1);
      if (!values || (weak && values.some((v) => LETTER.test(v) && !NAME.test(v)))) continue;
      // A value can be a text of its own, such as a model role or an error inside an error.
      return put.map((part, i) => part + (i < values.length ? t(values[i] ?? "") : "")).join("");
    }
    if (body.startsWith("· ")) return `· ${t(body.slice(2))}`;
    return parts.length > 1 ? parts.map(t).join(" · ") : undefined;
  }

  function t(text: string): string {
    if (kept.has(text)) return text;
    const hit = known.get(text);
    if (hit !== undefined) return hit;
    const [, before = "", body = "", after = ""] = /^(\s*)([\s\S]*?)(\s*)$/.exec(text) ?? [];
    const out = find(body);
    const result = out === undefined ? text : before + out + after;
    if (known.size >= KNOWN_MAX) known.clear();
    known.set(text, result);
    return result;
  }
  return t;
}
