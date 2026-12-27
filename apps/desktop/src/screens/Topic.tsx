/**
 * Screen 1 — Topic. The user types a topic; after a short pause in typing the worker checks it
 * against produced videos (one timer per pause, none while idle — PERFORMANCE.md rule 5).
 * Near-duplicates are blocked with the closest video shown; Create makes the job folder and hands
 * over to the Scenario screen. "Need an idea?" asks the writer's model for topics that fit the
 * channel (TF-00157); picking one puts it in the box, where the same check runs.
 */
import { useEffect, useRef, useState, type ChangeEvent, type FormEvent } from "react";
import { ArrowRightIcon, CheckCircle2Icon, SparklesIcon } from "lucide-react";
import { Button } from "@/components/panelui/button";
import { Card } from "@/components/panelui/card";
import { Field } from "@/components/panelui/field";
import { Input } from "@/components/panelui/input";
import { ErrorText, ScreenHeader } from "@/components/ScreenHeader";
import { LookPicker } from "@/components/LookPicker";
import { checkTopic, createJob, getLooks, scenarioPrompt, setLook, topicIdeas, type TopicCheck, type TopicIdea, type TopicMatch } from "@/lib/ipc";

/** Pause in typing before the duplicate check runs. */
const DEBOUNCE_MS = 450;
/** Shorter input is not checked (nothing meaningful to compare yet). */
const MIN_CHARS = 4;

/** Where "what is your channel about" is kept (localStorage). */
const ABOUT_KEY = "takeforge.channelAbout";

/** The style of the last new video, offered for the next one (localStorage). */
const LOOK_KEY = "takeforge.look";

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
  const [looks, setLooks] = useState<[string, string][]>([]);
  const [look, pickLook] = useState("");
  useEffect(() => {
    getLooks().then(
      ({ looks, chosen }) => {
        const last = localStorage.getItem(LOOK_KEY);
        setLooks(looks);
        pickLook(looks.some(([id]) => id === last) ? last! : chosen);
      },
      () => {}, // without the list a video gets the usual style
    );
  }, []);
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

  function change(value: string) {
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
      const { job } = await createJob(trimmed, look || undefined);
      if (look) localStorage.setItem(LOOK_KEY, look);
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
              onChange={(e: ChangeEvent<HTMLInputElement>) => change(e.currentTarget.value)}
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
      {looks.length > 0 && (
        <Card className="mt-5">
          <Card.Header>
            <Card.Title>Visual style</Card.Title>
            <Card.Description>
              How the clips will look. Every video prompt is written for this style; you can change it later under Topic.
            </Card.Description>
          </Card.Header>
          <Card.Content>
            <LookPicker looks={looks} value={look} disabled={creating} onPick={pickLook} />
          </Card.Content>
        </Card>
      )}
      <Ideas onPick={change} />
    </section>
  );
}

/** The Topic step of a video that exists: its topic, which stays the same for good, and its style. */
export function ChosenTopic({ job, onBack, onNext }: { job: string; onBack: () => void; onNext: () => void }) {
  const [topic, setTopic] = useState("");
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    scenarioPrompt(job)
      .then((r) => live && setTopic(r.topic))
      .catch((e) => live && setError(String(e)));
    return () => {
      live = false;
    };
  }, [job]);

  return (
    <section className="mx-auto max-w-2xl">
      <ScreenHeader title="Topic" subtitle="What this video teaches." back={{ label: "Library", onClick: onBack }} />
      <Card>
        <Card.Content className="flex flex-col gap-3">
          <div className="flex gap-2">
            <Input value={topic} readOnly aria-label="Topic" size="lg" className="flex-1" />
            <Button size="lg" onClick={onNext}>
              Scenario
              <ArrowRightIcon />
            </Button>
          </div>
          {error ? (
            <ErrorText>{error}</ErrorText>
          ) : (
            <p className="text-sm text-muted-foreground">
              A video keeps its topic. For another topic, press New video on the left.
            </p>
          )}
        </Card.Content>
      </Card>
      <JobLook job={job} />
    </section>
  );
}

