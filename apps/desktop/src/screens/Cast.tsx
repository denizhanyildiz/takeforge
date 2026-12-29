/**
 * Screen 4 — Cast. A form generated from the worker's cast list: one card per visible entity with
 * its category, the scenes it appears in, and its look (prefilled when the scenario has one).
 * People and animals are never decided silently: they must be answered. "Approve cast" writes the
 * looks into the scenario's visual_bible and approves the cast.
 *
 * Names and looks are shown in the app's language, but the clip prompts need English: a look left as
 * it was keeps its own English, and what the user typed is translated before it is saved.
 */
import { useEffect, useState, type FormEvent } from "react";
import { Badge } from "@/components/panelui/badge";
import { Button } from "@/components/panelui/button";
import { Card } from "@/components/panelui/card";
import { Textarea } from "@/components/panelui/textarea";
import { ErrorText, ScreenHeader } from "@/components/ScreenHeader";
import { TranslateButton } from "@/components/TranslateButton";
import { t } from "@/i18n";
import { castEntities, castLook, castWords, saveCast, type CastEntity } from "@/lib/ipc";

interface Props {
  job: string;
  title: string;
  onBack: () => void;
  onApproved: () => void;
}

/** A look in the user's words and its English. */
interface Look {
  own: string;
  english: string;
}

const label = (category: string) => category.charAt(0).toUpperCase() + category.slice(1);

/** Entries that cannot be saved as they are: living beings or undescribed things left empty. */
export function missingEntries(entities: CastEntity[], answers: Record<string, string>): CastEntity[] {
  return entities.filter((e) => !answers[e.entity]?.trim() && (e.ask_always || !e.description));
}

