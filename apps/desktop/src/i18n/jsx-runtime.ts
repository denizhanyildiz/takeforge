/**
 * React's JSX functions with the texts translated on the way (TF-00184; set as `jsxImportSource`
 * in `vite.config.ts`). See `./index.ts`. In English every call goes straight to React.
 */
import { Fragment, jsx as reactJsx, jsxs as reactJsxs } from "react/jsx-runtime";
import { t, translating } from "./index";

export { Fragment };

const TEXT_PROPS = ["aria-label", "placeholder", "title", "alt", "label", "description", "note", "subtitle", "aria-valuetext"];

type Props = Record<string, unknown>;
const isText = (v: unknown) => typeof v === "string" || typeof v === "number";
const isEmpty = (v: unknown) => v === null || v === undefined || typeof v === "boolean";

/** Texts and values next to each other are one text on screen. It goes to the first place of the
 *  run and the rest stay empty, so React sees every element where it was. */
function childrenOf(children: unknown): unknown {
  if (typeof children === "string") return t(children);
  if (!Array.isArray(children) || !children.some((c) => typeof c === "string")) return children;
  const out = [...children];
  for (let i = 0; i < out.length; i++) {
    let end = i;
    while (end < out.length && (isText(out[end]) || isEmpty(out[end]))) end++;
    if (end === i) continue;
    const run = out.slice(i, end);
    const joined = run.filter(isText).join("");
    const translated = t(joined);
    if (translated !== joined) out.fill(null, i, end)[i] = translated;
    else run.forEach((c, k) => typeof c === "string" && (out[i + k] = t(c)));
    i = end;
  }
  return out;
}

/** Lists of choices (`items` of a select), kept by list so a redraw gives the same one. */
const lists = new WeakMap<object, unknown>();
function itemsOf(items: unknown[]) {
  let done = lists.get(items);
  if (!done) {
    done = items.map((i) => {
      const label = (i as { label?: unknown } | null)?.label;
      return typeof label === "string" ? { ...(i as object), label: t(label) } : i;
    });
    lists.set(items, done);
  }
  return done;
}

export function localize(props: Props): Props {
  if (!translating() || props.translate === "no") return props;
  const out: Props = { ...props };
  if ("children" in out) out.children = childrenOf(out.children);
  for (const name of TEXT_PROPS) if (typeof out[name] === "string") out[name] = t(out[name]);
  if (Array.isArray(out.items)) out.items = itemsOf(out.items);
  return out;
}

type Create = typeof reactJsx;
export const jsx: Create = (type, props, key) => reactJsx(type, localize(props as Props), key);
export const jsxs: Create = (type, props, key) => reactJsxs(type, localize(props as Props), key);
