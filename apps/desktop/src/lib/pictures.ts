/**
 * Draws pictures and GIFs (TF-00206): the user's own CLI writes an SVG, this window paints it and
 * the core keeps the file as a new version. Kept outside the screen, so leaving it neither stops
 * the drawing nor loses it.
 */
import { useSyncExternalStore } from "react";
import { t } from "@/i18n";
import { workEnded } from "@/lib/attention";
import { paintDrawing, paintStill, readDrawing, type Size } from "@/lib/drawScene";
import { pictureDraw, pictureKeep, type Picture, type PictureKind, type PictureShape } from "@/lib/ipc";
import { setDrawing } from "@/lib/sceneMaker";

/** What each shape is drawn in; `Shape::size` in `pictures.rs` asks for the same. */
export const SHAPES: { id: PictureShape; label: string; size: Size }[] = [
  { id: "square", label: "Square", size: { w: 1080, h: 1080 } },
  { id: "portrait", label: "Portrait", size: { w: 1080, h: 1350 } },
  { id: "tall", label: "Full phone screen", size: { w: 1080, h: 1920 } },
  { id: "wide", label: "Wide", size: { w: 1920, h: 1080 } },
];
const sizeOf = (shape: PictureShape) => (SHAPES.find((s) => s.id === shape) ?? SHAPES[0]!).size;
/** A GIF of full size and speed would be tens of megabytes. */
const GIF_FPS = 15;
const GIF_SCALE = 0.5;

/** The stops of each kind, in order. */
export const PICTURE_STEPS: Record<PictureKind, readonly string[]> = {
  picture: ["Idea", "Drawing", "Save"],
  gif: ["Idea", "Animation", "Save"],
};

/** The version that is shown, saved and changed. */
export const finished = (p: Picture): string | undefined =>
  p.versions.find((file) => nameOf(file) === p.chosen) ?? p.versions.at(-1);
export const nameOf = (file: string) => file.split(/[\\/]/).pop() ?? file;

export interface Work {
  /** Null = idle; -1 = the CLI is drawing; 0 to 100 = painting. */
  percent: number | null;
  error: string | null;
}
const IDLE: Work = { percent: null, error: null };
const works = new Map<string, Work>();
const listeners = new Set<() => void>();
const subscribe = (onChange: () => void) => {
  listeners.add(onChange);
  return () => listeners.delete(onChange);
};
function set(path: string, work: Work) {
  if (work === IDLE) works.delete(path);
  else works.set(path, work);
  setDrawing("pictures", [...works.values()].some((w) => w.percent !== null));
  listeners.forEach((l) => l());
}
export const usePictureWork = (path: string) => useSyncExternalStore(subscribe, () => works.get(path) ?? IDLE);

/** Draw a new version; gives the picture with it, or null when that failed (`usePictureWork`). */
export async function drawPicture(picture: Picture, cli: string, model: string, change: string): Promise<Picture | null> {
  const { path, kind, seconds } = picture;
  if ((works.get(path)?.percent ?? null) !== null) return null;
  const startedAt = Date.now();
  set(path, { percent: -1, error: null });
  try {
    const size = sizeOf(picture.shape);
    const drawing = readDrawing(await pictureDraw(path, cli, model, change), size);
    const painted: Blob[] = [];
    if (kind === "gif")
      await paintDrawing(
        drawing,
        seconds,
        async (jpeg, n, total) => {
          painted.push(jpeg);
          set(path, { percent: Math.round(((n + 1) * 100) / total), error: null });
        },
        { size, fps: GIF_FPS, scale: GIF_SCALE },
      );
    else painted.push(await paintStill(drawing, size));
    const kept = await pictureKeep(path, kind === "gif" ? GIF_FPS : 0, await new Blob(painted).arrayBuffer());
    set(path, IDLE);
    return kept;
  } catch (e) {
    set(path, { percent: null, error: t(e instanceof Error ? e.message : String(e)) });
    return null;
  } finally {
    workEnded(startedAt);
  }
}
