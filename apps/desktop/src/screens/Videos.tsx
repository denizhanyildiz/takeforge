/**
 * Videos: the home screen. Lists every job in the pipeline's output folder with its current step
 * (inferred in Rust from files on disk; the worker is not started). Loads when the screen opens —
 * no polling (PERFORMANCE.md rule 5). "New video" opens Topic; a job at the scenario or review
 * step opens that screen; other rows only select until their screens exist.
 */
import { useCallback, useEffect, useState } from "react";
import { FilmIcon, PlusIcon, RefreshCwIcon } from "lucide-react";
import { Badge } from "@/components/panelui/badge";
import { Button } from "@/components/panelui/button";
import { Frame } from "@/components/panelui/frame";
import { ErrorText, ScreenHeader } from "@/components/ScreenHeader";
import { listJobs, type JobStep, type JobSummary } from "@/lib/ipc";

type BadgeVariant = "secondary" | "warning" | "info" | "success";

const STEPS: Record<JobStep, { label: string; variant: BadgeVariant }> = {
  scenario: { label: "Scenario", variant: "secondary" },
  quality: { label: "Review", variant: "warning" },
  narration: { label: "Narration", variant: "info" },
  clips: { label: "Clips", variant: "info" },
  assemble: { label: "Assemble", variant: "info" },
  done: { label: "Done", variant: "success" },
};

/** Date and time from the `YYYYMMDD-HHMM_` folder prefix; empty if the name has none. */
export function jobDate(id: string): string {
  const m = /^(\d{4})(\d{2})(\d{2})-(\d{2})(\d{2})_/.exec(id);
  if (!m) return "";
  const [y, mo, d, h, mi] = m.slice(1).map(Number) as [number, number, number, number, number];
  const date = new Date(y, mo - 1, d, h, mi);
  if (Number.isNaN(date.getTime())) return "";
  return date.toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" });
}

interface Props {
  onOpenSettings: () => void;
  onNewVideo: () => void;
  onOpenJob: (job: string, title: string, at: "scenario" | "quality") => void;
}

export function Videos({ onOpenSettings, onNewVideo, onOpenJob }: Props) {
  const [jobs, setJobs] = useState<JobSummary[]>([]);
  const [hint, setHint] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);
  const [selected, setSelected] = useState<string | null>(null);

  const load = useCallback(async () => {
    setLoading(true);
    setError(null);
    try {
      const list = await listJobs();
      setJobs(list.jobs);
      setHint(list.hint);
    } catch (e) {
      setJobs([]);
      setError(String(e));
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  const openRow = (job: JobSummary) => {
    setSelected(job.id);
    if (job.step === "scenario" || job.step === "quality") {
      onOpenJob(job.path, job.title || job.id, job.step);
    }
  };

  return (
    <section className="mx-auto max-w-4xl">
      <ScreenHeader
        title="Videos"
        subtitle="Every Short made with Takeforge, newest first."
        action={
          <div className="flex gap-2">
            <Button variant="outline" onClick={load} loading={loading}>
              <RefreshCwIcon />
              Refresh
            </Button>
            <Button onClick={onNewVideo} disabled={hint !== null}>
              <PlusIcon />
              New video
            </Button>
          </div>
        }
      />

      {error ? (
        <ErrorText>{error}</ErrorText>
      ) : hint || (!loading && jobs.length === 0) ? (
        <div className="flex flex-col items-start gap-3 rounded-xl border border-dashed p-6">
          <p className="text-muted-foreground">
            {hint ?? "No videos yet. Check that the pipeline folder is right in Settings."}
          </p>
          <Button variant="outline" onClick={onOpenSettings}>
            Open Settings
          </Button>
        </div>
      ) : (
        <Frame>
          <Frame.Header>
            <Frame.Title>Library</Frame.Title>
            <Frame.Action>{jobs.length} videos</Frame.Action>
          </Frame.Header>
          <Frame.Panel>
            {jobs.map((job) => {
              const step = STEPS[job.step];
              return (
                <Frame.Row
                  key={job.id}
                  onClick={() => openRow(job)}
                  aria-pressed={selected === job.id}
                  chevron={job.step === "scenario" || job.step === "quality"}
                  className="[content-visibility:auto] [contain-intrinsic-size:auto_3.5rem]"
                >
                  <Frame.Media className="size-9 rounded-lg bg-muted text-muted-foreground">
                    <FilmIcon className="size-4" />
                  </Frame.Media>
                  <Frame.Content>
                    <Frame.Title as="p">{job.title || job.id}</Frame.Title>
                    <Frame.Description>
                      {jobDate(job.id)}
                      {job.clipsTotal > 0 && ` · ${job.clipsDone}/${job.clipsTotal} clips`}
                    </Frame.Description>
                  </Frame.Content>
                  <Frame.Actions>
                    <Badge variant={step.variant} dot={job.step !== "done"}>
                      {step.label}
                    </Badge>
                  </Frame.Actions>
                </Frame.Row>
              );
            })}
          </Frame.Panel>
        </Frame>
      )}
    </section>
  );
}
