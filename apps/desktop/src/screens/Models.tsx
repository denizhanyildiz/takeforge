/**
 * Settings → Models (TF-00065, prototype approved by the user). Who does each job when a Short is
 * written, when the reviewer runs, the token and cost limits per run with the prices the user
 * enters for paid models (TF-00148; ADR-0011 never guesses a price), and the channel's look. Choices are
 * kept in `project.toml` by Rust and take effect on the next run, so nothing restarts.
 *
 * Models are listed and tested only when the page opens or "Test" is pressed, never on a timer.
 * A key is never read here: Rust uses it to ask the provider and returns only the answer.
 */
import { useEffect, useMemo, useRef, useState } from "react";
import { PlayIcon, SquareIcon, XIcon } from "lucide-react";
import { Badge } from "@/components/panelui/badge";
import { Button } from "@/components/panelui/button";
import { Frame } from "@/components/panelui/frame";
import { Input } from "@/components/panelui/input";
import { Select } from "@/components/panelui/select";
import { Spinner } from "@/components/panelui/spinner";
import { Textarea } from "@/components/panelui/textarea";
import { ErrorText } from "@/components/ScreenHeader";
import {
  modelsGet,
  modelsSave,
  modelsTest,
  type ModelPrice,
  type ModelsView,
  type ProjectView,
  type RouteChoice,
  type RouteOption,
  type TestResult,
  type UsageView,
  usageGet,
  CANCELLED,
  cancelJob,
  voiceSample,
  fileUrl,
} from "@/lib/ipc";
import { runHeavy, takeFailure, useHeavyRun } from "@/lib/heavy";
import { VOICES, voiceName } from "@/lib/voices";

/** Descriptions in a row are single-line by default; these ones are sentences and must wrap. */
const WRAP =
  "in-data-[slot=frame-content]:overflow-visible in-data-[slot=frame-content]:text-clip in-data-[slot=frame-content]:whitespace-normal";

type Role = "drafter" | "reviewer" | "verifier";

const NONE = "none|";
const routeKey = (r: RouteChoice) => `${r.provider}|${r.model}`;
const fromKey = (k: string): RouteChoice => {
  const i = k.indexOf("|");
  return { provider: k.slice(0, i), model: k.slice(i + 1) };
};

const POLICIES: { id: ProjectView["reviewPolicy"]; title: string; text: string }[] = [
  {
    id: "when-lint-fails",
    title: "Only when the checks find a problem",
    text: "The usual choice. Saves tokens: most scenarios pass the free checks and skip the reviewer.",
  },
  { id: "always", title: "Every time", text: "The reviewer reads every scenario, even a clean one. Costs more." },
  { id: "never", title: "Never", text: "You edit by hand; the free checks still run and show their findings." },
];

/** Providers billed per token; the only ones a price can be entered for. */
const PRICED = ["anthropic", "openai", "gemini"];

/** Dollars typed by the user → millionths; "" → null, anything else unreadable → NaN. */
const toMicro = (text: string) => (text.trim() === "" ? null : Math.round(Number(text) * 1_000_000));
const toText = (micro: number | null | undefined) => (micro == null ? "" : String(micro / 1_000_000));
// A safe integer, so a typed "1e20" is refused here instead of reaching Rust as a float.
const valid = (micro: number | null): micro is number => micro !== null && Number.isSafeInteger(micro) && micro >= 0;

