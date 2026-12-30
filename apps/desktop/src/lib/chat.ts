/**
 * Conversations in progress, kept outside any screen so an answer keeps arriving (and queued
 * messages keep waiting) while the user moves between videos. One entry per video (or none).
 * The Rust side owns the saved transcript; this holds what is open and what is on its way.
 */
import { openChannelId } from "@/lib/channel";
import { useSyncExternalStore } from "react";
import { listen } from "@tauri-apps/api/event";
import {
  chatAnswer,
  chatDrawn,
  chatList,
  chatLoad,
  chatPermission,
  chatSend,
  chatStop,
  scenarioPrompt,
  type AgentChange,
  type Ask,
  type CliTool,
  type Conversation,
  type DrawAsk,
  type Permission,
  type SceneCli,
} from "@/lib/ipc";

export interface Choice {
  tool: CliTool;
  model: string;
}

/** A message on its way. `original` is there when `text` is its English translation. */
export interface Draft {
  text: string;
  original?: string;
}

export interface ChatState {
  id: string;
  conversation: Conversation | null;
  /** The message being answered. */
  pending: Draft | null;
  /** The answer so far. */
  partial: string;
  /** Messages written while busy, sent one after another. */
  queue: Draft[];
  /** What the answer being written has done in the app. */
  actions: string[];
  /** Permission questions waiting for the user, oldest first. */
  asking: Permission[];
  /** A question of the model waiting for the user. */
  question: Ask | null;
  /** A send that never reached the tool. */
  failure: string | null;
  /** The message that did not get through, to send again. */
  unsent: Draft | null;
}

const states = new Map<string, ChatState>();
const listeners = new Set<() => void>();
let listening = false;
/** Who draws the scenes the conversation asks for. */
let drawer: SceneCli = "claude";

const fresh = (): ChatState => ({
  id: crypto.randomUUID(),
  conversation: null,
  pending: null,
  partial: "",
  queue: [],
  actions: [],
  asking: [],
  question: null,
  failure: null,
  unsent: null,
});

function get(key: string): ChatState {
  let state = states.get(key);
  if (!state) {
    state = fresh();
    states.set(key, state);
  }
  return state;
}

/** Where conversation `id` is now, if the user has not moved on from it. */
function keyOf(id: string): string | undefined {
  for (const [key, state] of states) if (state.id === id) return key;
}

/** Change the entry holding conversation `id`. */
function update(id: string, change: (s: ChatState) => Partial<ChatState>) {
  const key = keyOf(id);
  if (key === undefined) return;
  const state = get(key);
  states.set(key, { ...state, ...change(state) });
  listeners.forEach((l) => l());
}

const changeListeners = new Set<(change: AgentChange) => void>();

/** Hear when a tool changed a video, so the screens can show it. */
export function onAgentChange(listener: (change: AgentChange) => void): () => void {
  changeListeners.add(listener);
  return () => changeListeners.delete(listener);
}

function ensureListening() {
  if (listening) return;
  listening = true;
  const failed = () => {
    listening = false; // not in the Tauri window: no events
  };
  listen<{ id: string; text: string }>("chat-event", ({ payload }) => {
    update(payload.id, (s) => (s.pending === null ? {} : { partial: s.partial + payload.text }));
  }).catch(failed);
  listen<{ id: string; text: string; original: string }>("chat-translated", ({ payload: { id, text, original } }) => {
    update(id, (s) => (s.pending === null ? {} : { pending: { text, original } }));
  }).catch(failed);
  listen<{ id: string; text: string }>("chat-action", ({ payload }) => {
    update(payload.id, (s) => ({ actions: [...s.actions, payload.text] }));
  }).catch(failed);
  listen<Permission>("chat-permission", ({ payload }) => {
    update(payload.id, (s) => ({ asking: [...s.asking, payload] }));
  }).catch(failed);
  listen<Ask>("chat-question", ({ payload }) => {
    update(payload.id, () => ({ question: payload }));
  }).catch(failed);
  listen<DrawAsk>("chat-draw", ({ payload }) => {
    const { id, request, job, wish } = payload;
    // The tool that answers draws too; a local model leaves it to Claude.
    import("@/lib/sceneMaker")
      .then((m) => m.drawAsked(job, wish, drawer, id))
      .then(
        (file) => chatDrawn(id, request, file, ""),
        (e) => chatDrawn(id, request, null, e instanceof Error ? e.message : String(e)),
      )
      .catch(() => undefined); // the turn ended meanwhile
  }).catch(failed);
  listen<AgentChange>("agent-changed", ({ payload }) => {
    // A video made from a conversation about no video takes the conversation with it.
    const key = keyOf(payload.id);
    if (payload.created && key === "") {
      states.set(payload.created, get(""));
      states.delete("");
      listeners.forEach((l) => l());
    }
    changeListeners.forEach((l) => l(payload));
  }).catch(failed);
}

