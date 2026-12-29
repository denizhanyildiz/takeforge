/**
 * The conversation column of the studio (TF-00015): talking to the user's own Claude Code or
 * Codex. The model works in the app through Takeforge's tools (TF-00016, TF-00043). The route is off until switched on, sign-in is the tool's own, and the column says in
 * plain words what is missing instead of offering a dead input.
 */
import { dateLocale } from "@/i18n";
import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import { CheckIcon, ChevronDownIcon, ClockIcon, CopyIcon, LanguagesIcon, PlusIcon, SquareIcon, XIcon } from "lucide-react";
import { Badge } from "@/components/panelui/badge";
import { Button } from "@/components/panelui/button";
import { Card } from "@/components/panelui/card";
import { Menu } from "@/components/panelui/menu";
import { Message } from "@/components/panelui/message";
import { Markdown } from "@/components/Markdown";
import { keptWidth, WIDTH_CLASS, WidthHandle } from "@/components/WidthHandle";
import { Prompt } from "@/components/panelui/prompt";
import { Spinner } from "@/components/panelui/spinner";
import { Switch } from "@/components/panelui/switch";
import { chatPolish, chatTranslate } from "@/lib/ipc";
import { diff, type Piece } from "@/lib/polish";
import { saveTemplate, slashMatches, type Slash } from "@/lib/slash";
import { cardFor, type StepScreen } from "@/lib/steps";
import { cn } from "@/lib/utils";
import { open as openConversation, decide, resumeLast, reply, send, startNew, stop, unqueue, useChat, type Choice } from "@/lib/chat";
import {
  appInfo,
  chatCancelSetup,
  chatEnabled,
  chatInstall,
  chatList,
  chatSetEnabled,
  chatSignIn,
  chatTools,
  type ChatMessage,
  type CliTool,
  type ConversationSummary,
  type Ask,
  type Permission,
  type ToolStatus,
} from "@/lib/ipc";

const NAMES: Record<CliTool, string> = {
  claude: "Claude Code",
  codex: "Codex",
  antigravity: "Gemini (Antigravity)",
  local: "Local model",
};
const CHOICE_KEY = "takeforge.chat.choice";

/** Asking the tools whether they are signed in starts processes: ask once, then on demand. */
let knownTools: ToolStatus[] | null = null;

function savedChoice(): Choice {
  try {
    const value = JSON.parse(localStorage.getItem(CHOICE_KEY) ?? "");
    if (value?.tool in NAMES && typeof value.model === "string") return value;
  } catch {
    /* none saved yet */
  }
  return { tool: "claude", model: "sonnet" };
}

const ready = (t: ToolStatus) => t.installed && t.signIn !== "signedOut";

interface Props {
  job: string | null;
  title: string;
  badge?: ReactNode;
  /** Shows a step on the stage; absent while no video exists. */
  onOpenStep?: (screen: StepScreen) => void;
  /** The step the stage shows now: its card needs no Open button. */
  currentStep?: StepScreen;
}

/** Builds without the own-plan route (ADR-0008) have no conversation column at all. */
let routeBuilt: boolean | null = null;

export function Conversation(props: Props) {
  const [built, setBuilt] = useState(routeBuilt);
  useEffect(() => {
    if (routeBuilt === null) {
      appInfo().then(
        (info) => setBuilt((routeBuilt = info.personalCli)),
        () => setBuilt(false),
      );
    }
  }, []);
  return built ? <Column {...props} /> : null;
}

