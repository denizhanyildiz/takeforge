/**
 * Turns a scene the user's model drew (one SVG animated with CSS keyframes) into video frames.
 *
 * **Never** runs anything the model wrote: the drawing lives in a sandboxed frame without scripts,
 * and each frame is painted from a still copy as an image, which cannot run or load anything.
 */
export const W = 1080;
export const H = 1920;
export const FPS = 30;
/** Longer replies are not a drawing; they would only fill the memory. */
const MAX_CHARS = 300_000;

const NOT_A_DRAWING = "The reply was not a drawing that can be shown. Try again.";
const NS = "http://www.w3.org/2000/svg";

/** The drawing inside a reply, checked and without the parts that are never wanted. */
export function readDrawing(reply: string): string {
  const from = reply.indexOf("<svg");
  const to = reply.lastIndexOf("</svg>");
  if (from < 0 || to < from || reply.length > MAX_CHARS) throw new Error(NOT_A_DRAWING);
  const text = reply
    .slice(from, to + 6)
    // A clip moves for everyone; the computer's own Reduce Motion setting must not stop it.
    .replace(/\(\s*prefers-reduced-motion\s*(:\s*reduce\s*)?\)/g, "(max-width: 0px)")
    .replace(/\(\s*prefers-reduced-motion\s*:\s*no-preference\s*\)/g, "(min-width: 0px)");
  let doc = new DOMParser().parseFromString(text, "image/svg+xml");
  // One wrong character or a missing xmlns breaks strict XML; the HTML reader is forgiving.
  if (doc.querySelector("parsererror") || doc.documentElement.namespaceURI !== NS)
    doc = new DOMParser().parseFromString(text, "text/html");
  const svg = doc.querySelector("svg");
  if (!svg || svg.namespaceURI !== NS) throw new Error(NOT_A_DRAWING);
  for (const el of doc.querySelectorAll("script, foreignObject, image, iframe, animate, animateTransform, animateMotion, set"))
    el.remove();
  const size = (name: string, usual: number) => {
    const text = svg.getAttribute(name) ?? "";
    return /^\s*[\d.]+(px)?\s*$/.test(text) ? parseFloat(text) || usual : usual;
  };
  if (!svg.hasAttribute("viewBox")) svg.setAttribute("viewBox", `0 0 ${size("width", W)} ${size("height", H)}`);
  svg.setAttribute("width", String(W));
  svg.setAttribute("height", String(H));
  return new XMLSerializer().serializeToString(svg);
}

const kebab = (name: string) => name.replace(/[A-Z]/g, (c) => `-${c.toLowerCase()}`);
/** Keys of a keyframe that are not CSS properties. */
const NOT_CSS = new Set(["offset", "computedOffset", "easing", "composite"]);

/**
 * Paint `seconds` of the drawing, one JPEG per frame, handing each to `onFrame` in order.
 * Throws a plain sentence when nothing in the drawing moves.
 */
export async function paintDrawing(
  drawing: string,
  seconds: number,
  onFrame: (jpeg: Blob, n: number, total: number) => Promise<void>,
): Promise<void> {
  const frame = document.createElement("iframe");
  frame.setAttribute("sandbox", "allow-same-origin");
  frame.setAttribute("aria-hidden", "true");
  frame.tabIndex = -1;
  frame.style.cssText = `position:fixed;left:0;top:0;width:${W}px;height:${H}px;opacity:0;pointer-events:none;z-index:-1;border:0`;
  frame.srcdoc = `<!doctype html><body style="margin:0">${drawing}`;
  try {
    await new Promise((done) => {
      frame.addEventListener("load", done, { once: true });
      document.body.append(frame);
    });
    const live = frame.contentDocument?.querySelector("svg");
    const view = frame.contentWindow;
    if (!live || !view) throw new Error(NOT_A_DRAWING);
    const animations = frame.contentDocument?.getAnimations() ?? [];

    // The still copy: same elements in the same order, with its own animations switched off.
    const still = live.cloneNode(true) as SVGSVGElement;
    const copies = [still, ...still.querySelectorAll<SVGElement>("*")];
    // Inline and important, so no rule of the drawing wins; an extra <style> would change :last-child.
    for (const c of copies) c.style?.setProperty("animation", "none", "important");
    const moving = new Map<Element, { copy: SVGElement; props: Set<string> }>();
    const originals = [live, ...live.querySelectorAll("*")];
    for (const a of animations) {
      a.pause();
      const effect = a.effect as KeyframeEffect | null;
      const copy = effect?.target ? copies[originals.indexOf(effect.target)] : undefined;
      if (!effect?.target || !copy) continue;
      const entry = moving.get(effect.target) ?? { copy, props: new Set<string>() };
      for (const key of effect.getKeyframes())
        for (const name of Object.keys(key)) if (!NOT_CSS.has(name)) entry.props.add(kebab(name));
      moving.set(effect.target, entry);
    }
    if (moving.size === 0) throw new Error("Nothing moves in this drawing. Try again.");
    still.setAttribute("xmlns", NS);

    const canvas = document.createElement("canvas");
    canvas.width = W;
    canvas.height = H;
    const ctx = canvas.getContext("2d");
    if (!ctx) throw new Error(NOT_A_DRAWING);
    const write = new XMLSerializer();
    const total = Math.round(seconds * FPS);
    for (let n = 0; n < total; n++) {
      for (const a of animations) a.currentTime = (n * 1000) / FPS;
      for (const [el, { copy, props }] of moving) {
        const now = view.getComputedStyle(el);
        for (const p of props) copy.style.setProperty(p, now.getPropertyValue(p), "important");
      }
      // A new image from a blob, let go after each frame: WebKit keeps every data: URL picture with
      // its blurs in memory (7 GB for one clip) until macOS ends the window.
      const url = URL.createObjectURL(new Blob([write.serializeToString(still)], { type: "image/svg+xml" }));
      const image = new Image();
      try {
        image.src = url;
        await image.decode().catch(() => {
          throw new Error(NOT_A_DRAWING);
        });
        ctx.fillStyle = "#000";
        ctx.fillRect(0, 0, W, H);
        ctx.drawImage(image, 0, 0, W, H);
      } finally {
        URL.revokeObjectURL(url);
        image.src = "";
      }
      const jpeg = await new Promise<Blob | null>((done) => canvas.toBlob(done, "image/jpeg", 0.93));
      if (!jpeg) throw new Error(NOT_A_DRAWING);
      await onFrame(jpeg, n, total);
    }
  } finally {
    frame.remove();
  }
}
