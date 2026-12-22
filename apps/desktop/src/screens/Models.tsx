/**
 * Settings → Models (TF-00065, prototype approved by the user). Who does each job when a Short is
 * written, when the reviewer runs, the token limit per run, and the channel's look. Choices are
 * kept in `project.toml` by Rust and take effect on the next run, so nothing restarts.
 *
 * Models are listed and tested only when the page opens or "Test" is pressed, never on a timer.
 * A key is never read here: Rust uses it to ask the provider and returns only the answer.
 */
import { useEffect, useMemo, useState } from "react";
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
  type ModelsView,
  type ProjectView,
  type RouteChoice,
  type RouteOption,
  type TestResult,
  type UsageView,
  usageGet,
} from "@/lib/ipc";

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

const VOICES = [
  { value: "af_bella", label: "Bella (female)" },
  { value: "am_michael", label: "Michael (male)" },
];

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

  const dirty = JSON.stringify(draft) !== JSON.stringify(saved);
  const change = (patch: Partial<ProjectView>) => {
    setDraft({ ...draft, ...patch });
    setJustSaved(false);
  };
  const pick = (role: Role, r: RouteChoice | null) => {
    change({ [role]: r } as Partial<ProjectView>);
    setTests((t) => ({ ...t, [role]: undefined }));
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
                    <span className="text-sm tabular-nums">{r.tokens.toLocaleString()} tokens</span>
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
              <Frame.Description className={WRAP}>Used when the voice is recorded.</Frame.Description>
            </Frame.Content>
            <Frame.Actions>
              <Select items={VOICES} value={voice} onValueChange={(v) => change({ voice: String(v) })}>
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
          ) : dirty ? (
            "You have unsaved changes."
          ) : justSaved ? (
            "Saved. The next run uses these choices; no restart needed."
          ) : (
            "Nothing changed."
          )}
        </span>
        <Button variant="outline" disabled={!dirty || saving} onClick={() => (setDraft(saved), setJustSaved(false), setError(null))}>
          Discard changes
        </Button>
        <Button disabled={!dirty} loading={saving} onClick={save}>
          Save
        </Button>
      </div>
    </>
  );
}