/** Hear the chosen voice say one line, before saving it. Recorded on this computer, then kept. */
function Listen({ voice, onError }: { voice: string; onError: (message: string | null) => void }) {
  const run = useHeavyRun();
  const audio = useRef<HTMLAudioElement | null>(null);
  /** The voice wanted now: a recording that ends after another was picked is not played. */
  const wanted = useRef<string | null>(voice);
  const [playing, setPlaying] = useState(false);
  const making = run?.kind === "voice-sample";

  const stop = () => {
    audio.current?.pause();
    audio.current = null;
    setPlaying(false);
  };
  useEffect(() => {
    wanted.current = voice;
    return () => {
      wanted.current = null;
      stop();
    };
  }, [voice]);

  // A recording that failed after this screen was closed, or opened again, still says why.
  useEffect(() => {
    if (making) return;
    const failure = takeFailure("", "voice-sample");
    if (failure) onError(failure);
  }, [making, onError]);

  const play = async () => {
    onError(null);
    try {
      const file = await runHeavy("", "voice-sample", () => voiceSample(voice), CANCELLED);
      if (wanted.current !== voice) return;
      const el = new Audio(fileUrl(file));
      audio.current = el;
      el.onended = stop;
      setPlaying(true);
      await el.play().catch(() => {
        if (audio.current !== el) return; // stopped before it began
        stop();
        onError("The sample could not be played. Try Listen again.");
      });
    } catch (e) {
      if (wanted.current === null) return; // left: shown when the screen opens again
      takeFailure("", "voice-sample");
      if (String(e) !== CANCELLED) onError(String(e));
    }
  };
  if (making)
    return (
      <Button size="sm" variant="outline" onClick={() => void cancelJob()}>
        <Spinner size="sm" />
        Preparing…
        <XIcon aria-label="Cancel" />
      </Button>
    );
  return (
    <Button size="sm" variant="outline" disabled={run !== null} onClick={() => (playing ? stop() : void play())}>
      {playing ? <SquareIcon /> : <PlayIcon />}
      {playing ? "Stop" : "Listen"}
    </Button>
  );
}

/** One paid model's prices. Both are needed before the price is kept; the fields keep what was
 * typed (the screen remounts them after Save and Discard). */
function PriceRow({
  route,
  price,
  onChange,
}: {
  route: RouteChoice;
  price: ModelPrice | undefined;
  onChange: (p: ModelPrice | null, problem: boolean) => void;
}) {
  const [text, setText] = useState({ input: toText(price?.input), output: toText(price?.output) });
  const set = (side: "input" | "output", value: string) => {
    const next = { ...text, [side]: value };
    setText(next);
    const a = toMicro(next.input);
    const b = toMicro(next.output);
    if (a === null && b === null) onChange(null, false);
    else if (valid(a) && valid(b)) onChange({ ...route, input: a, output: b }, false);
    else onChange(null, true);
  };
  const name = route.model || "default model";
  return (
    <Frame.Row className="flex-wrap">
      <Frame.Content className="min-w-48 flex-1 whitespace-normal">
        <Frame.Title>{name}</Frame.Title>
        <Frame.Description className={WRAP}>{route.provider} · US$ per million tokens, input and output</Frame.Description>
      </Frame.Content>
      <Frame.Actions>
        {(["input", "output"] as const).map((side) => (
          <Input
            key={side}
            inputMode="decimal"
            aria-label={`${side === "input" ? "Input" : "Output"} price for ${name}`}
            placeholder={side}
            className="w-28 text-right"
            value={text[side]}
            onChange={(e) => set(side, e.target.value)}
          />
        ))}
      </Frame.Actions>
    </Frame.Row>
  );
}

/** The choices for one role; a saved route that is not on the list stays visible as unavailable. */
function itemsFor(options: RouteOption[], current: RouteChoice | null, withNone: boolean) {
  const items = options.map((o) => ({
    value: routeKey(o),
    label: o.label,
    disabled: !o.available,
    note: o.note,
  }));
  if (current && !items.some((i) => i.value === routeKey(current))) {
    items.unshift({
      value: routeKey(current),
      label: `${current.provider}${current.model ? ` · ${current.model}` : ""} (not available now)`,
      disabled: false,
      note: null,
    });
  }
  return withNone ? [{ value: NONE, label: "None · skip the review", disabled: false, note: null }, ...items] : items;
}

