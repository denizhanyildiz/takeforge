/**
 * Screen 4 — Cast. A form generated from the worker's cast list: one card per visible entity with
 * its category, the scenes it appears in, and its look (prefilled when the scenario has one).
 * People and animals are never decided silently: they must be answered. "Approve cast" writes the
 * looks into the scenario's visual_bible and approves the cast.
 */
import { useEffect, useState, type FormEvent } from "react";
import { Badge } from "@/components/panelui/badge";
import { Button } from "@/components/panelui/button";
import { Card } from "@/components/panelui/card";
import { Textarea } from "@/components/panelui/textarea";
import { ErrorText, ScreenHeader } from "@/components/ScreenHeader";
import { castEntities, saveCast, type CastEntity } from "@/lib/ipc";

interface Props {
  job: string;
  title: string;
  onBack: () => void;
  onApproved: () => void;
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

  // The screen is keyed by job in App, so this runs once per job.
  useEffect(() => {
    let live = true;
    castEntities(job)
      .then((form) => {
        if (!live) return;
        setEntities(form.entities);
        setAnswers(Object.fromEntries(form.entities.map((e) => [e.entity, e.description ?? ""])));
      })
      .catch((e) => live && setError(String(e)))
      .finally(() => live && setLoading(false));
    return () => {
      live = false;
    };
  }, [job]);

  const missing = missingEntries(entities, answers);

  async function approve(e: FormEvent) {
    e.preventDefault();
    setTried(true);
    if (missing.length) return;
    setSaving(true);
    setError(null);
    try {
      await saveCast(job, answers);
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
          {entities.length === 0 && !error && <p className="text-muted-foreground">Nothing visible needs casting.</p>}
          {entities.map((entity) => {
            const empty = tried && missing.includes(entity);
            return (
              <Card
                key={entity.entity}
                size="sm"
                className={empty ? "border-destructive" : entity.ask_always ? "border-warning/60" : undefined}
              >
                <Card.Header>
                  <Card.Title className="flex flex-wrap items-center gap-2">
                    {entity.entity}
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
                    <Card.Description>Appears in: {entity.scenes.join(", ")}</Card.Description>
                  )}
                </Card.Header>
                <Card.Content className="flex flex-col gap-2">
                  <Textarea
                    value={answers[entity.entity] ?? ""}
                    onChange={(e) => {
                      const value = e.currentTarget.value;
                      setAnswers((a) => ({ ...a, [entity.entity]: value }));
                    }}
                    minRows={2}
                    maxLength={2000}
                    aria-label={`Look of ${entity.entity}`}
                    placeholder={
                      entity.attributes.length ? `Decide: ${entity.attributes.join(", ")}` : "Describe its look"
                    }
                  />
                  {entity.attributes.length > 0 && (
                    <p className="text-xs text-muted-foreground">Decide: {entity.attributes.join(", ")}</p>
                  )}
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
            <ErrorText>Still to describe: {missing.map((e) => e.entity).join(", ")}</ErrorText>
          )}
          <Button type="submit" size="lg" className="self-start" disabled={entities.length === 0} loading={saving}>
            Approve cast
          </Button>
        </form>
      )}
    </section>
  );
}
