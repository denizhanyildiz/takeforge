/**
 * Screen 1 — Topic. The user types a topic; after a short pause in typing the worker checks it
 * against produced videos (one timer per pause, none while idle — PERFORMANCE.md rule 5).
 * Near-duplicates are blocked with the closest video shown; Create makes the job folder and hands
 * over to the Scenario screen.
 */
import { useEffect, useRef, useState, type ChangeEvent, type FormEvent } from "react";
import { CheckCircle2Icon } from "lucide-react";
import { Button } from "@/components/panelui/button";
import { Card } from "@/components/panelui/card";
import { Input } from "@/components/panelui/input";
import { ErrorText, ScreenHeader } from "@/components/ScreenHeader";
import { checkTopic, createJob, type TopicCheck, type TopicMatch } from "@/lib/ipc";

/** Pause in typing before the duplicate check runs. */
const DEBOUNCE_MS = 450;
/** Shorter input is not checked (nothing meaningful to compare yet). */
const MIN_CHARS = 4;

const percent = (score: number) => `${Math.round(score * 100)}%`;
const label = (m: TopicMatch) => m.title || m.topic || "an earlier video";

interface Props {
  onCreated: (job: string, topic: string) => void;
  onCancel: () => void;
}

export function Topic({ onCreated, onCancel }: Props) {
  const [topic, setTopic] = useState("");
  const [result, setResult] = useState<TopicCheck | null>(null);
  const [checking, setChecking] = useState(false);
  const [creating, setCreating] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const timer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  /** Increments per change so a slow, older reply never overwrites a newer one. */
  const seq = useRef(0);

  useEffect(() => () => clearTimeout(timer.current), []);

  const trimmed = topic.trim();
  const closest = result?.matches[0];
  const canCreate = trimmed.length >= MIN_CHARS && !checking && !creating && result !== null && !result.blocked;

  async function runCheck(text: string) {
    timer.current = undefined;
    setChecking(true);
    const mine = ++seq.current;
    try {
      const r = await checkTopic(text);
      if (mine === seq.current) setResult(r);
    } catch (e) {
      if (mine === seq.current) setError(String(e));
    } finally {
      if (mine === seq.current) setChecking(false);
    }
  }

  function onInput(e: ChangeEvent<HTMLInputElement>) {
    const value = e.currentTarget.value;
    setTopic(value);
    clearTimeout(timer.current);
    timer.current = undefined;
    setResult(null);
    setError(null);
    // "Checking…" appears only once the pause is over; a reply still in flight for older text
    // must not land, whatever the new length.
    setChecking(false);
    seq.current++;
    if (value.trim().length < MIN_CHARS) return;
    timer.current = setTimeout(() => void runCheck(value.trim()), DEBOUNCE_MS);
  }

  async function create(e: FormEvent) {
    e.preventDefault();
    if (!canCreate) return;
    setCreating(true);
    setError(null);
    try {
      const { job } = await createJob(trimmed);
      onCreated(job, trimmed);
    } catch (err) {
      setError(String(err));
    } finally {
      setCreating(false);
    }
  }

  let status = null;
  if (error) status = <ErrorText>{error}</ErrorText>;
  else if (checking) status = <p className="text-sm text-muted-foreground">Checking earlier videos…</p>;
  else if (result?.blocked && closest)
    status = (
      <ErrorText>
        Too similar to “{label(closest)}” ({percent(closest.score)} alike). The channel never repeats a
        topic — choose a different one.
      </ErrorText>
    );
  else if (result)
    status = (
      <p className="flex items-center gap-2 text-sm text-success">
        <CheckCircle2Icon className="size-4" />
        {closest && closest.score > 0.5
          ? `Looks new. Closest earlier video: “${label(closest)}” (${percent(closest.score)} alike).`
          : "Looks new — nothing similar has been made."}
      </p>
    );
  else if (trimmed.length > 0 && trimmed.length < MIN_CHARS)
    status = <p className="text-sm text-muted-foreground">Keep typing…</p>;

  return (
    <section className="mx-auto max-w-2xl">
      <ScreenHeader
        title="New video"
        subtitle="What should the video teach? One how-to topic, in English or Turkish."
        back={{ label: "Library", onClick: onCancel }}
      />
      <Card>
        <Card.Content>
          <form onSubmit={create} className="flex gap-2">
            <Input
              value={topic}
              onChange={onInput}
              placeholder="e.g. How to poach an egg"
              aria-label="Topic"
              maxLength={200}
              autoFocus
              size="lg"
              className="flex-1"
            />
            <Button type="submit" size="lg" disabled={!canCreate} loading={creating}>
              Create
            </Button>
          </form>
          <div className="mt-3 min-h-6" aria-live="polite">
            {status}
          </div>
        </Card.Content>
      </Card>
    </section>
  );
}