/** The style of a video that exists. A change is saved at once and counts for prompts from now on. */
function JobLook({ job }: { job: string }) {
  const [view, setView] = useState<{ looks: [string, string][]; chosen: string } | null>(null);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    getLooks(job)
      .then((v) => live && setView(v))
      .catch((e) => live && setError(String(e)));
    return () => {
      live = false;
    };
  }, [job]);

  async function pick(chosen: string) {
    if (!view) return;
    setSaving(true);
    setError(null);
    try {
      await setLook(job, chosen);
      setView({ ...view, chosen });
    } catch (e) {
      setError(String(e));
    } finally {
      setSaving(false);
    }
  }

  return (
    <Card className="mt-5">
      <Card.Header>
        <Card.Title>Visual style</Card.Title>
        <Card.Description>
          Used in every prompt on the Clips step from now on. Clips you already added stay as they are.
        </Card.Description>
      </Card.Header>
      <Card.Content className="flex flex-col gap-3">
        {error && <ErrorText>{error}</ErrorText>}
        {view && <LookPicker looks={view.looks} value={view.chosen} disabled={saving} onPick={(id) => void pick(id)} />}
      </Card.Content>
    </Card>
  );
}

/** Topic suggestions for the channel. They stay until the screen closes or new ones arrive. */
function Ideas({ onPick }: { onPick: (topic: string) => void }) {
  const [about, setAbout] = useState(() => localStorage.getItem(ABOUT_KEY) ?? "");
  const [ideas, setIdeas] = useState<TopicIdea[]>([]);
  /** Every idea shown so far, newest first, so asking again brings new ones. */
  const seen = useRef<string[]>([]);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  async function suggest(e: FormEvent) {
    e.preventDefault();
    if (busy || !about.trim()) return;
    localStorage.setItem(ABOUT_KEY, about.trim());
    setBusy(true);
    setError(null);
    try {
      const next = await topicIdeas(about, seen.current);
      seen.current = [...next.map((i) => i.topic), ...seen.current];
      setIdeas(next);
    } catch (err) {
      setError(String(err));
    } finally {
      setBusy(false);
    }
  }

  return (
    <Card className="mt-5">
      <Card.Header>
        <Card.Title>Need an idea?</Card.Title>
        <Card.Description>
          Your writer model (Settings → Models) suggests topics you have not made yet.
        </Card.Description>
      </Card.Header>
      <Card.Content className="flex flex-col gap-4">
        <form onSubmit={suggest} className="flex items-end gap-2">
          <Field className="flex-1">
            <Field.Label>What is your channel about?</Field.Label>
            <Input
              value={about}
              onChange={(e) => setAbout(e.target.value)}
              placeholder="e.g. simple home cooking for beginners"
              maxLength={300}
            />
          </Field>
          <Button type="submit" variant="secondary" disabled={!about.trim()} loading={busy}>
            <SparklesIcon />
            {ideas.length ? "More ideas" : "Suggest topics"}
          </Button>
        </form>
        <div aria-live="polite" className="empty:hidden">
          {error && <ErrorText>{error}</ErrorText>}
          {busy && <p className="text-sm text-muted-foreground">Thinking of topics, about half a minute…</p>}
          {!busy && ideas.length > 0 && (
            <ul className="flex flex-col gap-2">
              {ideas.map((idea) => (
                <li key={idea.topic} className="flex items-center gap-3 rounded-lg border p-3">
                  <div className="min-w-0 flex-1">
                    <p className="text-sm font-medium">{idea.topic}</p>
                    <p className="text-xs text-muted-foreground">{idea.why}</p>
                  </div>
                  <Button size="sm" variant="ghost" aria-label={`Use “${idea.topic}”`} onClick={() => onPick(idea.topic)}>
                    Use
                  </Button>
                </li>
              ))}
            </ul>
          )}
        </div>
      </Card.Content>
    </Card>
  );
}
