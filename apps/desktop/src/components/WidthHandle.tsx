/**
 * The line between the conversation and the stage (TF-00180): drag it, or use the arrow keys, to
 * give either side more room; a double click brings the usual width back. The width is kept on this
 * computer. PanelUI has no such component.
 *
 * It sets the width of the element it sits in directly, so dragging does not render the whole
 * conversation again for every pixel. That element limits the width with CSS (`WIDTH_CLASS`), so
 * the stage keeps its room when the window gets smaller.
 */
import { useRef, type KeyboardEvent, type PointerEvent } from "react";

const KEY = "takeforge.conversationWidth";
const USUAL = 420;
const STEP = 24;

/** The limits, for the element that holds the handle. */
export const WIDTH_CLASS = "relative min-w-[300px] max-w-[calc(100%-29rem)]";

/** The width to start with: the kept one, or the usual. */
export function keptWidth(): number {
  const kept = Number(localStorage.getItem(KEY));
  return kept > 0 ? kept : USUAL;
}

export function WidthHandle() {
  const self = useRef<HTMLDivElement>(null);
  /** Where the pointer took hold: its distance from the panel's right edge. */
  const grab = useRef<number | null>(null);
  const moved = useRef(false);

  const panel = () => self.current?.parentElement ?? null;
  const set = (width: number) => {
    const el = panel();
    if (el) el.style.width = `${width}px`;
  };
  /** Keep the width as shown, so a pull past the limit does not count. */
  const keep = () => {
    const width = Math.round(panel()?.getBoundingClientRect().width ?? 0);
    if (!width) return;
    set(width);
    self.current?.setAttribute("aria-valuenow", String(width));
    localStorage.setItem(KEY, String(width));
  };

  const down = (e: PointerEvent<HTMLDivElement>) => {
    const box = panel()?.getBoundingClientRect();
    if (e.button !== 0 || !box) return;
    grab.current = e.clientX - box.right;
    moved.current = false;
    e.currentTarget.setPointerCapture(e.pointerId);
    e.preventDefault(); // no text selection while dragging
  };
  const move = (e: PointerEvent) => {
    const box = panel()?.getBoundingClientRect();
    if (grab.current === null || !box) return;
    moved.current = true;
    set(e.clientX - grab.current - box.left);
  };
  const end = () => {
    if (grab.current === null) return;
    grab.current = null;
    // A plain click must not replace the kept width with the one a small window allows now.
    if (moved.current) keep();
  };
  const key = (e: KeyboardEvent) => {
    const by = { ArrowLeft: -STEP, ArrowRight: STEP }[e.key];
    const box = panel()?.getBoundingClientRect();
    if (!by || !box) return;
    e.preventDefault();
    set(box.width + by);
    keep();
  };

  return (
    <div
      ref={self}
      role="separator"
      aria-orientation="vertical"
      aria-label="Width of the conversation"
      aria-valuemin={300}
      aria-valuenow={keptWidth()}
      title="Drag to resize. Double click for the usual width."
      tabIndex={0}
      onPointerDown={down}
      onPointerMove={move}
      onPointerUp={end}
      onLostPointerCapture={end}
      onKeyDown={key}
      onDoubleClick={() => {
        set(USUAL);
        keep();
      }}
      className="absolute inset-y-0 -right-1.5 z-10 w-3 cursor-col-resize touch-none outline-none after:absolute after:inset-y-0 after:left-1/2 after:w-0.5 after:-translate-x-1/2 after:transition-colors hover:after:bg-primary focus-visible:after:bg-primary active:after:bg-primary"
    />
  );
}
