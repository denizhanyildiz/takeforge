/**
 * A model's answer as it was meant to look: headings, lists, bold and `code`. The look comes from
 * PanelUI's `Message.BubbleContent`. Everything else stays plain text: links are not clickable and
 * HTML is never interpreted, because the text comes from a model.
 */
import type { ReactNode } from "react";

const HEADING = /^\s*#{1,6}\s+(.+?)\s*#*$/;
const ITEM = /^(\s*)(?:[-*•]|(\d+)[.)])\s+(.*)$/;

type Item = { indent: number; text: string };
type Block =
  | { kind: "heading"; text: string }
  | { kind: "text"; text: string }
  | { kind: "list"; start: number | null; items: Item[] };

function blocks(text: string): Block[] {
  const out: Block[] = [];
  let open = false; // whether the next plain line still belongs to the last block
  for (const line of text.split("\n")) {
    const last = out.at(-1);
    const heading = HEADING.exec(line);
    const item = ITEM.exec(line);
    if (!line.trim()) {
      open = false;
    } else if (heading) {
      out.push({ kind: "heading", text: heading[1] ?? "" });
      open = false;
    } else if (item) {
      const entry = { indent: item[1]?.length ?? 0, text: item[3] ?? "" };
      const start = item[2] ? Number(item[2]) : null;
      if (last?.kind === "list" && (last.start === null) === (start === null)) last.items.push(entry);
      else out.push({ kind: "list", start, items: [entry] });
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
 * `code` first, so stars inside it stay; a mark without its partner stays as typed. No look-behind
 * in the pattern: older macOS web views cannot read it.
 */
function inline(text: string): ReactNode[] {
  return text.split(/(`[^`\n]+`|\*\*[^\s*](?:[^\n]*?\S)??\*\*)/).map((part, i) => {
    if (i % 2 === 0) return part;
    return part.startsWith("`") ? <code key={i}>{part.slice(1, -1)}</code> : <strong key={i}>{part.slice(2, -2)}</strong>;
  });
}

export function Markdown({ text }: { text: string }) {
  const found = blocks(text);
  if (found.length === 0) return null;
  const shown = found.map((block, i) => {
    if (block.kind === "heading") return <h3 key={i}>{block.text.replaceAll("**", "")}</h3>;
    if (block.kind === "text")
      return (
        <p key={i} className="whitespace-pre-wrap">
          {inline(block.text)}
        </p>
      );
    const items = block.items.map((item, n) => (
      <li key={n} className="whitespace-pre-wrap" style={{ marginInlineStart: `${Math.min(item.indent, 8) / 2}em` }}>
        {inline(item.text)}
      </li>
    ));
    return block.start === null ? <ul key={i}>{items}</ul> : <ol key={i} start={block.start}>{items}</ol>;
  });
  return <div>{shown}</div>;
}