function Column({ job, title, badge, onOpenStep, currentStep }: Props) {
  const chat = useChat(job);
  // Only the start: `WidthHandle` changes the width itself.
  const [startWidth] = useState(keptWidth);
  const [enabled, setEnabled] = useState<boolean | null>(null);
  const [tools, setTools] = useState(knownTools);
  const [choice, setChoice] = useState(savedChoice);
  const [showSetup, setShowSetup] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [history, setHistory] = useState<ConversationSummary[]>([]);
  const [modelOpen, setModelOpen] = useState(false);
  const bottom = useRef<HTMLDivElement>(null);
  const [draft, setDraft] = useState("");
  const [menu, setMenu] = useState<{ x: number; y: number; start: number; end: number } | null>(null);
  const [slashAt, setSlashAt] = useState(0);
  const slash = slashMatches(draft);
  const pick = (item: Slash) => {
    setDraft(item.text);
    setSlashAt(0);
  };
  const [fix, setFix] = useState<{ start: number; end: number; before: string; after: string | null; error?: string } | null>(null);

  /** Ask the small model to fix the selected text; the result waits for the user's accept. */
  const polish = (mode: "spelling" | "clearer") => {
    if (!menu) return;
    const { start, end } = menu;
    const before = draft.slice(start, end);
    setMenu(null);
    setFix({ start, end, before, after: null });
    chatPolish({ id: chat.id, job, text: before }, mode).then(
      (after) => setFix((f) => (f && f.before === before ? { ...f, after } : f)),
      (e) => setFix((f) => (f && f.before === before ? { ...f, error: String(e) } : f)),
    );
  };
  /** The box holds the English of what the user wrote; pressing the button again brings that back. */
  const [english, setEnglish] = useState<{ text: string; original: string } | null>(null);
  const [translating, setTranslating] = useState(false);
  const translated = english !== null && draft === english.text;
  const translate = () => {
    if (translated) return setDraft(english.original);
    const original = draft;
    setTranslating(true);
    setError(null);
    chatTranslate({ id: chat.id, job, text: original })
      .then(
        (text) => {
          setEnglish({ text, original });
          // Typed on meanwhile: keep that.
          setDraft((now) => (now === original ? text : now));
        },
        (e) => setError(String(e)),
      )
      .finally(() => setTranslating(false));
  };
  const submit = (text: string) => {
    if (!current) return;
    if (chat.question) return reply(chat.question, text);
    send(job, english?.text.trim() === text.trim() ? { text, original: english.original } : { text }, current);
    setEnglish(null);
  };
  const accept = () => {
    if (!fix || fix.after === null || draft.slice(fix.start, fix.end) !== fix.before) return setFix(null);
    setDraft(draft.slice(0, fix.start) + fix.after + draft.slice(fix.end));
    setFix(null);
  };

  // After a restart, show the video's last conversation instead of an empty column.
  useEffect(() => {
    if (enabled && job) void resumeLast(job).catch(() => undefined);
  }, [enabled, job]);

  const probe = useCallback(() => {
    setError(null);
    return chatTools()
      .then((found) => {
        knownTools = found;
        setTools(found);
      })
      .catch((e) => setError(String(e)));
  }, []);

  useEffect(() => {
    chatEnabled()
      .then((on) => {
        setEnabled(on);
        if (on && !knownTools) void probe();
      })
      .catch((e) => setError(String(e)));
  }, [probe]);

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      // By key position: with Shift the typed character differs between layouts.
      if ((event.metaKey || event.ctrlKey) && event.shiftKey && event.code === "Period") {
        event.preventDefault();
        setModelOpen((o) => !o);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  const messages = chat.conversation?.messages ?? [];
  useEffect(() => {
    bottom.current?.scrollIntoView({ block: "end" });
  }, [messages.length, chat.pending, chat.partial, chat.queue.length, chat.asking.length, chat.actions.length, chat.question]);

  const usable = tools?.filter(ready) ?? [];
  // The remembered tool may be gone or signed out: fall back to one that works.
  const tool = usable.find((t) => t.id === choice.tool) ?? usable[0];
  const current: Choice | null = tool
    ? {
        tool: tool.id,
        model: tool.models.some((m) => m.value === choice.model) ? choice.model : (tool.models[0]?.value ?? ""),
      }
    : null;
  const modelLabel = tool?.models.find((m) => m.value === current?.model)?.label;

  const choose = (next: Choice) => {
    setChoice(next);
    localStorage.setItem(CHOICE_KEY, JSON.stringify(next));
  };

  const toggle = (on: boolean) => {
    chatSetEnabled(on)
      .then(() => {
        setEnabled(on);
        if (on) void probe();
      })
      .catch((e) => setError(String(e)));
  };

  const setupNeeded = enabled === true && tools !== null && (usable.length === 0 || showSetup);
  const last = messages.at(-1);
  const retry = (model?: string) => {
    const question = [...messages].reverse().find((m) => m.role === "user");
    if (question && current) send(job, { text: question.text, original: question.original }, model ? { ...current, model } : current);
  };

  return (
    <section
      aria-label="Conversation"
      style={{ width: startWidth }}
      className={cn("hidden shrink-0 flex-col border-r lg:flex", WIDTH_CLASS)}
    >
      <WidthHandle />
      <header className="flex h-20 shrink-0 items-center gap-2 border-b px-4">
        <p className="min-w-0 flex-1 truncate font-medium">{title}</p>
        {badge}
        {enabled && (
          <>
            <Menu
              onOpenChange={(isOpen) => {
                if (isOpen) chatList(job).then(setHistory, (e) => setError(String(e)));
              }}
            >
              <Menu.Trigger render={<Button variant="ghost" size="icon" aria-label="Past conversations" />}>
                <ClockIcon />
              </Menu.Trigger>
              <Menu.Content>
                {history.length === 0 && <Menu.Item disabled>No past conversations here</Menu.Item>}
                {history.map((h) => (
                  <Menu.Item key={h.id} onClick={() => void openConversation(job, h.id)}>
                    <span className="max-w-56 truncate">{h.title}</span>
                    <span className="ml-auto text-xs text-muted-foreground">
                      {new Date(h.updated * 1000).toLocaleDateString(dateLocale())}
                    </span>
                  </Menu.Item>
                ))}
                <Menu.Separator />
                <Menu.Item onClick={() => setShowSetup((s) => !s)}>Connections…</Menu.Item>
              </Menu.Content>
            </Menu>
            <Button variant="ghost" size="icon" aria-label="New conversation" onClick={() => startNew(job)}>
              <PlusIcon />
            </Button>
          </>
        )}
      </header>

      <div className="flex min-h-0 flex-1 flex-col gap-4 overflow-y-auto px-4 py-4 text-sm">
        {enabled === false && (
          <Card className="mt-auto">
            <Card.Header>
              <Card.Title>Talk with your own plan</Card.Title>
              <Card.Description>
                Takeforge runs Claude Code, Codex or Gemini (Antigravity) on this computer. You sign in on their own page; Takeforge
                never sees your password or tokens. For personal use.
              </Card.Description>
            </Card.Header>
            <Card.Content>
              <label className="flex items-center gap-3">
                <Switch checked={false} onCheckedChange={toggle} />
                Use my own plan
              </label>
            </Card.Content>
          </Card>
        )}
        {enabled && tools === null && !error && (
          <p className="m-auto flex items-center gap-2 text-muted-foreground">
            <Spinner size="sm" /> Looking for Claude Code, Codex and Gemini…
          </p>
        )}
        {setupNeeded ? (
          <Setup
            tools={tools}
            onChanged={probe}
            onOff={() => toggle(false)}
            onClose={usable.length > 0 ? () => setShowSetup(false) : undefined}
          />
        ) : (
          <>
            {enabled && usable.length > 0 && messages.length === 0 && chat.pending === null && (
              <p className="mt-auto text-muted-foreground">
                Ask for what you want done: create a video, write and save its scenario, check it, approve the cast,
                record, import clips, build. It asks you before it changes anything.
              </p>
            )}
            {messages.map((m, i) => (
              <Turn key={i} message={m} onOpen={onOpenStep} current={currentStep} />
            ))}
            {chat.pending !== null && (
              <>
                <Turn message={{ role: "user", ...chat.pending }} />
                <Actions list={chat.actions} onOpen={onOpenStep} current={currentStep} />
                {chat.asking[0] ? (
                  <>
                    {chat.partial && <Turn message={{ role: "assistant", text: chat.partial }} />}
                    <Question permission={chat.asking[0]} />
                  </>
                ) : chat.question ? (
                  <>
                    {chat.partial && <Turn message={{ role: "assistant", text: chat.partial }} />}
                    <Choices ask={chat.question} />
                  </>
                ) : chat.partial ? (
                  <Turn message={{ role: "assistant", text: chat.partial }} />
                ) : (
                  <p className="flex items-center gap-2 text-muted-foreground">
                    <Spinner size="sm" /> Thinking…
                  </p>
                )}
              </>
            )}
            {chat.pending === null && (last?.error || chat.failure) && (
              <div className="flex flex-col gap-2 rounded-xl border border-warning/40 p-3">
                <p>{chat.failure ?? last?.error}</p>
                {chat.unsent && current && (
                  <>
                    <p translate="no" className="line-clamp-3 text-muted-foreground">{chat.unsent.text}</p>
                    <Button size="sm" className="self-start" onClick={() => chat.unsent && send(job, chat.unsent, current)}>
                      Send again
                    </Button>
                  </>
                )}
                {!chat.failure && last?.error && (
                  <div className="flex gap-2">
                    <Button size="sm" onClick={() => retry()}>
                      Try again
                    </Button>
                    {current?.tool === "claude" && !current.model.includes("haiku") && (
                      <Button size="sm" variant="outline" onClick={() => retry("haiku")}>
                        Try with Haiku
                      </Button>
                    )}
                  </div>
                )}
              </div>
            )}
            {chat.queue.map(({ text }, i) => (
              <div
                key={i}
                className="flex max-w-[85%] items-center gap-2 self-end rounded-xl border border-dashed px-3 py-1.5"
              >
                <span className="text-xs text-muted-foreground">Queued</span>
                <span translate="no" className="min-w-0 truncate">{text}</span>
                <Button size="icon-sm" variant="ghost" aria-label="Remove queued message" onClick={() => unqueue(job, i)}>
                  <XIcon />
                </Button>
              </div>
            ))}
          </>
        )}
        {error && <p className="text-destructive">{error}</p>}
        <div ref={bottom} />
      </div>

      {menu && (
        <>
          <div className="fixed inset-0 z-40" onClick={() => setMenu(null)} onContextMenu={(e) => (e.preventDefault(), setMenu(null))} />
          <div
            role="menu"
            className="fixed z-50 flex flex-col rounded-xl border bg-popover p-1 shadow-md"
            style={{ left: Math.min(menu.x, window.innerWidth - 180), top: Math.max(8, menu.y - 84) }}
          >
            <Button role="menuitem" variant="ghost" size="sm" className="justify-start" onClick={() => polish("spelling")}>
              Fix spelling
            </Button>
            <Button role="menuitem" variant="ghost" size="sm" className="justify-start" onClick={() => polish("clearer")}>
              Make clearer
            </Button>
            <Button
              role="menuitem"
              variant="ghost"
              size="sm"
              className="justify-start"
              onClick={() => {
                const text = draft.slice(menu.start, menu.end);
                // Named after its first words; Settings lists templates for renaming or deleting.
                saveTemplate(text.split(/\s+/).slice(0, 3).join(" "), text);
                setMenu(null);
              }}
            >
              Save as template
            </Button>
          </div>
        </>
      )}
      {slash.length > 0 && (
        <div role="listbox" aria-label="Commands" className="mx-3 mb-2 flex shrink-0 flex-col rounded-xl border p-1">
          {slash.map((item, i) => (
            <button
              key={item.name}
              type="button"
              role="option"
              aria-selected={i === Math.min(slashAt, slash.length - 1)}
              className="flex items-baseline gap-2 rounded-lg px-2 py-1.5 text-left text-sm aria-selected:bg-accent"
              onMouseEnter={() => setSlashAt(i)}
              onClick={() => pick(item)}
            >
              <span className="font-medium">/{item.name}</span>
              <span className="min-w-0 truncate text-xs text-muted-foreground">{item.note}</span>
            </button>
          ))}
        </div>
      )}
      {fix && (
        <div className="mx-3 mb-2 flex shrink-0 flex-col gap-2 rounded-xl border p-3">
          {fix.error ? (
            <p className="text-destructive">{fix.error}</p>
          ) : fix.after === null ? (
            <p className="flex items-center gap-2 text-muted-foreground">
              <Spinner size="sm" /> Fixing…
            </p>
          ) : (
            <p className="max-h-40 overflow-y-auto whitespace-pre-wrap select-text">
              {diff(fix.before, fix.after).map((piece, i) => (
                <Change key={i} piece={piece} />
              ))}
            </p>
          )}
          <div className="flex gap-2">
            {fix.after !== null && !fix.error && (
              <Button size="sm" onClick={accept}>
                Accept
              </Button>
            )}
            <Button size="sm" variant="outline" onClick={() => setFix(null)}>
              {fix.after === null && !fix.error ? "Cancel" : "Drop"}
            </Button>
          </div>
        </div>
      )}
      <div className="shrink-0 px-3 pb-3">
        {current && !setupNeeded ? (
          <Prompt
            value={draft}
            onValueChange={setDraft}
            onSubmit={({ text }) => submit(text)}
          >
            <Prompt.Field>
              <Prompt.Textarea
                onKeyDown={(e) => {
                  const item = slash[Math.min(slashAt, slash.length - 1)];
                  if (!item) return;
                  if (e.key === "ArrowDown" || e.key === "ArrowUp") {
                    e.preventDefault();
                    const step = e.key === "ArrowDown" ? 1 : slash.length - 1;
                    setSlashAt((slashAt + step) % slash.length);
                  } else if (e.key === "Tab" || (e.key === "Enter" && !e.shiftKey)) {
                    e.preventDefault();
                    pick(item);
                  } else if (e.key === "Escape") {
                    setDraft("");
                  }
                }}
                onContextMenu={(e) => {
                  const { selectionStart: start, selectionEnd: end } = e.currentTarget;
                  if (end - start < 2 || !e.currentTarget.value.slice(start, end).trim()) return;
                  e.preventDefault();
                  setMenu({ x: e.clientX, y: e.clientY, start, end });
                }}
                placeholder={chat.question ? "Or type your own answer…" : `Write to ${NAMES[current.tool]}…`}
              />
              <Prompt.Footer>
                <Prompt.Tools>
                  <Menu open={modelOpen} onOpenChange={setModelOpen}>
                    <Menu.Trigger render={<Button type="button" variant="outline" size="sm" shape="pill" />}>
                      {modelLabel}
                      <ChevronDownIcon />
                    </Menu.Trigger>
                    <Menu.Content>
                      {tools?.map((t) => (
                        <Menu.Group key={t.id}>
                          <Menu.GroupLabel>{NAMES[t.id]}</Menu.GroupLabel>
                          {ready(t) ? (
                            t.models.map((m) => (
                              <Menu.Item key={m.value} onClick={() => choose({ tool: t.id, model: m.value })}>
                                {current.tool === t.id && current.model === m.value ? (
                                  <CheckIcon />
                                ) : (
                                  <span className="size-4" />
                                )}
                                <span className="flex flex-col">
                                  {m.label}
                                  {m.note && <Menu.Description>{m.note}</Menu.Description>}
                                </span>
                              </Menu.Item>
                            ))
                          ) : (
                            <Menu.Item onClick={() => setShowSetup(true)}>Set up…</Menu.Item>
                          )}
                        </Menu.Group>
                      ))}
                    </Menu.Content>
                  </Menu>
                </Prompt.Tools>
                <div className="flex items-center gap-2">
                  <Button
                    type="button"
                    variant="ghost"
                    size="sm"
                    disabled={!draft.trim() || translating}
                    loading={translating}
                    title="The model gets every message in English. Without this button it is translated when you send it."
                    onClick={translate}
                  >
                    <LanguagesIcon />
                    {translated ? "Show mine" : "Translate"}
                  </Button>
                  {chat.pending !== null && (
                    <Button type="button" variant="secondary" size="icon" aria-label="Stop" onClick={() => stop(job)}>
                      <SquareIcon />
                    </Button>
                  )}
                  <Prompt.Submit
                    sendLabel={chat.question ? "Answer" : chat.pending !== null ? "Add to queue" : "Send"}
                  />
                </div>
              </Prompt.Footer>
            </Prompt.Field>
          </Prompt>
        ) : (
          <p className="rounded-xl border p-3 text-xs text-muted-foreground">You can write here once connected.</p>
        )}
      </div>
    </section>
  );
}

/** One turn; fenced blocks become cards that can be copied into a step. */
function Turn({
  message,
  onOpen,
  current,
}: {
  message: Pick<ChatMessage, "role" | "text"> & Partial<ChatMessage>;
  onOpen?: (screen: StepScreen) => void;
  current?: StepScreen;
}) {
  const [own, setOwn] = useState(false);
  const parts = message.text.split(/```[^\n]*\n?/);
  return (
    <Message from={message.role}>
      <Message.Content>
        <Message.Bubble>
          <Message.BubbleContent>
            {message.role === "user" ? (
              <p translate="no" className="whitespace-pre-wrap">{own && message.original ? message.original : message.text}</p>
            ) : (
              <div className="flex flex-col gap-2 select-text">
                {parts.map((part, i) =>
                  i % 2 ? (
                    <Code key={i} text={part.replace(/\n$/, "")} />
                  ) : (
                    <Markdown key={i} text={part} />
                  ),
                )}
              </div>
            )}
          </Message.BubbleContent>
        </Message.Bubble>
        {message.original && (
          <Button size="sm" variant="ghost" className="self-end text-xs text-muted-foreground" onClick={() => setOwn((o) => !o)}>
            {own ? "Show the English" : "Show what I wrote"}
          </Button>
        )}
        {message.actions && <Actions list={message.actions} onOpen={onOpen} current={current} />}
        {message.stopped && <Badge variant="secondary">Stopped</Badge>}
      </Message.Content>
    </Message>
  );
}

/** One piece of a fix: removed words struck through, added words highlighted. */
function Change({ piece }: { piece: Piece }) {
  if (piece.kind === "same") return <span translate="no">{piece.text}</span>;
  return piece.kind === "removed" ? (
    <del translate="no" className="text-destructive">{piece.text}</del>
  ) : (
    <ins translate="no" className="rounded bg-success/15 text-success no-underline">{piece.text}</ins>
  );
}

/**
 * What an answer did in the app. A step's action is a card that opens that step on the stage
 * (unless the stage already shows it); the same action repeated in a row is one line with a count.
 */
function Actions({
  list,
  onOpen,
  current,
}: {
  list: string[];
  onOpen?: (screen: StepScreen) => void;
  current?: StepScreen;
}) {
  const grouped: { action: string; times: number }[] = [];
  for (const action of list) {
    const last = grouped[grouped.length - 1];
    if (last?.action === action) last.times++;
    else grouped.push({ action, times: 1 });
  }
  return grouped.map(({ action, times }, i) => {
    const failed = action.startsWith("Not allowed") || action.endsWith("(failed)");
    const card = failed ? undefined : cardFor(action);
    return (
      <div key={i} className={card ? "flex items-center gap-2 rounded-xl border p-2.5" : "flex items-center gap-2"}>
        {failed ? (
          <XIcon className="size-3.5 shrink-0 text-warning" />
        ) : (
          <CheckIcon className="size-3.5 shrink-0 text-success" />
        )}
        <span className={card ? "min-w-0 flex-1 text-sm" : "text-xs text-muted-foreground"}>
          {action}
          {times > 1 && ` ×${times}`}
        </span>
        {card && onOpen && card !== current && (
          <Button size="sm" variant="outline" onClick={() => onOpen(card)}>
            Open
          </Button>
        )}
      </div>
    );
  });
}

/** The model's question: one button per choice; the message box takes any other answer. */
function Choices({ ask }: { ask: Ask }) {
  return (
    <Card>
      <Card.Header>
        <Card.Title className="text-base"><span translate="no">{ask.question}</span></Card.Title>
      </Card.Header>
      <Card.Content className="flex flex-col gap-2">
        {ask.options.map((option, i) => (
          <Button
            key={i}
            variant="outline"
            className="h-auto justify-start py-2 text-left whitespace-normal"
            onClick={() => reply(ask, option)}
          >
            <span translate="no">{option}</span>
          </Button>
        ))}
      </Card.Content>
    </Card>
  );
}

/** A tool waiting to change something. */
function Question({ permission }: { permission: Permission }) {
  return (
    <Card>
      <Card.Header>
        <Card.Title>{permission.title}?</Card.Title>
        <Card.Description>
          {permission.everyTime
            ? "Check every look: this approval is yours, and it is asked every time."
            : "Allowing covers this action for the rest of the conversation."}
        </Card.Description>
      </Card.Header>
      <Card.Content className="flex flex-col gap-3">
        <ul className="max-h-64 overflow-y-auto text-xs select-text">
          {permission.lines.map((line, i) => (
            <li key={i} className="py-0.5 break-words">
              {line}
            </li>
          ))}
        </ul>
        <div className="flex gap-2">
          <Button size="sm" onClick={() => decide(permission, true)}>
            Allow
          </Button>
          <Button size="sm" variant="outline" onClick={() => decide(permission, false)}>
            Don't allow
          </Button>
        </div>
      </Card.Content>
    </Card>
  );
}

function Code({ text }: { text: string }) {
  const [copied, setCopied] = useState(false);
  return (
    <div className="overflow-hidden rounded-lg border">
      <div className="flex justify-end border-b px-1">
        <Button
          size="sm"
          variant="ghost"
          onClick={() =>
            navigator.clipboard.writeText(text).then(
              () => setCopied(true),
              () => setCopied(false), // the text is selectable
            )
          }
        >
          {copied ? <CheckIcon /> : <CopyIcon />}
          {copied ? "Copied" : "Copy"}
        </Button>
      </div>
      <pre className="max-h-64 overflow-auto p-3 text-xs whitespace-pre-wrap">{text}</pre>
    </div>
  );
}

/** Install and sign in, one card per tool. */
function Setup({
  tools,
  onChanged,
  onOff,
  onClose,
}: {
  tools: ToolStatus[];
  onChanged: () => Promise<void>;
  onOff: () => void;
  onClose?: () => void;
}) {
  const [running, setRunning] = useState<{ tool: CliTool; what: "install" | "sign-in" } | null>(null);
  const [seconds, setSeconds] = useState(0);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    if (!running) return;
    setSeconds(0);
    const timer = setInterval(() => setSeconds((s) => s + 1), 1000);
    return () => clearInterval(timer);
  }, [running]);

  const run = (tool: CliTool, what: "install" | "sign-in") => {
    setError(null);
    setRunning({ tool, what });
    (what === "install" ? chatInstall(tool) : chatSignIn(tool))
      .catch((e) => setError(String(e)))
      .finally(() => {
        setRunning(null);
        void onChanged();
      });
  };

  return (
    <div className="mt-auto flex flex-col gap-3">
      {tools.map((t) => (
        <Card key={t.id}>
          <Card.Header>
            <Card.Title>{NAMES[t.id]}</Card.Title>
            <Card.Description>
              {running?.tool === t.id
                ? running.what === "install"
                  ? `Installing… ${seconds} s`
                  : `Finish signing in on the page that opened in your browser. Waiting… ${seconds} s`
                : t.id === "local"
                  ? t.installed
                    ? "Running on this computer. Nothing you write leaves it."
                    : "No model server found. Start Ollama or LM Studio with a model loaded, then check again."
                : !t.installed
                  ? t.canInstall
                    ? "Not installed. Takeforge runs the provider's official installer."
                    : "Not installed. Install it from the provider's website, then check again."
                  : t.signIn === "signedOut"
                    ? "Installed, not signed in."
                    : t.signIn === "signedIn"
                      ? "Signed in."
                      : "Installed. It did not say whether it is signed in."}
              {t.id === "antigravity" && " Google may use conversations to improve its products unless you turn that off in Antigravity."}
            </Card.Description>
          </Card.Header>
          <Card.Content className="flex gap-2">
            {running?.tool === t.id ? (
              <Button size="sm" variant="outline" onClick={() => void chatCancelSetup()}>
                Cancel
              </Button>
            ) : (
              <>
                {!t.installed && t.canInstall && (
                  <Button size="sm" disabled={running !== null} onClick={() => run(t.id, "install")}>
                    Install
                  </Button>
                )}
                {t.installed && t.signIn !== "signedIn" && (
                  <Button size="sm" disabled={running !== null} onClick={() => run(t.id, "sign-in")}>
                    Sign in
                  </Button>
                )}
              </>
            )}
          </Card.Content>
        </Card>
      ))}
      {error && <p className="text-destructive">{error}</p>}
      <div className="flex gap-2">
        <Button size="sm" variant="outline" disabled={running !== null} onClick={() => void onChanged()}>
          Check again
        </Button>
        {onClose && (
          <Button size="sm" variant="ghost" onClick={onClose}>
            Back to the conversation
          </Button>
        )}
        <Button size="sm" variant="ghost" className="ml-auto" disabled={running !== null} onClick={onOff}>
          Turn off
        </Button>
      </div>
    </div>
  );
}
