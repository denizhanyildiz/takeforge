/**
 * Finds every English text the app can show, as keys for `src/i18n/<language>.json` (TF-00184).
 *
 * `node scripts/i18n.mjs` checks that each language has them all, with the same `{}` places
 * (part of `npm run check`); `--missing <language>` prints what is not translated yet as JSON.
 * A key is the English text; `{}` stands for a value put in while the app runs. Texts come from
 * the screens (JSX, text props, sentences in code) and from the messages of the Rust core and the
 * Python worker, which the screens show as they are.
 */
import fs from "node:fs";
import path from "node:path";
import ts from "typescript";

const APP = path.resolve(import.meta.dirname, "..");
const ROOT = path.resolve(APP, "../..");
const TEXT_PROPS = /^(aria-label|placeholder|title|alt|label|description|note|subtitle|aria-valuetext|emptyText|text)$/;
/** Links, names in code, class lists, and what is only said to a model. */
const NOT_SHOWN =
  /\\n|^(https?:|@keyframes|\/|[a-z0-9_.:-]+$)|\S\[|^[a-z]+-\S+ .*-|\b(truncate|min-w-0|motion-reduce|flex-col)\b|^\{\}(px| (to|of) \{\}$|, \{\} to)|^You (are|cannot|can work in the app|translate for)|^The user picked option|^Fix the spelling, p|^Rewrite the text|^Exact JSON|Reply with (exactly|the resulting)/;
const MAX_VARIANTS = 24;
const keys = new Set();

const files = (dir, ext) =>
  fs.readdirSync(dir, { recursive: true }).map(String).filter((f) => ext.test(f)).map((f) => path.join(dir, f));

/** Worth translating: has a word, and is not only values and signs. */
const add = (text) => {
  const key = text.replace(/\s+/g, " ").trim();
  if (/\p{L}{2,}/u.test(key.replaceAll("{}", "")) && !NOT_SHOWN.test(key)) keys.add(key);
};

/** Every text `node` can become; `{}` for a value only known while the app runs. */
function variants(node) {
  if (!node) return [""];
  if (ts.isParenthesizedExpression(node) || ts.isAsExpression(node) || ts.isNonNullExpression(node)) return variants(node.expression);
  if (ts.isStringLiteralLike(node)) return [node.text];
  if (ts.isConditionalExpression(node)) return [...variants(node.whenTrue), ...variants(node.whenFalse)];
  if (ts.isBinaryExpression(node)) {
    const kind = node.operatorToken.kind;
    if (kind === ts.SyntaxKind.AmpersandAmpersandToken) return ["", ...variants(node.right)];
    if (kind === ts.SyntaxKind.BarBarToken || kind === ts.SyntaxKind.QuestionQuestionToken) return [...variants(node.left), ...variants(node.right)];
    if (kind === ts.SyntaxKind.PlusToken) return join([variants(node.left), variants(node.right)]);
  }
  if (ts.isTemplateExpression(node))
    return join([[node.head.text], ...node.templateSpans.flatMap((s) => [variants(s.expression), [s.literal.text]])]);
  if (ts.isJsxText(node)) return [jsxText(node.text)];
  if (ts.isJsxExpression(node)) return node.expression ? variants(node.expression) : [""];
  if (node.kind === ts.SyntaxKind.NullKeyword || node.kind === ts.SyntaxKind.FalseKeyword) return [""];
  return ["{}"];
}
const join = (parts) =>
  parts.reduce((all, part) => {
    const next = all.flatMap((a) => [...new Set(part)].map((b) => a + b));
    return next.length > MAX_VARIANTS ? all.map((a) => `${a}{}`) : next;
  }, [""]);
/** JSX text as React gets it: line breaks and the spaces around them become one space. */
const ENTITIES = { "&amp;": "&", "&lt;": "<", "&gt;": ">", "&apos;": "'", "&quot;": '"', "&nbsp;": "\u00a0" };
const jsxText = (raw) => {
  const lines = raw.split("\n").map((l, i, all) => (i > 0 ? l.trimStart() : l)).map((l, i, all) => (i < all.length - 1 ? l.trimEnd() : l));
  return lines.filter(Boolean).join(" ").replace(/&\w+;/g, (e) => ENTITIES[e] ?? e);
};
const isElement = (n) => ts.isJsxElement(n) || ts.isJsxSelfClosingElement(n) || ts.isJsxFragment(n);
const holdsElement = (n) => isElement(n) || !!ts.forEachChild(n, (c) => holdsElement(c) || undefined);

function visit(node) {
  if (ts.isImportDeclaration(node) || ts.isTypeNode(node)) return;
  if (ts.isJsxElement(node) || ts.isJsxFragment(node)) {
    // Neighbouring texts and values are one text on screen; an element between them splits it.
    let run = [];
    const flush = () => {
      if (run.length) join(run).forEach(add);
      run = [];
    };
    for (const child of node.children) {
      if (isElement(child) || (ts.isJsxExpression(child) && holdsElement(child))) flush();
      else run.push(variants(child));
    }
    flush();
  } else if (ts.isJsxAttribute(node)) {
    if (TEXT_PROPS.test(node.name.getText()) && node.initializer) variants(node.initializer).forEach(add);
    else if (node.name.getText() === "className") return;
  } else if (ts.isBindingElement(node) && node.initializer && TEXT_PROPS.test(node.name.getText())) variants(node.initializer).forEach(add);
  else if (ts.isPropertyAssignment(node) && TEXT_PROPS.test(node.name.getText())) variants(node.initializer).forEach(add);
  else if ((ts.isStringLiteralLike(node) || ts.isTemplateExpression(node)) && !ts.isJsxAttribute(node.parent)) {
    // A part of a line that is put together with " · ".
    if (ts.findAncestor(node.parent, ts.isArrayLiteralExpression) && !node.getSourceFile().fileName.includes("panelui"))
      for (const text of variants(node)) if (/^[a-z]+ [^/<>[\]_=]*$/.test(text)) add(text);
    // A sentence in code, such as an error or a status line.
    for (const text of variants(node)) if (/^[A-Z“{].* .*[a-z].*/s.test(text) && !/[<>;=]|--|^\{\} \{\}$/.test(text)) add(text);
  }
  ts.forEachChild(node, visit);
}
for (const file of files(path.join(APP, "src"), /\.tsx?$/)) {
  if (file.includes("i18n")) continue;
  visit(ts.createSourceFile(file, fs.readFileSync(file, "utf8"), ts.ScriptTarget.Latest, true, file.endsWith("x") ? ts.ScriptKind.TSX : ts.ScriptKind.TS));
}

/** Sentences of the core and the worker: a capital first, a space, and an end like a sentence. */
const sentence = (text) => {
  if (/^[A-Z“{][^\n]* [^\n]*[.!?…:})]$/.test(text) && !/[<>=]|::|^\{\}[^a-z]*$/.test(text)) add(text.replace(/\{[^{}]*\}/g, "{}"));
};
for (const file of files(path.join(ROOT, "apps/desktop/src-tauri/src"), /\.rs$/).concat(...["core", "packs", "providers", "store"].map((c) => files(path.join(ROOT, "crates", c, "src"), /\.rs$/)))) {
  const code = fs.readFileSync(file, "utf8").split("#[cfg(test)]")[0].replace(/^\s*\/\/.*$/gm, "")
    // What a tool does is said to the model, not to the user.
    .replace(/^\s*description: "[^"]*" \},$/gm, "");
  for (const [, text] of code.matchAll(/"((?:[^"\\]|\\[\s\S])*)"/g)) sentence(text.replace(/\\\n\s*/g, "").replace(/\\"/g, '"'));
  // Names and progress lines, which do not end like a sentence.
  for (const [, text] of code.matchAll(/\b(?:title|label)"?: "([^"]+)"/g)) add(text);
  if (/(media_env|cli|models)\.rs$/.test(file))
    for (const [, text] of code.matchAll(/"([A-Z][a-z]+,?(?: [^"\\{}=<>]*)?)"/g)) if (/ |^Fastest$/.test(text) && !/^(Opus|Sonnet|Haiku) [\d.]+$|^Logged in/.test(text)) add(text);
}
for (const file of files(path.join(ROOT, "workers/media/takeforge_worker"), /(shorts_bridge|carousel|language|tts|style)\.py$/)) {
  const code = fs.readFileSync(file, "utf8").replace(/"""[\s\S]*?"""/g, "").replace(/^\s*(#|log\().*$/gm, "");
  for (const [block] of code.matchAll(/(?:f?"(?:[^"\\\n]|\\.)*"\s*)+/g)) sentence([...block.matchAll(/"((?:[^"\\\n]|\\.)*)"/g)].map((m) => m[1]).join(""));
}

// Names the pack gives the pickers, what the lint says, and the scene labels of the worker.
const PACK = path.join(ROOT, "packs/youtube-short-howto");
for (const file of ["looks.toml", "languages.toml"])
  for (const [, name] of fs.readFileSync(path.join(PACK, file), "utf8").matchAll(/^name = "(.*)"$/gm)) add(name);
// Single words of badges, categories and fields, the names Claude Code gives its meters, and labels
// the components bring along.
"Unknown|Text|Outline|block|warn|ok|video|input|output|narration|{} (failed)|(keep as written)|(no narration)|Cancelled.|Current session|Current week (all models)|Message|Send|Person|Hands|Animal|Produce|Food|Vessel|Tool|Appliance|Object"
  .split("|").forEach((label) => keys.add(label));
["Hook", "Step {}", "Outro", "{}/{} clips", ...["", ", completed", ", in progress", ", not started"].map((s) => `step {} of {}${s}`)].forEach((label) => keys.add(label));

// What the cast screen asks, and the names of what is not a thing of the video.
for (const [, list] of fs.readFileSync(path.join(PACK, "casting.toml"), "utf8").matchAll(/^\w*attributes = \[(.*)\]$/gm))
  for (const [, text] of list.matchAll(/"([^"]+)"/g)) keys.add(text);
["look", "setting", "hands (channel default)", "scene {}", "outro"].forEach((label) => keys.add(label));

const LANGUAGES = path.join(APP, "src/i18n");
const read = (id) => JSON.parse(fs.readFileSync(path.join(LANGUAGES, `${id}.json`), "utf8"));
const places = (text) => text.split("{}").length;
const only = process.argv.indexOf("--missing");
if (only > 0) {
  const have = fs.existsSync(path.join(LANGUAGES, `${process.argv[only + 1]}.json`)) ? read(process.argv[only + 1]) : {};
  console.log(JSON.stringify([...keys].filter((k) => !(k in have)).sort(), null, 1));
} else {
  let bad = 0;
  for (const name of fs.readdirSync(LANGUAGES).filter((f) => f.endsWith(".json"))) {
    const have = read(name.slice(0, -5));
    const problems = [
      ...[...keys].filter((k) => !(k in have)).map((k) => `not translated: ${k}`),
      ...Object.keys(have).filter((k) => !keys.has(k)).map((k) => `no longer used: ${k}`),
      ...Object.entries(have).filter(([k, v]) => places(k) !== places(v)).map(([k]) => `other number of {}: ${k}`),
    ];
    problems.forEach((p) => console.error(`${name}: ${p}`));
    bad += problems.length;
  }
  if (bad) process.exit(1);
}
