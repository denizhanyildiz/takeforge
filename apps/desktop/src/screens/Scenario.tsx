/**
 * Screen 2 — Scenario, manual hand-off. Step 1 copies the full writing prompt (legacy rules +
 * topic + exact JSON shape) for the user's own Claude/ChatGPT/Gemini chat; step 2 takes the pasted
 * reply, which the worker validates against the legacy schema and saves as `scenario.json` (the
 * previous file is kept as `scenario.prev.json`).
 */
import { useEffect, useRef, useState } from "react";
import { ArrowRightIcon, CheckIcon, CopyIcon } from "lucide-react";
import { Badge } from "@/components/panelui/badge";
import { Button } from "@/components/panelui/button";
import { Card } from "@/components/panelui/card";
import { Textarea } from "@/components/panelui/textarea";
import { ErrorText, ScreenHeader } from "@/components/ScreenHeader";
import { savedScenario, saveScenario, scenarioPrompt, type SavedScenario } from "@/lib/ipc";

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

  async function validateAndSave() {
    setSaving(true);
    setSaveError(null);
    setSaved(null);
    try {
      const result = await saveScenario(job, reply);
      setSaved(result);
      setEarlier(false);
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
                    <li key={i}>{step}</li>
                  ))}
                </ol>
              </div>
            )}
            <div>
              <p className="mb-1 text-muted-foreground">Scenes</p>
              <ol className="list-decimal space-y-1 pl-5">
                {saved.scenario.scenes.map((scene, i) => (
                  <li key={i}>{scene.narration}</li>
                ))}
              </ol>
            </div>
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