async function deliver(id: string, draft: Draft, choice: Choice) {
  drawer = choice.tool === "antigravity" ? "agy" : choice.tool === "codex" ? "codex" : "claude";
  update(id, () => ({ pending: draft, partial: "", actions: [], failure: null, unsent: null }));
  try {
    // The video may have changed hands since the message was written.
    const job = keyOf(id) || null;
    // A conversation that begins on a video carries that video's writing rules.
    const context =
      job && !get(job).conversation
        ? await scenarioPrompt(job).then((r) => r.prompt, () => null)
        : null;
    const conversation = await chatSend({ id, job, ...choice, text: draft.text, original: draft.original ?? null, channel: openChannelId(), context });
    update(id, () => ({ conversation, pending: null, partial: "", actions: [], asking: [], question: null }));
    const answer = conversation.messages.at(-1);
    // After a failure or Stop the queued messages wait for the user.
    const key = keyOf(id);
    if (key === undefined || answer?.error || answer?.stopped) return;
    const [next, ...rest] = get(key).queue;
    if (next !== undefined) {
      update(id, () => ({ queue: rest }));
      void deliver(id, next, choice);
    }
  } catch (e) {
    update(id, () => ({ pending: null, partial: "", actions: [], asking: [], question: null, failure: String(e), unsent: draft }));
  }
}

/** Send now, or queue behind the answer being written. */
export function send(job: string | null, draft: Draft, choice: Choice) {
  ensureListening();
  const state = get(job ?? "");
  if (state.pending !== null) update(state.id, (s) => ({ queue: [...s.queue, draft] }));
  else void deliver(state.id, draft, choice);
}

export function unqueue(job: string | null, index: number) {
  update(get(job ?? "").id, (s) => ({ queue: s.queue.filter((_, i) => i !== index) }));
}

export function stop(job: string | null) {
  void chatStop(get(job ?? "").id);
}

/** Answer the oldest permission question. */
export function decide(permission: Permission, allow: boolean) {
  update(permission.id, (s) => ({ asking: s.asking.filter((p) => p.request !== permission.request) }));
  void chatPermission(permission.id, permission.request, allow);
}

/** Answer the model's question: a button's text or the user's own. */
export function reply(ask: Ask, text: string) {
  update(ask.id, () => ({ question: null }));
  void chatAnswer(ask.id, ask.request, text);
}

/** Videos whose newest conversation was already looked for in this run. */
const resumed = new Set<string>();

/**
 * Open a video's newest saved conversation, once per run, so a restart does not look like the
 * talk was lost. Not when the user already started a new one or is mid-answer.
 */
export async function resumeLast(job: string) {
  if (resumed.has(job)) return;
  resumed.add(job);
  const idle = () => {
    const state = get(job);
    return !state.conversation && state.pending === null;
  };
  if (!idle()) return;
  const [latest] = await chatList(job);
  if (latest && idle()) await open(job, latest.id);
}

export function startNew(job: string | null) {
  if (job) resumed.add(job);
  states.set(job ?? "", fresh());
  listeners.forEach((l) => l());
}

export async function open(job: string | null, id: string) {
  const conversation = await chatLoad(id);
  if (!conversation) return;
  states.set(job ?? "", { ...fresh(), id, conversation });
  listeners.forEach((l) => l());
}

export function useChat(job: string | null): ChatState {
  return useSyncExternalStore(
    (l) => {
      listeners.add(l);
      return () => listeners.delete(l);
    },
    () => get(job ?? ""),
  );
}
