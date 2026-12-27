/**
 * A model's answer as it was meant to look: headings, lists, bold and `code`. The look comes from
 * PanelUI's `Message.BubbleContent`. Everything else stays plain text: links are not clickable and
 * HTML is never interpreted, because the text comes from a model.
 */
import type { ReactNode } from "react";

const HEADING = /^\s*#{1,6}\s+(\S.*)$/;
/** At most three digits: "2026. was a good year" is a sentence, not item 2026. */
const ITEM = /^(\s*)(?:[-*•]|(\d{1,3})[.)])\s+(.*)$/;

/** `number` is the one the model wrote; the browser must not count for itself. */
type Item = { indent: number; text: string; number?: number };
type Block =
  | { kind: "heading"; text: string }
  | { kind: "text"; text: string }
  | { kind: "list"; ordered: boolean; items: Item[] };

function blocks(text: string): Block[] {
  const out: Block[] = [];
  let open = false; // whether the next plain line still belongs to the last block
  for (const line of text.split(/\r?\n/)) {
    const last = out.at(-1);
    const heading = HEADING.exec(line);
    const item = ITEM.exec(line);
    if (!line.trim()) {
      open = false;
    } else if (heading) {
      out.push({ kind: "heading", text: heading[1] ?? "" });
      open = false;
    } else if (item) {
      const ordered = item[2] !== undefined;
      const entry = { indent: item[1]?.length ?? 0, text: item[3] ?? "", number: ordered ? Number(item[2]) : undefined };
      if (last?.kind === "list" && last.ordered === ordered) last.items.push(entry);
      else out.push({ kind: "list", ordered, items: [entry] });
      open = true;
    } else if (open && last?.kind === "text") {
      last.text += `\n${line}`;
    } else if (open && last?.kind === "list") {
      const entry = last.items.at(-1);
      if (entry) entry.text += `\n${line.trim()}`;
    } else {
      out.push({ kind: "text", text: line });
      open = true;
    }
  }
  return out;
}

/**
 * `code` first, so stars inside it stay; a mark without its partner stays as typed, and so do
 * stars right after a letter, digit or closing bracket, as in 2**3. No look-behind in the pattern:
 * older macOS web views cannot read it. Bold text has a length limit so that many unpaired marks
 * stay fast to read.
 */
function inline(text: string): ReactNode[] {
  return text.split(/(`[^`\n]+`|[\p{L}\p{N})\]]\*\*|\*\*[^\s*](?:[^\n]{0,500}?\S)??\*\*)/u).map((part, i) => {
    if (i % 2 === 0) return part;
    if (part.startsWith("`")) return <code key={i} translate="no">{part.slice(1, -1)}</code>;
    if (!part.startsWith("**")) return part;
    return <strong key={i} translate="no">{part.slice(2, -2)}</strong>;
  });
}

export function Markdown({ text }: { text: string }) {
  const found = blocks(text);
  if (found.length === 0) return null;
  const shown = found.map((block, i) => {
    if (block.kind === "heading") return <h3 key={i} translate="no">{inline(block.text)}</h3>;
    if (block.kind === "text")
      return (
        <p key={i} translate="no" className="whitespace-pre-wrap">
          {inline(block.text)}
        </p>
      );
    const items = block.items.map((item, n) => (
      <li key={n} translate="no" value={item.number} className="whitespace-pre-wrap" style={{ marginInlineStart: `${Math.min(item.indent, 8) / 2}em` }}>
        {inline(item.text)}
      </li>
    ));
    return block.ordered ? <ol key={i}>{items}</ol> : <ul key={i}>{items}</ul>;
  });
  return <div>{shown}</div>;
}
