/**
 * Screen 3 — Quality report. One report for the job: Cast, AI slop and Veo realism, each line with
 * a severity badge. Runs when the screen opens or on "Re-check" — never on a timer
 * (PERFORMANCE.md rule 5). Fixes happen on the Cast and Scenario screens for now.
 */
import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import { RefreshCwIcon } from "lucide-react";
import { Badge } from "@/components/panelui/badge";
import { Button } from "@/components/panelui/button";
import { Frame } from "@/components/panelui/frame";
import { ErrorText, ScreenHeader } from "@/components/ScreenHeader";
import { checkJob, type QualityReport } from "@/lib/ipc";

interface Props {
  job: string;
  title: string;
  onBack: () => void;
  onFixScenario: () => void;
  onOpenCast: () => void;
  /** Go on to the narration; offered only when the report says ready. */
  onNext: () => void;
}

/** One finding row: severity badge, where it is, what is wrong. */
function Finding({ badge, where, children }: { badge: ReactNode; where?: string; children: ReactNode }) {
  return (
    <Frame.Row>
      <Frame.Content className="whitespace-normal">
        <p className="text-sm">
          {where && <b>{where}: </b>}
          {children}
        </p>
      </Frame.Content>
      <Frame.Actions>{badge}</Frame.Actions>
    </Frame.Row>
  );
}

export function Quality({ job, title, onBack, onFixScenario, onOpenCast, onNext }: Props) {
  const [report, setReport] = useState<QualityReport | null>(null);
  const [checking, setChecking] = useState(false);
  const [error, setError] = useState<string | null>(null);

  // Only the newest check may update the screen, and none after it closes: a slow reply to an
  // earlier click (or to StrictMode's second mount in dev) must not overwrite a newer one.
  const seq = useRef(0);
  const recheck = useCallback(async () => {
    const mine = ++seq.current;
    setChecking(true);
    setError(null);
    try {
      const next = await checkJob(job);
      if (mine === seq.current) setReport(next);
    } catch (e) {
      if (mine !== seq.current) return;
      setReport(null);
      setError(String(e));
    } finally {
      if (mine === seq.current) setChecking(false);
    }
  }, [job]);

  // Check once when the screen opens (it is keyed by job in App).
  useEffect(() => {
    void recheck();
    return () => {
      seq.current++;
    };
  }, [recheck]);

  const blocking = report?.slop.filter((f) => f.severity === "block") ?? [];
  const warnings = report?.slop.filter((f) => f.severity !== "block") ?? [];

  return (
    <section className="mx-auto flex max-w-3xl flex-col gap-5">
      <ScreenHeader
        title="Quality report"
        subtitle={title}
        back={{ label: "Library", onClick: onBack }}
        action={
          <Button variant="outline" onClick={recheck} loading={checking}>
            <RefreshCwIcon />
            Re-check
          </Button>
        }
      />

      {error ? (
        <div className="flex flex-col items-start gap-3">
          <ErrorText>{error}</ErrorText>
          <Button variant="outline" onClick={onFixScenario}>
            Fix in scenario
          </Button>
        </div>
      ) : !report ? (
        <p className="text-muted-foreground">Checking…</p>
      ) : (
        <>
          <div
            aria-live="polite"
            className={`rounded-xl border px-4 py-3 ${report.ready ? "border-success/40 bg-success/10" : "border-destructive/40 bg-destructive/10"}`}
          >
            {report.ready ? (
              <>
                <div className="flex flex-wrap items-center justify-between gap-3">
                  <span>
                    <strong>Ready</strong> — the cast is approved and nothing blocks the narration.
                  </span>
                  <Button onClick={onNext}>Next: voice</Button>
                </div>
              </>
            ) : (
              <>
                <strong>Fix these first</strong>
                {!report.cast.ok && " · approve the cast"}
                {blocking.length > 0 &&
                  ` · rewrite ${blocking.length} blocked line${blocking.length > 1 ? "s" : ""}`}
              </>
            )}
          </div>

          <Frame>
            <Frame.Header>
              <Frame.Title>Cast</Frame.Title>
              <Frame.Action>
                <Badge variant={report.cast.ok ? "success" : "destructive"} dot>
                  {report.cast.ok ? "Approved" : "Block"}
                </Badge>
              </Frame.Action>
            </Frame.Header>
            <Frame.Panel>
              {report.cast.problems.map((problem, i) => (
                <Finding key={i} badge={<Badge variant="destructive">block</Badge>}>
                  {/* The core's words are for a model; which things they are is on the cast screen. */}
                  {problem.startsWith("not described")
                    ? "Some things in the video have no look yet."
                    : problem.startsWith("cast not approved")
                      ? "You have not approved the cast yet."
                      : problem}
                </Finding>
              ))}
              <Frame.Row>
                <Frame.Content />
                <Frame.Actions>
                  <Button size="sm" variant={report.cast.ok ? "outline" : "default"} onClick={onOpenCast}>
                    {report.cast.ok ? "Review cast" : "Answer cast questions"}
                  </Button>
                </Frame.Actions>
              </Frame.Row>
            </Frame.Panel>
          </Frame>

          <Frame>
            <Frame.Header>
              <Frame.Title>AI slop</Frame.Title>
              <Frame.Action>{report.slop.length}</Frame.Action>
            </Frame.Header>
            <Frame.Panel>
              {report.slop.length === 0 ? (
                <Finding badge={<Badge variant="success">ok</Badge>}>No AI-slop findings.</Finding>
              ) : (
                <>
                  {[...blocking, ...warnings].map((f, i) => (
                    <Finding
                      key={i}
                      where={f.where}
                      badge={<Badge variant={f.severity === "block" ? "destructive" : "warning"}>{f.severity}</Badge>}
                    >
                      {f.message}
                    </Finding>
                  ))}
                  <Frame.Row>
                    <Frame.Content />
                    <Frame.Actions>
                      <Button size="sm" variant={blocking.length ? "default" : "outline"} onClick={onFixScenario}>
                        Fix in scenario
                      </Button>
                    </Frame.Actions>
                  </Frame.Row>
                </>
              )}
            </Frame.Panel>
          </Frame>

          <Frame>
            <Frame.Header>
              <Frame.Title>Veo realism</Frame.Title>
              <Frame.Action>{report.realism.length}</Frame.Action>
            </Frame.Header>
            <Frame.Panel>
              {report.realism.length === 0 ? (
                <Finding badge={<Badge variant="success">ok</Badge>}>No realism risks.</Finding>
              ) : (
                <>
                  <Finding badge={null}>
                    <span className="text-muted-foreground">
                      Warnings: the clip may break physics. Rewrite the prompt if a risk is real.
                    </span>
                  </Finding>
                  {report.realism.map((f, i) => (
                    <Finding key={i} where={f.where} badge={<Badge variant="warning">warn</Badge>}>
                      {f.message}
                    </Finding>
                  ))}
                  <Frame.Row>
                    <Frame.Content />
                    <Frame.Actions>
                      <Button size="sm" variant="outline" onClick={onFixScenario}>
                        Fix in scenario
                      </Button>
                    </Frame.Actions>
                  </Frame.Row>
                </>
              )}
            </Frame.Panel>
          </Frame>
        </>
      )}
    </section>
  );
}