function RoleRow({
  title,
  optional,
  text,
  role,
  value,
  options,
  withNone,
  test,
  onPick,
  onTest,
}: {
  title: string;
  optional?: boolean;
  text: string;
  role: Role;
  value: RouteChoice | null;
  options: RouteOption[];
  withNone?: boolean;
  test: { busy: boolean; result: TestResult | null } | undefined;
  onPick: (r: RouteChoice | null) => void;
  onTest: () => void;
}) {
  const items = useMemo(() => itemsFor(options, value, !!withNone), [options, value, withNone]);
  const current = value ? routeKey(value) : NONE;
  return (
    <Frame.Row className="flex-wrap">
      <Frame.Content className="min-w-48 flex-1 whitespace-normal">
        <Frame.Title>
          {title}
          {optional && <span className="font-normal text-muted-foreground"> · optional</span>}
        </Frame.Title>
        <Frame.Description className={WRAP}>{text}</Frame.Description>
      </Frame.Content>
      <Frame.Actions className="w-[26rem] max-w-full flex-wrap">
        <Select
          items={items.map((i) => ({ value: i.value, label: i.label }))}
          value={current}
          onValueChange={(v) => onPick(v === NONE ? null : fromKey(String(v)))}
        >
          <Select.Trigger aria-label={`Model for the ${title.toLowerCase()}`} className="min-w-72">
            <Select.Value />
          </Select.Trigger>
          <Select.Content>
            {items.map((i) => (
              <Select.Item key={i.value} value={i.value} disabled={i.disabled} description={i.note ?? undefined}>
                {i.label}
              </Select.Item>
            ))}
          </Select.Content>
        </Select>
        {test?.busy && <Spinner className="size-4" />}
        {test?.result && (
          <Badge
            variant={test.result.kind === "ok" ? "success" : test.result.kind === "info" ? "info" : "warning"}
            role="status"
            className="order-last h-auto max-w-full basis-full justify-start whitespace-normal break-words py-1 text-left leading-snug"
          >
            {test.result.message}
          </Badge>
        )}
        <Button
          size="sm"
          variant="outline"
          disabled={!value || test?.busy}
          aria-label={`Test the ${title.toLowerCase()}'s model`}
          data-role={role}
          onClick={onTest}
        >
          Test
        </Button>
      </Frame.Actions>
    </Frame.Row>
  );
}

