/**
 * Screen 2 — Scenario, manual hand-off. Step 1 copies the full writing prompt (legacy rules +
 * topic + exact JSON shape) for the user's own Claude/ChatGPT/Gemini chat; step 2 takes the pasted
 * reply, which the worker validates against the legacy schema and saves as `scenario.json` (the
 * previous file is kept as `scenario.prev.json`).
 */
import { dateLocale } from "@/i18n";
import { useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { ArrowRightIcon, CheckIcon, CopyIcon, PlayIcon, SparklesIcon } from "lucide-react";
import { Badge } from "@/components/panelui/badge";
import { Button } from "@/components/panelui/button";
import { Card } from "@/components/panelui/card";
import { Spinner } from "@/components/panelui/spinner";
import { Textarea } from "@/components/panelui/textarea";
import { RouteSelect } from "@/components/RouteSelect";
import { ErrorText, ScreenHeader } from "@/components/ScreenHeader";
import {
  dropReviewEdit,
  editPlace,
  modelsGet,
  modelsSave,
  savedScenario,
  saveScenario,
  scenarioPrompt,
  writeScenario,
  writeStop,
  writeUnfinished,
  type ModelsView,
  type ReviewEdit,
  type RouteChoice,
  type SavedScenario,
} from "@/lib/ipc";

/** What the user reads while a step of the write runs. */
const STEP_LABEL: Record<string, string> = {
  topic_check: "Checking the topic…",
  draft: "Writing the scenario…",
  lint: "Checking the lines…",
  review: "Reviewing the wording…",
  verify: "Checking the facts…",
  repair: "Correcting the facts…",
  verify_again: "Checking the facts again…",
  brief: "Preparing the clip brief…",
};

interface Props {
  job: string;
  title: string;
  onBack: () => void;
  onSaved: (title: string) => void;
  onNext: () => void;
}

export function Scenario({ job, title, onBack, onSaved, onNext }: Props) {
  const [prompt, setPrompt] = useState<string | null>(null);
  const [promptError, setPromptError] = useState<string | null>(null);
  const [showPrompt, setShowPrompt] = useState(false);
  const [copied, setCopied] = useState(false);
  const [reply, setReply] = useState("");
  const [saving, setSaving] = useState(false);
  const [saveError, setSaveError] = useState<string | null>(null);
  const [saved, setSaved] = useState<SavedScenario | null>(null);
  const [writing, setWriting] = useState<string | null>(null);
  /** Another writer model is being saved: writing now could still use the old one. */
  const [changing, setChanging] = useState(false);
  const [writeError, setWriteError] = useState<string | null>(null);
  const [written, setWritten] = useState<{ tokens: number } | null>(null);
  // The reviewer's edits of the last write that can still be dropped (kept in the job folder, so
  // they come back when the screen opens again), and which of them the user dropped here.
  const [edits, setEdits] = useState<ReviewEdit[]>([]);
  const [dropped, setDropped] = useState<Set<string>>(new Set());
  const [dropping, setDropping] = useState<string | null>(null);
  const [dropError, setDropError] = useState<string | null>(null);
  const promptBox = useRef<HTMLTextAreaElement>(null);
  // Set when copying failed: select the prompt once React has rendered its box (an animation
  // frame right after `setShowPrompt` can run before the commit).
  const [selectPrompt, setSelectPrompt] = useState(false);
  useEffect(() => {
    if (selectPrompt && promptBox.current) {
      promptBox.current.select();
      setSelectPrompt(false);
    }
  }, [selectPrompt, showPrompt]);

  // The screen is keyed by job in App, so this runs once per job. A scenario saved earlier (by the
  // conversation, or before a restart) is shown at once, so there is something to read.
  const [earlier, setEarlier] = useState(false);
  useEffect(() => {
    let live = true;
    savedScenario(job)
      .then((r) => {
        if (live && r.scenario) {
          setSaved((now) => now ?? { ...r, scenario: r.scenario as SavedScenario["scenario"] });
          setEdits((now) => (now.length ? now : r.edits));
          setEarlier(true);
        }
      })
      .catch(() => undefined); // the paste steps below still work
    scenarioPrompt(job)
      .then((r) => live && setPrompt(r.prompt))
      .catch((e) => live && setPromptError(String(e)));
    return () => {
      live = false;
    };
  }, [job]);

  async function copyPrompt() {
    if (!prompt) return;
    try {
      await navigator.clipboard.writeText(prompt);
      setCopied(true);
    } catch {
      // Clipboard API refused: show and select the text so the user can press Cmd/Ctrl+C.
      setShowPrompt(true);
      setCopied(false);
      setPromptError("Copying was blocked — the prompt is selected below; press Cmd/Ctrl+C.");
      setSelectPrompt(true);
    }
  }

  // A write that was stopped, failed or cut off by closing the app can go on; read again after each.
  const [unfinished, setUnfinished] = useState(false);
  useEffect(() => {
    if (writing !== null) return;
    let live = true;
    writeUnfinished(job).then(
      (yes) => live && setUnfinished(yes),
      () => live && setUnfinished(false),
    );
    return () => {
      live = false;
    };
  }, [writing === null, job]);

  // Which step the write is on; only this job's events count, and nothing listens when idle.
  useEffect(() => {
    if (writing === null) return;
    let off: (() => void) | undefined;
    let live = true;
    listen<{ job: string; step: string }>("write-progress", (e) => {
      if (e.payload.job === job || e.payload.job.endsWith(job)) setWriting(e.payload.step);
    }).then((un) => (live ? (off = un) : un()));
    return () => {
      live = false;
      off?.();
    };
  }, [writing === null, job]);

  async function write(resume: boolean) {
    setWriting("topic_check");
    setWriteError(null);
    setWritten(null);
    setEdits([]);
    setDropped(new Set());
    setDropError(null);
    try {
      const result = await writeScenario(job, resume);
      setSaved(result);
      setEarlier(false);
      setWritten({ tokens: result.tokens });
      setEdits(result.edits);
      if (result.scenario.title) onSaved(result.scenario.title);
    } catch (e) {
      setWriteError(String(e));
    } finally {
      setWriting(null);
    }
  }

  async function drop(edit: ReviewEdit) {
    setDropping(edit.path);
    setDropError(null);
    try {
      const result = await dropReviewEdit(job, edit);
      setSaved(result);
      setDropped((now) => new Set(now).add(edit.path));
      // Saving clears the cast approval, so the stage's step must be read again.
      onSaved(result.scenario.title ?? title);
    } catch (e) {
      setDropError(String(e));
    } finally {
      setDropping(null);
    }
  }

  async function validateAndSave() {
    setSaving(true);
    setSaveError(null);
    setSaved(null);
    setEdits([]);
    try {
      const result = await saveScenario(job, reply);
      setSaved(result);
      setEarlier(false);
      setUnfinished(false);
      if (result.scenario.title) onSaved(result.scenario.title);
    } catch (e) {
      setSaveError(String(e));
    } finally {
      setSaving(false);
    }
  }

  const blocking = saved?.slop.filter((f) => f.severity === "block") ?? [];

  return (
    <section className="mx-auto flex max-w-3xl flex-col gap-5">
      <ScreenHeader title="Scenario" subtitle={title} back={{ label: "Library", onClick: onBack }} />

      {saved && (
        <Card aria-live="polite">
          <Card.Header>
            <Card.Title>{earlier ? "Saved scenario" : "Saved"}: {saved.scenario.title || "Untitled"}</Card.Title>
            <Card.Description>{saved.scenario.scenes.length} scenes + outro</Card.Description>
            <Card.Action>
              <Badge variant={blocking.length ? "destructive" : "success"} dot>
                {blocking.length ? `${blocking.length} blocking` : "Valid"}
              </Badge>
            </Card.Action>
          </Card.Header>
          <Card.Content className="flex flex-col gap-4 text-sm">
            {saved.topic_warning && <p className="text-warning">{saved.topic_warning}</p>}
            {!!saved.scenario.verified_steps?.steps?.length && (
              <div>
                <p className="mb-1 text-muted-foreground">Verified steps</p>
                <ol className="list-decimal space-y-1 pl-5">
                  {saved.scenario.verified_steps.steps.map((step, i) => (
                    <li key={i} translate="no">{step}</li>
                  ))}
                </ol>
              </div>
            )}
            <div>
              <p className="mb-1 text-muted-foreground">Scenes</p>
              <ol className="list-decimal space-y-1 pl-5">
                {saved.scenario.scenes.map((scene, i) => (
                  <li key={i} translate="no">{scene.narration}</li>
                ))}
              </ol>
            </div>
            {edits.length > 0 && (
              <div>
                <p className="mb-1 text-muted-foreground">Reviewer's edits</p>
                <p className="mb-2 text-xs text-muted-foreground">
                  These are in the saved scenario. Drop one to keep the writer's line instead; the fact check
                  read the reviewer's version, so write it again if you are unsure.
                </p>
                <ul className="space-y-3">
                  {edits.map((edit) => {
                    const gone = dropped.has(edit.path);
                    return (
                      <li key={edit.path} className="flex items-start gap-3 rounded-lg border p-3">
                        <div className="min-w-0 flex-1 space-y-1">
                          <p className="text-xs font-medium text-muted-foreground">{editPlace(edit.path)}</p>
                          <p translate="no" className={gone ? "" : "text-muted-foreground line-through"}>{edit.before}</p>
                          <p translate="no" className={gone ? "text-muted-foreground line-through" : ""}>{edit.after}</p>
                          {edit.reason && <p className="text-xs text-muted-foreground">{edit.reason}</p>}
                        </div>
                        {gone ? (
                          <Badge size="sm" variant="secondary">
                            Dropped
                          </Badge>
                        ) : (
                          <Button
                            size="sm"
                            variant="outline"
                            loading={dropping === edit.path}
                            disabled={dropping !== null}
                            onClick={() => void drop(edit)}
                          >
                            Drop
                          </Button>
                        )}
                      </li>
                    );
                  })}
                </ul>
                {dropError && <ErrorText>{dropError}</ErrorText>}
              </div>
            )}
            {saved.slop.length || saved.realism.length ? (
              <div>
                <p className="mb-1 text-muted-foreground">Findings</p>
                {blocking.length > 0 && (
                  <ErrorText>
                    {blocking.length} blocking finding{blocking.length > 1 ? "s" : ""}: ask the chat to rewrite
                    those lines and paste the reply again.
                  </ErrorText>
                )}
                <ul className="mt-2 space-y-2">
                  {saved.slop.map((f, i) => (
                    <li key={`s${i}`} className="flex gap-2">
                      <Badge size="sm" variant={f.severity === "block" ? "destructive" : "warning"}>
                        {f.severity}
                      </Badge>
                      <span>
                        <b>{f.where}</b>: {f.message}
                      </span>
                    </li>
                  ))}
                  {saved.realism.map((f, i) => (
                    <li key={`r${i}`} className="flex gap-2">
                      <Badge size="sm" variant="info">
                        video
                      </Badge>
                      <span>
                        <b>{f.where}</b>: {f.message}
                      </span>
                    </li>
                  ))}
                </ul>
              </div>
            ) : (
              <p className="text-success">No findings.</p>
            )}
          </Card.Content>
          <Card.Footer variant="panel">
            <Button onClick={onNext}>
              Continue to quality report
              <ArrowRightIcon />
            </Button>
          </Card.Footer>
        </Card>
      )}
      <Card>
        <Card.Header>
          <Card.Title>{saved ? "Write it again" : "Write the scenario"}</Card.Title>
          <Card.Description>
            Takeforge writes it with the model below, checks the lines, and saves it.
            Or copy and paste with your own chat below.
          </Card.Description>
        </Card.Header>
        <Card.Content className="flex flex-col gap-3">
          <div className="flex flex-wrap items-center gap-3" aria-live="polite">
            {unfinished && (
              <Button onClick={() => void write(true)} disabled={writing !== null || changing}>
                <PlayIcon />
                Continue writing
              </Button>
            )}
            <Button
              variant={unfinished ? "outline" : undefined}
              onClick={() => void write(false)}
              disabled={writing !== null || changing}
            >
              <SparklesIcon />
              {unfinished ? "Start over" : saved ? "Write it again" : "Write the scenario"}
            </Button>
            {writing !== null && (
              <>
                <Spinner className="size-4" />
                <span className="text-sm text-muted-foreground">{STEP_LABEL[writing] ?? "Working…"}</span>
                <Button variant="outline" size="sm" onClick={() => void writeStop()}>
                  Stop
                </Button>
              </>
            )}
            {written && writing === null && (
              <span className="text-sm text-success">
                Written and saved · {written.tokens.toLocaleString(dateLocale())} tokens · next: approve how
                things look
              </span>
            )}
          </div>
          {unfinished && writing === null && (
            <p className="text-sm text-muted-foreground">
              The last write did not finish. Continue writing uses the steps already done, unless the topic or a model has changed.
            </p>
          )}
          <Writer locked={writing !== null} onChanging={setChanging} />
          {writeError && <ErrorText>{writeError}</ErrorText>}
        </Card.Content>
      </Card>

      <Card>
        <Card.Header>
          <Card.Title>{saved ? "Write it again: " : ""}1. Copy the writing prompt</Card.Title>
          <Card.Description>
            Paste it into your own Claude, ChatGPT or Gemini chat. It holds the channel's accuracy, voice
            and video-prompt rules and the exact JSON shape to reply with.
          </Card.Description>
        </Card.Header>
        <Card.Content className="flex flex-col gap-3">
          {promptError && <ErrorText>{promptError}</ErrorText>}
          <div className="flex flex-wrap items-center gap-3">
            <Button onClick={copyPrompt} disabled={!prompt} loading={!prompt && !promptError}>
              {copied ? <CheckIcon /> : <CopyIcon />}
              Copy prompt
            </Button>
            {prompt && (
              <Button variant="ghost" onClick={() => setShowPrompt((s) => !s)}>
                {showPrompt ? "Hide the prompt" : "Show the prompt"}
              </Button>
            )}
            {copied && <span className="text-sm text-success">Copied — now paste it into your chat.</span>}
          </div>
          {prompt && showPrompt && (
            <Textarea ref={promptBox} readOnly value={prompt} minRows={6} maxRows={14} className="font-mono text-xs" />
          )}
        </Card.Content>
      </Card>

      <Card>
        <Card.Header>
          <Card.Title>2. Paste the chat's reply</Card.Title>
          <Card.Description>A ```json block is fine too.</Card.Description>
        </Card.Header>
        <Card.Content className="flex flex-col gap-3">
          <Textarea
            value={reply}
            onChange={(e) => setReply(e.currentTarget.value)}
            minRows={8}
            maxRows={16}
            placeholder="Paste the JSON reply here"
            aria-label="Chat reply"
            className="font-mono text-xs"
          />
          {saveError && <ErrorText>{saveError}</ErrorText>}
        </Card.Content>
        <Card.Footer variant="panel">
          <Button onClick={validateAndSave} disabled={!reply.trim()} loading={saving}>
            Validate &amp; save
          </Button>
        </Card.Footer>
      </Card>

    </section>
  );
}

/**
 * The model that writes, changed right here. It is the writer of Settings → Models, so the choice
 * holds for the next videos too; the reviewer and the fact checker stay as they are there.
 */
function Writer({ locked, onChanging }: { locked: boolean; onChanging: (now: boolean) => void }) {
  const [view, setView] = useState<ModelsView | null>(null);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    modelsGet()
      .then((v) => live && setView(v))
      .catch((e) => live && setError(String(e)));
    return () => {
      live = false;
    };
  }, []);

  async function pick(drafter: RouteChoice | null) {
    if (!view || !drafter) return;
    setSaving(true);
    onChanging(true);
    setError(null);
    try {
      const project = await modelsSave({ ...view.project, drafter });
      setView({ ...view, project });
    } catch (e) {
      setError(String(e));
    } finally {
      setSaving(false);
      onChanging(false);
    }
  }

  if (error && !view) return <ErrorText>{error}</ErrorText>;
  return (
    <div className="flex flex-wrap items-center gap-x-3 gap-y-2 text-sm">
      <span className="text-muted-foreground">Written by</span>
      {view ? (
        <RouteSelect
          label="Model that writes the scenario"
          value={view.project.drafter}
          options={view.options}
          disabled={locked || saving}
          className="min-w-64 max-w-full"
          onPick={(r) => void pick(r)}
        />
      ) : (
        <span className="flex items-center gap-2 text-muted-foreground">
          <Spinner className="size-4" /> Looking at the models you can use…
        </span>
      )}
      {error && <ErrorText>{error}</ErrorText>}
    </div>
  );
}