export function Cast({ job, title, onBack, onApproved }: Props) {
  const [entities, setEntities] = useState<CastEntity[]>([]);
  const [answers, setAnswers] = useState<Record<string, string>>({});
  const [loading, setLoading] = useState(true);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [tried, setTried] = useState(false);
  const [words, setWords] = useState<Record<string, string>>({});
  const [reading, setReading] = useState(false);
  const [looks, setLooks] = useState<Record<string, Look>>({});
  /** The looks as they came, for a text that is put back. */
  const [given, setGiven] = useState<Record<string, Look>>({});
  /** The entity whose look is being translated. */
  const [translating, setTranslating] = useState<string | null>(null);
  /** Nothing could translate, so the user may save their own words. */
  const [untranslated, setUntranslated] = useState(false);

  // The screen is keyed by job in App, so this runs once per job.
  useEffect(() => {
    let live = true;
    castEntities(job)
      .then((form) => {
        if (!live) return;
        setEntities(form.entities);
        const described = form.entities.flatMap((e) => (e.description ? [[e.entity, e.description] as const] : []));
        setAnswers(Object.fromEntries(form.entities.map((e) => [e.entity, e.description ?? ""])));
        setLooks(Object.fromEntries(described.map(([entity, english]) => [entity, { own: english, english }])));
        // Names the app has its own text for need no model.
        const names = form.entities.map((e) => e.entity).filter((name) => t(name) === name);
        const texts = [...new Set([...names, ...described.map(([, look]) => look)])];
        if (!texts.length) return;
        setReading(true);
        castWords(job, texts)
          .then((known) => {
            if (!live) return;
            setWords(known);
            const own = Object.fromEntries(described.map(([entity, look]) => [entity, known[look] ?? look]));
            const came = Object.fromEntries(described.map(([entity, english]) => [entity, { own: own[entity]!, english }]));
            setGiven(came);
            // A box translated meanwhile keeps the user's words.
            setLooks((now) => ({
              ...now,
              ...Object.fromEntries(described.filter(([e, look]) => now[e]?.own === look).map(([e]) => [e, came[e]!])),
            }));
            // Typed on meanwhile: keep that.
            setAnswers((now) => ({
              ...now,
              ...Object.fromEntries(described.filter(([e, look]) => now[e] === look).map(([e]) => [e, own[e]!])),
            }));
          })
          .catch((e) => live && setError(String(e)))
          .finally(() => live && setReading(false));
      })
      .catch((e) => live && setError(String(e)))
      .finally(() => live && setLoading(false));
    return () => {
      live = false;
    };
  }, [job]);

  const missing = missingEntries(entities, answers);
  const name = (entity: string) => words[entity] ?? t(entity);

  /** The English of the text in the box of `entity`, asked only when it is not known. */
  async function english(entity: string): Promise<string> {
    const text = answers[entity] ?? "";
    if (!text.trim()) return text;
    for (const look of [looks[entity], given[entity]]) {
      if (!look || (text !== look.english && text !== look.own)) continue;
      setLooks((now) => ({ ...now, [entity]: look }));
      return look.english;
    }
    setTranslating(entity);
    try {
      const made = await castLook(job, entity, entities.find((e) => e.entity === entity)?.attributes ?? [], text);
      setLooks((now) => ({ ...now, [entity]: { own: text, english: made } }));
      return made;
    } finally {
      setTranslating(null);
    }
  }

  async function translate(entity: string) {
    const text = answers[entity];
    const look = looks[entity];
    setError(null);
    try {
      const next = look && text === look.english ? look.own : await english(entity);
      setAnswers((now) => (now[entity] === text ? { ...now, [entity]: next } : now));
    } catch (e) {
      setError(String(e));
    }
  }

  async function approve(e: FormEvent | null, asTyped = false) {
    e?.preventDefault();
    setTried(true);
    if (missing.length) return;
    setSaving(true);
    setError(null);
    setUntranslated(false);
    try {
      const ready: Record<string, string> = {};
      // One at a time: each may start a program of its own.
      for (const { entity } of entities) {
        try {
          ready[entity] = await english(entity);
        } catch (err) {
          if (!asTyped) {
            setUntranslated(true);
            throw err;
          }
          ready[entity] = answers[entity] ?? "";
        }
      }
      await saveCast(job, ready);
      onApproved();
    } catch (err) {
      setError(String(err));
    } finally {
      setSaving(false);
    }
  }

  return (
    <section className="mx-auto max-w-3xl">
      <ScreenHeader
        title="Cast"
        subtitle={
          <>
            <span className="font-medium text-foreground">{title}</span>
            <br />
            Every visible thing gets one fixed look, used in every clip — otherwise the video model invents
            a different one each time. Approve or edit each look.
          </>
        }
        back={{ label: "Quality report", onClick: onBack }}
      />

      {loading ? (
        <p className="text-muted-foreground">Loading the cast…</p>
      ) : (
        <form onSubmit={approve} className="flex flex-col gap-3">
          {reading && (
            <p role="status" className="text-sm text-muted-foreground">Putting the cast into your language…</p>
          )}
          {entities.length === 0 && !error && <p className="text-muted-foreground">Nothing visible needs casting.</p>}
          {entities.map((entity) => {
            const empty = tried && missing.includes(entity);
            const text = answers[entity.entity] ?? "";
            const look = looks[entity.entity];
            const decide = entity.attributes.map(t).join(", ");
            return (
              <Card
                key={entity.entity}
                size="sm"
                className={empty ? "border-destructive" : entity.ask_always ? "border-warning/60" : undefined}
              >
                <Card.Header>
                  <Card.Title className="flex flex-wrap items-center gap-2">
                    <span translate="no">{name(entity.entity)}</span>
                    <Badge size="sm" variant="secondary">
                      {label(entity.category)}
                    </Badge>
                    {entity.ask_always && (
                      <Badge size="sm" variant="warning">
                        You must decide
                      </Badge>
                    )}
                    {!entity.description && (
                      <Badge size="sm" variant="info">
                        Not described yet
                      </Badge>
                    )}
                  </Card.Title>
                  {entity.scenes.length > 0 && (
                    <Card.Description>Appears in: {entity.scenes.map(t).join(", ")}</Card.Description>
                  )}
                </Card.Header>
                <Card.Content className="flex flex-col gap-2">
                  <Textarea
                    value={text}
                    onChange={(e) => {
                      const value = e.currentTarget.value;
                      setAnswers((a) => ({ ...a, [entity.entity]: value }));
                    }}
                    disabled={saving}
                    minRows={2}
                    maxLength={2000}
                    aria-label={`Look of ${name(entity.entity)}`}
                    placeholder={decide ? `Decide: ${decide}` : "Describe its look"}
                  />
                  <div className="flex items-start justify-between gap-3">
                    <p className="pt-1.5 text-xs text-muted-foreground">{decide && `Decide: ${decide}`}</p>
                    <TranslateButton
                      className="shrink-0"
                      translated={look !== undefined && look.own !== look.english && text === look.english}
                      disabled={!text.trim() || saving || translating !== null || (text === look?.english && look.own === text)}
                      loading={translating === entity.entity}
                      title="The video model gets every look in English. Without this button it is translated when you approve."
                      onClick={() => translate(entity.entity)}
                    />
                  </div>
                  {empty && (
                    <ErrorText>
                      {entity.ask_always
                        ? "People and animals are never chosen for you — describe this one."
                        : "Describe this one."}
                    </ErrorText>
                  )}
                </Card.Content>
              </Card>
            );
          })}

          {error && <ErrorText>{error}</ErrorText>}
          {tried && missing.length > 0 && (
            <ErrorText>Still to describe: {missing.map((e) => name(e.entity)).join(", ")}</ErrorText>
          )}
          <div className="flex flex-wrap gap-2">
            <Button type="submit" size="lg" disabled={entities.length === 0 || translating !== null} loading={saving}>
              Approve cast
            </Button>
            {untranslated && (
              <Button type="button" size="lg" variant="outline" disabled={saving} onClick={() => approve(null, true)}>
                Approve with my own words
              </Button>
            )}
          </div>
        </form>
      )}
    </section>
  );
}