export function Models({ onOpenKeys }: { onOpenKeys: () => void }) {
  const [view, setView] = useState<ModelsView | null>(null);
  const [saved, setSaved] = useState<ProjectView | null>(null);
  const [draft, setDraft] = useState<ProjectView | null>(null);
  const [tests, setTests] = useState<Partial<Record<Role, { busy: boolean; result: TestResult | null }>>>({});
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const [justSaved, setJustSaved] = useState(false);
  const [usage, setUsage] = useState<UsageView | null>(null);
  // Fields that hold text the user typed but that is not a valid amount yet (blocks Save).
  const [problems, setProblems] = useState<Set<string>>(new Set());
  // Bumped after Save and Discard so the money fields show the saved values again.
  const [epoch, setEpoch] = useState(0);

  useEffect(() => {
    usageGet().then(setUsage).catch(() => setUsage(null));
  }, []);

  useEffect(() => {
    let live = true;
    modelsGet()
      .then((v) => {
        if (!live) return;
        setView(v);
        setSaved(v.project);
        setDraft(v.project);
      })
      .catch((e) => live && setError(String(e)));
    return () => {
      live = false;
    };
  }, []);

  if (!view || !draft || !saved) {
    return (
      <>
        <h1 className="text-2xl font-semibold tracking-tight">Models</h1>
        {error ? (
          <ErrorText>{error}</ErrorText>
        ) : (
          <p className="flex items-center gap-2 text-sm text-muted-foreground">
            <Spinner className="size-4" /> Looking at the models you can use…
          </p>
        )}
      </>
    );
  }

  const problem = (field: string, bad: boolean) =>
    setProblems((now) => {
      const next = new Set(now);
      if (bad) next.add(field);
      else next.delete(field);
      return next;
    });
  const change = (patch: Partial<ProjectView>) => {
    setDraft({ ...draft, ...patch });
    setJustSaved(false);
  };
  const pick = (role: Role, r: RouteChoice | null) => {
    change({ [role]: r } as Partial<ProjectView>);
    setTests((t) => ({ ...t, [role]: undefined }));
    // The old model's half-typed price goes with its row; coming back starts the row clean.
    const old = draft[role];
    const elsewhere = (["drafter", "reviewer", "verifier"] as const).some(
      (o) => o !== role && draft[o] && old && routeKey(draft[o]) === routeKey(old),
    );
    if (old && !elsewhere) problem(routeKey(old), false);
  };
  const test = async (role: Role) => {
    const r = draft[role];
    if (!r) return;
    setTests((t) => ({ ...t, [role]: { busy: true, result: null } }));
    try {
      const result = await modelsTest(r.provider, r.model);
      setTests((t) => ({ ...t, [role]: { busy: false, result } }));
    } catch (e) {
      setTests((t) => ({ ...t, [role]: { busy: false, result: { kind: "warning", message: String(e) } } }));
    }
  };
  const save = async () => {
    setSaving(true);
    setError(null);
    try {
      const next = await modelsSave(draft);
      setSaved(next);
      setDraft(next);
      setJustSaved(true);
      setEpoch((e) => e + 1);
    } catch (e) {
      setError(String(e));
    } finally {
      setSaving(false);
    }
  };

  const handsText = draft.hands || view.defaultHands;
  const setText = draft.set || view.defaultSet;
  const voice = draft.voice || "af_bella";
  const row = (role: Role) => ({ role, test: tests[role], options: view.options });
  // Each paid model in use once, in role order.
  const paid = [draft.drafter, draft.reviewer, draft.verifier].filter(
    (r, i, all): r is RouteChoice =>
      !!r && PRICED.includes(r.provider) && all.findIndex((o) => o && routeKey(o) === routeKey(r)) === i,
  );
  const priceOf = (r: RouteChoice) => draft.prices.find((p) => routeKey(p) === routeKey(r));
  const setPrice = (r: RouteChoice, p: ModelPrice | null, bad: boolean) => {
    change({ prices: [...draft.prices.filter((o) => routeKey(o) !== routeKey(r)), ...(p ? [p] : [])] });
    problem(routeKey(r), bad);
  };
  const setCap = (text: string) => {
    const micro = toMicro(text);
    const ok = micro === null || (valid(micro) && micro > 0);
    if (ok) change({ costCapMicroUsd: micro });
    problem("cap", !ok);
  };
  const capped = draft.costCapMicroUsd !== null;
  const unpriced = paid.filter((r) => !priceOf(r)).map((r) => r.model || r.provider);
  // Only fields still on screen block Save: a price row goes away when its role picks another model.
  const blocked = [...problems].some((f) => f === "cap" || paid.some((r) => routeKey(r) === f));
  const dirty = JSON.stringify(draft) !== JSON.stringify(saved) || blocked;

  return (
    <>
      <div>
        <h1 className="text-2xl font-semibold tracking-tight">Models</h1>
        <p className="mt-1 max-w-xl text-sm text-muted-foreground">
          Choose which model does each job when Takeforge writes a Short. Keys and sign-ins are set up on the other pages;
          here you only pick who does what.{" "}
          <button type="button" className="underline underline-offset-2" onClick={onOpenKeys}>
            Open API keys
          </button>
        </p>
      </div>

      <Frame>
        <Frame.Header>
          <Frame.Title>Who does what</Frame.Title>
        </Frame.Header>
        <Frame.Panel>
          <RoleRow
            {...row("drafter")}
            title="Writer"
            text="Writes the scenario: title, narration and one video prompt per scene."
            value={draft.drafter}
            onPick={(r) => r && pick("drafter", r)}
            onTest={() => test("drafter")}
          />
          <RoleRow
            {...row("reviewer")}
            title="Reviewer"
            optional
            withNone
            text="Fixes wording that the checks flag. Sends only the scenario and the findings, never your files."
            value={draft.reviewer}
            onPick={(r) => pick("reviewer", r)}
            onTest={() => test("reviewer")}
          />
          <RoleRow
            {...row("verifier")}
            title="Fact checker"
            text="Checks that the method is the standard one and in the right order. The copy-and-paste route lets you use your own chat app."
            value={draft.verifier}
            onPick={(r) => r && pick("verifier", r)}
            onTest={() => test("verifier")}
          />
        </Frame.Panel>
      </Frame>

      <Frame>
        <Frame.Header>
          <Frame.Title>When the reviewer runs</Frame.Title>
        </Frame.Header>
        <Frame.Panel>
          <fieldset className="contents">
            <legend className="sr-only">When the reviewer runs</legend>
            {POLICIES.map((p) => (
              <Frame.Row key={p.id} render={<label className="cursor-pointer" />}>
                <input
                  type="radio"
                  name="review-policy"
                  className="size-4 accent-primary"
                  checked={draft.reviewPolicy === p.id}
                  onChange={() => change({ reviewPolicy: p.id })}
                />
                <Frame.Content className="whitespace-normal">
                  <Frame.Title>{p.title}</Frame.Title>
                  <Frame.Description className={WRAP}>{p.text}</Frame.Description>
                </Frame.Content>
              </Frame.Row>
            ))}
          </fieldset>
          {!draft.reviewer && draft.reviewPolicy !== "never" && (
            <Frame.Row role="status">
              <Frame.Content className="whitespace-normal">
                <Frame.Description className={`${WRAP} text-warning`}>
                  No reviewer is chosen above, so this step will be skipped. Pick a reviewer to use it.
                </Frame.Description>
              </Frame.Content>
            </Frame.Row>
          )}
        </Frame.Panel>
      </Frame>

      <Frame>
        <Frame.Header>
          <Frame.Title>Limit per Short</Frame.Title>
        </Frame.Header>
        <Frame.Panel>
          <Frame.Row>
            <Frame.Content className="whitespace-normal">
              <Frame.Title>Tokens per run</Frame.Title>
              <Frame.Description className={WRAP}>
                A run stops with a clear message when it reaches this. Steps already finished are kept, and a repeated
                step costs nothing.
              </Frame.Description>
            </Frame.Content>
            <Frame.Actions>
              <Input
                type="number"
                min={1000}
                step={1000}
                aria-label="Tokens per run"
                className="w-32 text-right"
                value={draft.tokensPerRun}
                onChange={(e) => change({ tokensPerRun: Number(e.target.value) || 0 })}
              />
            </Frame.Actions>
          </Frame.Row>
          <Frame.Row>
            <Frame.Content className="whitespace-normal">
              <Frame.Title>Cost per run</Frame.Title>
              <Frame.Description className={WRAP}>
                In US dollars; leave empty for no cost limit. Counted from the prices below, so a model without a price,
                your own plan and local models are not counted.
              </Frame.Description>
            </Frame.Content>
            <Frame.Actions>
              <Input
                key={epoch}
                inputMode="decimal"
                aria-label="Cost per run in US dollars"
                placeholder="no limit"
                className="w-32 text-right"
                defaultValue={toText(draft.costCapMicroUsd)}
                onChange={(e) => setCap(e.target.value)}
              />
            </Frame.Actions>
          </Frame.Row>
          {paid.map((r) => (
            <PriceRow key={`${routeKey(r)}|${epoch}`} route={r} price={priceOf(r)} onChange={(p, bad) => setPrice(r, p, bad)} />
          ))}
          {paid.length > 0 && (
            <Frame.Row role="status">
              <Frame.Content className="whitespace-normal">
                <Frame.Description className={`${WRAP} ${capped && unpriced.length ? "text-warning" : ""}`}>
                  {capped && unpriced.length
                    ? `No price for ${unpriced.join(", ")}, so the cost limit does not count it. Copy the prices from the provider's price page.`
                    : "Copy the prices from the provider's price page. Takeforge never guesses a price."}
                </Frame.Description>
              </Frame.Content>
            </Frame.Row>
          )}
        </Frame.Panel>
      </Frame>

      <Frame>
        <Frame.Header>
          <Frame.Title>Usage</Frame.Title>
        </Frame.Header>
        <Frame.Panel>
          {!usage || (usage.models.length === 0 && usage.runs.length === 0) ? (
            <Frame.Row>
              <Frame.Content className="whitespace-normal">
                <Frame.Description className={WRAP}>Nothing used yet. Tokens appear here after the first run.</Frame.Description>
              </Frame.Content>
            </Frame.Row>
          ) : (
            <>
              {usage.models.map((m) => (
                <Frame.Row key={`${m.provider}|${m.model}`}>
                  <Frame.Content className="whitespace-normal">
                    <Frame.Title>{m.model}</Frame.Title>
                    <Frame.Description className={WRAP}>
                      {m.provider} · {m.calls} calls
                    </Frame.Description>
                  </Frame.Content>
                  <Frame.Actions>
                    <span className="text-sm tabular-nums">
                      {m.tokens.toLocaleString()} tokens
                      {m.costUsd !== null ? ` · $${m.costUsd.toFixed(4)}` : ""}
                    </span>
                  </Frame.Actions>
                </Frame.Row>
              ))}
              {usage.runs.map((r) => (
                <Frame.Row key={r.run}>
                  <Frame.Content className="whitespace-normal">
                    <Frame.Title>{r.run}</Frame.Title>
                    <Frame.Description className={WRAP}>
                      {new Date(r.at * 1000).toLocaleString()}
                      {r.cacheHits > 0 ? ` · ${r.cacheHits} answered from the cache` : ""}
                    </Frame.Description>
                  </Frame.Content>
                  <Frame.Actions>
                    <span className="text-sm tabular-nums">
                      {r.tokens.toLocaleString()} tokens
                      {r.costUsd !== null ? ` · $${r.costUsd.toFixed(4)}` : ""}
                    </span>
                  </Frame.Actions>
                </Frame.Row>
              ))}
            </>
          )}
        </Frame.Panel>
      </Frame>

      <Frame>
        <Frame.Header>
          <Frame.Title>Your channel</Frame.Title>
        </Frame.Header>
        <Frame.Panel>
          <Frame.Row>
            <Frame.Content className="whitespace-normal">
              <Frame.Title>Narration voice</Frame.Title>
              <Frame.Description className={WRAP}>Used when the voice is recorded. The very first time, the voice model is fetched (about 330 MB); after that it takes seconds.</Frame.Description>
            </Frame.Content>
            <Frame.Actions>
              <Listen voice={voice} onError={setError} />
              <Select items={VOICES.some((v) => v.value === voice) ? VOICES : [...VOICES, { value: voice, label: voiceName(voice) }]} value={voice} onValueChange={(v) => change({ voice: String(v) })}>
                <Select.Trigger aria-label="Narration voice" className="min-w-48">
                  <Select.Value />
                </Select.Trigger>
                <Select.Content>
                  {VOICES.map((v) => (
                    <Select.Item key={v.value} value={v.value}>
                      {v.label}
                    </Select.Item>
                  ))}
                </Select.Content>
              </Select>
            </Frame.Actions>
          </Frame.Row>
          <Frame.Row className="flex-wrap items-start">
            <Frame.Content className="whitespace-normal">
              <Frame.Title>Presenter hands</Frame.Title>
              <Frame.Description className={WRAP}>
                Every clip that shows hands uses exactly this description, so the person never changes between scenes.
              </Frame.Description>
            </Frame.Content>
            <div className="flex min-w-72 flex-1 flex-col gap-2 sm:basis-96">
              <Textarea
                rows={3}
                aria-label="Presenter hands"
                value={handsText}
                onChange={(e) => change({ hands: e.target.value === view.defaultHands ? "" : e.target.value })}
              />
              <div className="flex items-center justify-between gap-2 text-xs text-muted-foreground">
                <span>{draft.hands ? "Your own description is used." : "The default is used."}</span>
                <Button size="sm" variant="outline" disabled={!draft.hands} onClick={() => change({ hands: "" })}>
                  Use the default
                </Button>
              </div>
            </div>
          </Frame.Row>
          <Frame.Row className="flex-wrap items-start">
            <Frame.Content className="whitespace-normal">
              <Frame.Title>Location and light</Frame.Title>
              <Frame.Description className={WRAP}>Used when a video does not describe its own place.</Frame.Description>
            </Frame.Content>
            <div className="flex min-w-72 flex-1 flex-col gap-2 sm:basis-96">
              <Textarea
                rows={3}
                aria-label="Location and light"
                value={setText}
                onChange={(e) => change({ set: e.target.value === view.defaultSet ? "" : e.target.value })}
              />
              <div className="flex items-center justify-between gap-2 text-xs text-muted-foreground">
                <span>{draft.set ? "Your own description is used." : "The default is used."}</span>
                <Button size="sm" variant="outline" disabled={!draft.set} onClick={() => change({ set: "" })}>
                  Use the default
                </Button>
              </div>
            </div>
          </Frame.Row>
        </Frame.Panel>
      </Frame>

      <div className="sticky bottom-0 -mx-8 -mb-6 flex flex-wrap items-center justify-end gap-3 border-t bg-background px-8 py-3">
        <span
          aria-live="polite"
          className="mr-auto max-h-24 min-w-0 flex-1 basis-64 overflow-y-auto break-words text-sm text-muted-foreground"
        >
          {error ? (
            <ErrorText>{error}</ErrorText>
          ) : blocked ? (
            <ErrorText>Enter amounts as dollars, e.g. 3 or 0.25, and both prices of a model.</ErrorText>
          ) : dirty ? (
            "You have unsaved changes."
          ) : justSaved ? (
            "Saved. The next run uses these choices; no restart needed."
          ) : (
            "Nothing changed."
          )}
        </span>
        <Button variant="outline" disabled={!dirty || saving} onClick={() => (setDraft(saved), setJustSaved(false), setError(null), setProblems(new Set()), setEpoch((e) => e + 1))}>
          Discard changes
        </Button>
        <Button disabled={!dirty || blocked} loading={saving} onClick={save}>
          Save
        </Button>
      </div>
    </>
  );
}
