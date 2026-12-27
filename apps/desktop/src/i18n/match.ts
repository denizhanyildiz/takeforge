/** Finds the translation of a text drawn on screen, also when values are already in it. */

const KNOWN_MAX = 5000;
/** Names and file names may stand in a short text: "Open Gemini", "Missing clip 1.mp4". */
const NAME =
  /^(Gemini|Google Gemini|Google Flow|Claude|Codex|Antigravity|OpenAI|Anthropic|OpenRouter|Ollama|LM Studio|\S+\.\w{2,4})$/;
const LETTER = /\p{L}/u;
const escape = (s: string) => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");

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
      weak: !/[“”:·]/.test(key) && key.replace(/[^\p{L}]/gu, "").length < 10,
    }));
  // What was asked before (a miss too): the same texts are drawn again and again.
  const known = new Map<string, string>();

  function find(body: string): string | undefined {
    if (Object.hasOwn(dictionary, body)) return dictionary[body];
    if (!/\p{L}{2}/u.test(body)) return undefined;
    for (const { find, put, weak } of patterns) {
      const values = find.exec(body)?.slice(1);
      if (!values || (weak && values.some((v) => LETTER.test(v) && !NAME.test(v)))) continue;
      // A value can be a text of its own, such as a model role or an error inside an error.
      return put.map((part, i) => part + (i < values.length ? t(values[i] ?? "") : "")).join("");
    }
    if (body.startsWith("· ")) return `· ${t(body.slice(2))}`;
    // Short parts on one line, each a text of its own: "3 scenes · saved".
    return body.includes(" · ") ? body.split(" · ").map(t).join(" · ") : undefined;
  }

  function t(text: string): string {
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
