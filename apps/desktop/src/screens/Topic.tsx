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
import { Select } from "@/components/panelui/select";
import {
  checkTopic,
  createJob,
  getLooks,
  scenarioPrompt,
  setLanguage,
  setLook,
  topicIdeas,
  type TopicCheck,
  type TopicIdea,
  type TopicMatch,
  type VideoChoices,
} from "@/lib/ipc";

/** Pause in typing before the duplicate check runs. */
const DEBOUNCE_MS = 450;
/** Shorter input is not checked (nothing meaningful to compare yet). */
const MIN_CHARS = 4;

/** Where "what is your channel about" is kept (localStorage). */
const ABOUT_KEY = "takeforge.channelAbout";

/** The style of the last new video, offered for the next one (localStorage). */
const LOOK_KEY = "takeforge.look";
/** The language of the last new video (localStorage). */
const LANGUAGE_KEY = "takeforge.language";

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
  const [choices, setChoices] = useState<VideoChoices | null>(null);
  useEffect(() => {
    getLooks().then(
      (v) => {
        const last = (key: string, list: [string, string][], usual: string) =>
          list.find(([id]) => id === localStorage.getItem(key))?.[0] ?? usual;
        setChoices({
          ...v,
          chosen: last(LOOK_KEY, v.looks, v.chosen),
          language: last(LANGUAGE_KEY, v.languages, v.language),
        });
      },
      () => {}, // without the lists a video gets the usual style, in English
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
      const { job } = await createJob(trimmed, choices?.chosen, choices?.language);
      if (choices) {
        localStorage.setItem(LOOK_KEY, choices.chosen);
        localStorage.setItem(LANGUAGE_KEY, choices.language);
      }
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
      {choices && (
        <LanguageCard
          choices={choices}
          disabled={creating}
          onPick={(language) => setChoices({ ...choices, language })}
          note="You can change it later under Topic."
        />
      )}
      {choices && (
        <Card className="mt-5">
          <Card.Header>
            <Card.Title>Visual style</Card.Title>
            <Card.Description>
              How the clips will look. Every video prompt is written for this style; you can change it later under Topic.
            </Card.Description>
          </Card.Header>
          <Card.Content>
            <LookPicker
              looks={choices.looks}
              value={choices.chosen}
              disabled={creating}
              onPick={(chosen) => setChoices({ ...choices, chosen })}
            />
          </Card.Content>
        </Card>
      )}
      <Ideas onPick={change} />
    </section>
  );
}

/** The Topic step of a video that exists: its topic, which stays the same for good, its language and its style. */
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
      <JobChoices job={job} />
    </section>
  );
}

/** The language of a video: what is written, spoken and shown on screen in it. */
function LanguageCard({
  choices,
  disabled,
  note,
  onPick,
}: {
  choices: VideoChoices;
  disabled?: boolean;
  note: string;
  onPick: (language: string) => void;
}) {
  const { languages, language } = choices;
  return (
    <Card className="mt-5">
      <Card.Header>
        <Card.Title>Video language</Card.Title>
        <Card.Description>The script, the voice, the subtitles and the YouTube text. {note}</Card.Description>
      </Card.Header>
      <Card.Content className="flex flex-col gap-3">
        <Select
          items={languages.map(([value, label]) => ({ value, label }))}
          value={language}
          disabled={disabled}
          onValueChange={(v) => v !== null && onPick(String(v))}
        >
          <Select.Trigger aria-label="Video language" className="w-56">
            <Select.Value />
          </Select.Trigger>
          <Select.Content>
            {languages.map(([id, name]) => (
              <Select.Item key={id} value={id}>
                {name}
              </Select.Item>
            ))}
          </Select.Content>
        </Select>
        {language !== languages[0]?.[0] && (
          <p className="text-sm text-muted-foreground">
            Read by the Supertonic 3 voice on this computer (about 400 MB, fetched the first time). Its licence
            (OpenRAIL-M) forbids harmful or misleading use and asks that viewers know the voice is made by AI, so
            Takeforge adds that line to the YouTube description.
          </p>
        )}
      </Card.Content>
    </Card>
  );
}

/** Language and style of a video that exists. A change is saved at once and counts from now on. */
function JobChoices({ job }: { job: string }) {
  const [view, setView] = useState<VideoChoices | null>(null);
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

  /** Saves run one after the other, and nothing is switched off meanwhile: the arrow keys walk
   * through the styles faster than they are saved. */
  const saves = useRef(Promise.resolve());
  function pick(change: { chosen: string } | { language: string }) {
    setError(null);
    setView((v) => v && { ...v, ...change });
    const save = saves.current
      .then(() => ("chosen" in change ? setLook(job, change.chosen) : setLanguage(job, change.language)))
      .then(() => undefined)
      .catch(async (e) => {
        setError(String(e));
        const kept = await getLooks(job).catch(() => null);
        if (kept && saves.current === save) setView(kept);
      });
    saves.current = save;
  }

  return (
    <>
      {view && (
        <LanguageCard
          choices={view}
          onPick={(language) => pick({ language })}
          note="After a change, write the scenario again and make the narration again before you build the video."
        />
      )}
      {view && (
        <Card className="mt-5">
          <Card.Header>
            <Card.Title>Visual style</Card.Title>
            <Card.Description>
              Used in every prompt on the Clips step from now on. Clips you already added stay as they are.
            </Card.Description>
          </Card.Header>
          <Card.Content>
            <LookPicker looks={view.looks} value={view.chosen} onPick={(chosen) => pick({ chosen })} />
          </Card.Content>
        </Card>
      )}
      {error && (
        <div className="sticky bottom-4 z-10 mt-5 rounded-lg border bg-card p-3 shadow-lg">
          <ErrorText>{error}</ErrorText>
        </div>
      )}
    </>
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
