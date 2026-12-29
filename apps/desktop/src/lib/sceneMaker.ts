/**
 * The scenes the user's own CLI draws (TF-00094, TF-00187), one by one or all the missing ones
 * (TF-00190), kept outside the Clips screen: leaving the screen neither stops the drawing nor loses
 * a finished preview. Nothing here puts a clip onto a scene; the user keeps it.
 */
import { useSyncExternalStore } from "react";
import { workEnded } from "@/lib/attention";
import { FPS, paintDrawing, readDrawing } from "@/lib/drawScene";
import { claudeSceneClip, claudeSceneDraw, type ClipCard, type SceneCli, type SceneWish } from "@/lib/ipc";

export interface Maker {
  /** What the scene should show, and how. */
  show: string;
  kind: SceneWish["kind"];
  /** What should change in the drawing made before. */
  change: string;
  /** Null = idle; -1 = the CLI is drawing; 0 to 100 = painting. */
  percent: number | null;
  /** Its turn comes in the run of all missing scenes. */
  waiting: boolean;
  made: { path: string; at: number; drawing: string } | null;
  error: string | null;
}

/** Who draws: the user's CLI and its model. */
export interface Artist {
  cli: SceneCli;
  model: string;
}

/** The run that draws all missing scenes. */
export interface DrawRun {
  job: string;
  /** The place of the scene being drawn, from 1. */
  at: number;
  total: number;
  stopping: boolean;
}

const makers = new Map<string, Maker>();
let run: DrawRun | null = null;
/** Why the last run ended early, and for which video. */
let broke: { job: string; why: string } | null = null;
/** Goes up with every change: what a screen shows depends on the run and on every scene. */
let version = 0;
const listeners = new Set<() => void>();
const subscribe = (onChange: () => void) => {
  listeners.add(onChange);
  return () => listeners.delete(onChange);
};
const tell = () => {
  version++;
  listeners.forEach((l) => l());
};

/** The script and the narration's length are part of the key: when they change, a drawing made for
 * the old ones is not offered any more. */
const keyOf = (job: string, c: ClipCard) => JSON.stringify([job, c.index, c.action, c.narration, c.seconds]);

export function makerOf(job: string, card: ClipCard): Maker {
  const key = keyOf(job, card);
  let maker = makers.get(key);
  if (!maker) {
    maker = {
      show: card.action || card.narration,
      kind: "drawing",
      change: "",
      percent: null,
      waiting: false,
      made: null,
      error: null,
    };
    makers.set(key, maker);
  }
  return maker;
}

export function setMaker(job: string, card: ClipCard, patch: Partial<Maker>) {
  makers.set(keyOf(job, card), { ...makerOf(job, card), ...patch });
  tell();
}

export const useMaker = (job: string, card: ClipCard) => useSyncExternalStore(subscribe, () => makerOf(job, card));
/** The run and why the last one broke off; re-renders when any scene changes too. */
export function useDrawRun() {
  useSyncExternalStore(subscribe, () => version);
  return { run, broke };
}

/** Seconds a drawn scene lasts: the spoken line and a little rest after it. */
const drawnSeconds = (card: ClipCard) =>
  Math.min(20, Math.max(2, card.seconds !== null ? card.seconds + 0.6 : (card.target ?? 5)));

/** Draw one scene into its preview. False = the CLI itself gave no answer (signed out, plan used
 * up), so asking it for another scene is no use. What went wrong is kept on the scene. */
export async function drawScene(job: string, card: ClipCard, scenes: number, artist: Artist): Promise<boolean> {
  const { show, kind, change, made } = makerOf(job, card);
  setMaker(job, card, { percent: -1, waiting: false, error: null });
  const seconds = drawnSeconds(card);
  let answered = false;
  try {
    const reply = await claudeSceneDraw({
      job,
      scene: card.index,
      scenes,
      seconds,
      narration: card.narration,
      show,
      kind,
      ...artist,
      previous: made?.drawing,
      change: made ? change : "",
    });
    answered = true;
    const drawing = readDrawing(reply);
    const frames: Blob[] = [];
    await paintDrawing(drawing, seconds, async (jpeg, n, total) => {
      frames.push(jpeg);
      setMaker(job, card, { percent: Math.round(((n + 1) * 100) / total) });
    });
    const clip = await claudeSceneClip(job, card.index, FPS, await new Blob(frames).arrayBuffer());
    setMaker(job, card, { made: { path: clip.path, at: Date.now(), drawing }, change: "" });
  } catch (e) {
    setMaker(job, card, { error: e instanceof Error ? e.message : String(e) });
  } finally {
    setMaker(job, card, { percent: null });
  }
  return answered;
}

/** The scenes a run of all missing ones would draw: no clip, no preview, and not being drawn. */
export const undrawn = (job: string, cards: ClipCard[]) =>
  cards.filter((c) => {
    const m = makerOf(job, c);
    return !c.clip && !m.made && m.percent === null && m.show.trim() !== "";
  });

/** Draw the scenes that have neither a clip nor a preview, one after the other. */
export async function drawMissing(job: string, cards: ClipCard[], artist: Artist) {
  if (run) return;
  const todo = undrawn(job, cards);
  const startedAt = Date.now();
  run = { job, at: 0, total: todo.length, stopping: false };
  broke = null;
  for (const card of todo) setMaker(job, card, { waiting: true, error: null });
  try {
    for (const card of todo) {
      if (run.stopping) break;
      run = { ...run, at: run.at + 1 };
      const { waiting, show } = makerOf(job, card);
      if (!waiting || !show.trim()) continue; // got a clip meanwhile, or the user emptied its text
      if (!(await drawScene(job, card, cards.length, artist))) {
        broke = { job, why: makerOf(job, card).error ?? "" };
        break;
      }
    }
  } finally {
    run = null;
    for (const card of todo) setMaker(job, card, { waiting: false });
    workEnded(startedAt);
  }
}

/** Stop the run after the scene that is being drawn: its answer is already paid for. */
export function stopDrawing() {
  if (run) run = { ...run, stopping: true };
  tell();
}
