/**
 * Conversations in progress, kept outside any screen so an answer keeps arriving (and queued
 * messages keep waiting) while the user moves between videos. One entry per video (or none).
 * The Rust side owns the saved transcript; this holds what is open and what is on its way.
 */
import { useSyncExternalStore } from "react";
import { listen } from "@tauri-apps/api/event";
import { chatLoad, chatSend, chatStop, scenarioPrompt, type CliTool, type Conversation } from "@/lib/ipc";

export interface Choice {
  tool: CliTool;
  model: string;
}

export interface ChatState {
  id: string;
  conversation: Conversation | null;
  /** The message being answered. */
  pending: string | null;
  /** The answer so far. */
  partial: string;
  /** Messages written while busy, sent one after another. */
  queue: string[];
  /** A send that never reached the tool. */
  failure: string | null;
}

const states = new Map<string, ChatState>();
const listeners = new Set<() => void>();
let listening = false;

const fresh = (): ChatState => ({
  id: crypto.randomUUID(),
  conversation: null,
  pending: null,
  partial: "",
  queue: [],
  failure: null,
});

function get(key: string): ChatState {
  let state = states.get(key);
  if (!state) {
    state = fresh();
    states.set(key, state);
  }
  return state;
}

/** Change the entry holding conversation `id`, if the user has not moved on from it. */
function update(key: string, id: string, change: (s: ChatState) => Partial<ChatState>) {
  const state = states.get(key);
  if (!state || state.id !== id) return;
  states.set(key, { ...state, ...change(state) });
  listeners.forEach((l) => l());
}

function ensureListening() {
  if (listening) return;
  listening = true;
  void listen<{ id: string; text: string }>("chat-event", ({ payload }) => {
    for (const [key, state] of states) {
      if (state.id === payload.id && state.pending !== null) {
        update(key, payload.id, (s) => ({ partial: s.partial + payload.text }));
      }
    }
  }).catch(() => {
    listening = false; // not in the Tauri window: no events
  });
}

async function deliver(key: string, id: string, job: string | null, text: string, choice: Choice) {
  update(key, id, () => ({ pending: text, partial: "", failure: null }));
  try {
    // A conversation that begins on a video carries that video's writing rules.
    const context =
      job && !get(key).conversation
        ? await scenarioPrompt(job).then((r) => r.prompt, () => null)
        : null;
    const conversation = await chatSend({ id, job, ...choice, text, context });
    update(key, id, () => ({ conversation, pending: null, partial: "" }));
    const answer = conversation.messages.at(-1);
    // After a failure or Stop the queued messages wait for the user.
    const [next, ...rest] = get(key).queue;
    if (next !== undefined && get(key).id === id && !answer?.error && !answer?.stopped) {
      update(key, id, () => ({ queue: rest }));
      void deliver(key, id, job, next, choice);
    }
  } catch (e) {
    update(key, id, () => ({ pending: null, partial: "", failure: String(e) }));
  }
}

/** Send now, or queue behind the answer being written. */
export function send(job: string | null, text: string, choice: Choice) {
  ensureListening();
  const key = job ?? "";
  const state = get(key);
  if (state.pending !== null) update(key, state.id, (s) => ({ queue: [...s.queue, text] }));
  else void deliver(key, state.id, job, text, choice);
}

export function unqueue(job: string | null, index: number) {
  const key = job ?? "";
  update(key, get(key).id, (s) => ({ queue: s.queue.filter((_, i) => i !== index) }));
}

export function stop(job: string | null) {
  void chatStop(get(job ?? "").id);
}

export function startNew(job: string | null) {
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
