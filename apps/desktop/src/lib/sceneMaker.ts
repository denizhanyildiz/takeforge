/**
 * The scenes the user's own CLI draws (TF-00094, TF-00187), one by one or all the missing ones
 * (TF-00190), kept outside the Clips screen: leaving the screen neither stops the drawing nor loses
 * a finished preview. Nothing here puts a clip onto a scene; the user keeps it.
 */
import { useSyncExternalStore } from "react";
import { workEnded } from "@/lib/attention";
import { FPS, paintDrawing, readDrawing } from "@/lib/drawScene";
import { claudeSceneClip, claudeSceneDraw, claudeSceneWorking, clips, type ClipCard, type SceneCli, type SceneWish } from "@/lib/ipc";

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
  /** Who draws it now; the user may have chosen another tool meanwhile. */
  by: string;
  made: { path: string; at: number; drawing: string } | null;
  error: string | null;
}

/** Who draws: the user's CLI, its model, and its name on the screen. */
export interface Artist {
  name: string;
  cli: SceneCli;
  model: string;
}

/** Not web pages: the user's own CLI writes an animation that is drawn on this computer (TF-00094, TF-00109). */
export const CLIS = [
  { id: "claude", label: "Claude (animation)", name: "Claude", usual: "opus" },
  { id: "codex", label: "Codex (animation)", name: "Codex", usual: "" },
  { id: "agy", label: "Gemini in Antigravity (animation)", name: "Antigravity", usual: "" },
] as const;
/** The model each CLI uses for its animations, kept on this computer. */
export const cliModelKey = (id: SceneCli) => `takeforge.sceneModel.${id}`;
export const cliModel = (c: (typeof CLIS)[number]) => localStorage.getItem(cliModelKey(c.id)) ?? c.usual;

/** The run that draws all missing scenes. */
export interface DrawRun {
  job: string;
  /** The place of the scene being drawn, from 1. */
  at: number;
  total: number;
  stopping: boolean;
}

const CHANGED = "The script or the narration changed while the scenes were drawn. Start again for the new one.";

const makers = new Map<string, Maker>();
/** The oldest idle scenes are forgotten above this; each may hold a drawing. */
const MAX_MAKERS = 200;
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
/** Who draws now; the Rust side is told whether anybody does: it asks before quitting then. */
const drawing = new Set<string>();
export function setDrawing(who: string, on: boolean) {
  const before = drawing.size > 0;
  if (on) drawing.add(who);
  else drawing.delete(who);
  const now = drawing.size > 0;
  if (now !== before) claudeSceneWorking(now).catch(() => {}); // only the question before quitting would be missing
}
const tell = () => {
  version++;
  setDrawing("scenes", run !== null || [...makers.values()].some((m) => m.percent !== null));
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
      by: "",
      made: null,
      error: null,
    };
    makers.set(key, maker);
    if (makers.size > MAX_MAKERS)
      for (const [old, m] of makers)
        if (old !== key && m.percent === null && !m.waiting) {
          makers.delete(old);
          break;
        }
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

/** The preview `src` is on its scene now: do not offer it again. */
export function kept(job: string, card: ClipCard, src: string) {
  if (makerOf(job, card).made?.path === src) setMaker(job, card, { made: null });
}

/** The scene as it is on disk now, or null when its script or narration is another one by now. */
async function fresh(job: string, card: ClipCard): Promise<ClipCard | null> {
  const now = (await clips(job)).cards.find((c) => c.index === card.index);
  return now && keyOf(job, now) === keyOf(job, card) ? now : null;
}

/** Draw one scene into its preview. False = another scene would fail too: the CLI gave no answer
 * (signed out, plan used up) or the clip could not be made. A drawing that cannot be shown is only
 * bad luck. What went wrong is kept on the scene. `chat` is the conversation that asked for it, whose
 * Stop ends the drawing. */
export async function drawScene(job: string, card: ClipCard, scenes: number, artist: Artist, chat?: string): Promise<boolean> {
  const { show, kind, change, made } = makerOf(job, card);
  setMaker(job, card, { percent: -1, waiting: false, error: null, by: artist.name });
  broke = null;
  const seconds = drawnSeconds(card);
  let goOn = false;
  try {
    const reply = await claudeSceneDraw({
      job,
      scene: card.index,
      scenes,
      seconds,
      narration: card.narration,
      show,
      kind,
      cli: artist.cli,
      model: artist.model,
      previous: made?.drawing,
      change: made ? change : "",
    }, chat);
    goOn = true;
    const drawing = readDrawing(reply);
    const frames: Blob[] = [];
    await paintDrawing(drawing, seconds, async (jpeg, n, total) => {
      frames.push(jpeg);
      setMaker(job, card, { percent: Math.round(((n + 1) * 100) / total) });
    });
    goOn = false;
    // Previews of a scene share one file: a drawing for the old script must not replace a newer one.
    if (!(await fresh(job, card))) throw new Error(CHANGED);
    const clip = await claudeSceneClip(job, card.index, FPS, await new Blob(frames).arrayBuffer());
    setMaker(job, card, { made: { path: clip.path, at: Date.now(), drawing }, change: "" });
    goOn = true;
  } catch (e) {
    setMaker(job, card, { error: e instanceof Error ? e.message : String(e) });
  } finally {
    setMaker(job, card, { percent: null });
  }
  return goOn;
}

/** Draw a scene the conversation asked for; returns the preview's file. */
export async function drawAsked(
  job: string,
  wish: { scene: number; show: string; kind: Maker["kind"]; change: string },
  by: SceneCli,
  chat: string,
): Promise<string> {
  const { cards } = await clips(job);
  const card = cards.find((c) => c.index === wish.scene);
  if (!card) throw new Error("Make the narration first: the clip cards come from it.");
  const now = makerOf(job, card);
  if (now.percent !== null || now.waiting) throw new Error("This scene is being drawn already.");
  const cli = CLIS.find((c) => c.id === by) ?? CLIS[0];
  setMaker(job, card, { show: wish.show, kind: wish.kind, change: wish.change });
  await drawScene(job, card, cards.length, { name: cli.name, cli: cli.id, model: cliModel(cli) }, chat);
  const { made, error } = makerOf(job, card);
  if (error || !made) throw new Error(error ?? "The drawing could not be made.");
  return made.path;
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
      const now = await fresh(job, card);
      if (!now) throw new Error(CHANGED);
      if (run.stopping) break; // Stop was pressed while the cards were read
      if (now.clip || !makerOf(job, card).show.trim()) {
        setMaker(job, card, { waiting: false }); // got a clip meanwhile, or the user emptied its text
        continue;
      }
      if (!(await drawScene(job, card, cards.length, artist))) {
        broke = { job, why: makerOf(job, card).error ?? "" };
        break;
      }
    }
  } catch (e) {
    broke = { job, why: e instanceof Error ? e.message : String(e) };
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
