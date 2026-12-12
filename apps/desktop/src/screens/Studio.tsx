/**
 * Studio: the conversation on the left, the stage on the right (ADR-0008). The stage shows where
 * the job is in the flow and hosts the step's screen (Topic, Scenario, Review, Cast, Voice), the player
 * for a finished video, or a note for steps that still run in the legacy pipeline.
 *
 * The conversation pane is in place but not wired yet: talking to the user's own AI arrives with
 * TF-00015 (CLI sessions). Until then it says so plainly instead of offering a dead input.
 */
import { Suspense, useState, type ReactNode } from "react";
import { FolderIcon, PlayIcon } from "lucide-react";
import { Badge } from "@/components/panelui/badge";
import { Button } from "@/components/panelui/button";
import { Card } from "@/components/panelui/card";
import { Message } from "@/components/panelui/message";
import { Spinner } from "@/components/panelui/spinner";
import { Steps } from "@/components/panelui/steps";
import { ErrorText } from "@/components/ScreenHeader";
import { VideoView } from "@/components/Player";
import { revealJob, type JobSummary } from "@/lib/ipc";
import { STAGE_STEPS, STEP_BADGE } from "@/lib/jobs";

interface Props {
  /** Title in the conversation header. */
  title: string;
  /** Badge next to the title, if the job exists yet. */
  badge?: { label: string; variant: "secondary" | "warning" | "info" | "success" };
  /** Active stop in `STAGE_STEPS`; `STAGE_STEPS.length` marks every stop done. */
  stage: number;
  /** The step's screen. */
  children: ReactNode;
}

export function Studio({ title, badge, stage, children }: Props) {
  return (
    <div className="flex min-h-0 flex-1">
      <section aria-label="Conversation" className="hidden w-[360px] shrink-0 flex-col border-r lg:flex">
        <header className="flex h-20 items-center gap-2 border-b px-5">
          <p className="truncate font-medium">{title}</p>
          {badge && (
            <Badge variant={badge.variant} dot={badge.variant !== "success"} className="ml-auto shrink-0">
              {badge.label}
            </Badge>
          )}
        </header>
        <div className="flex min-h-0 flex-1 flex-col gap-5 overflow-y-auto px-5 py-5 text-sm">
          <Message from="assistant">
            <Message.Content>
              <Message.Bubble>
                <Message.BubbleContent>
                  <p>
                    Talking to your own AI here — Claude Code, Codex or a local model — comes in the next
                    update. Until then, every step works on the stage.
                  </p>
                </Message.BubbleContent>
              </Message.Bubble>
            </Message.Content>
          </Message>
        </div>
      </section>

      <section aria-label="Stage" className="flex min-w-0 flex-1 flex-col">
        <header className="flex h-20 shrink-0 items-center border-b px-6">
          <Steps value={stage} className="w-full max-w-2xl" aria-label="Progress">
            {STAGE_STEPS.map((name, i) => (
              <Steps.Item key={name} step={i} completed={i < stage}>
                <Steps.Trigger>
                  <Steps.Indicator />
                  <Steps.Title>{name}</Steps.Title>
                </Steps.Trigger>
              </Steps.Item>
            ))}
          </Steps>
        </header>
        <div className="min-h-0 flex-1 overflow-y-auto px-8 py-6">
          {/* A step's screen loads on first use; keep the studio on screen while it does. */}
          <Suspense fallback={<Loading />}>{children}</Suspense>
        </div>
      </section>
    </div>
  );
}

/** Placeholder while a lazily loaded screen arrives. */
export function Loading() {
  return (
    <div className="flex justify-center py-16 text-muted-foreground">
      <Spinner className="size-5" />
    </div>
  );
}

/** Stage content for a finished job: the video and a way to its file. */
export function FinishedStage({ job }: { job: JobSummary }) {
  const [error, setError] = useState<string | null>(null);
  return (
    <section className="mx-auto flex max-w-2xl flex-col items-center gap-4">
      <VideoView job={job} onError={setError} />
      {error && <ErrorText>{error}</ErrorText>}
      <Button variant="secondary" onClick={() => revealJob(job.path).catch((e) => setError(String(e)))}>
        <FolderIcon />
        Show in Finder
      </Button>
    </section>
  );
}

/** Stage content for assembly, which still runs in the legacy pipeline until TF-00020. */
export function PipelineStage({
  job,
  onNarration,
  onClips,
}: {
  job: JobSummary;
  onNarration: () => void;
  onClips: () => void;
}) {
  const [error, setError] = useState<string | null>(null);
  const step = STEP_BADGE[job.step].label.toLowerCase();
  return (
    <Card className="mx-auto max-w-2xl">
      <Card.Header>
        <Card.Title>This video is at the {step} step</Card.Title>
        <Card.Description>
          Video assembly comes to Takeforge in a later update. This page shows the new
          state whenever you open it again.
          {job.clipsTotal > 0 && ` ${job.clipsDone} of ${job.clipsTotal} clips are in.`}
        </Card.Description>
      </Card.Header>
      <Card.Content className="flex flex-col items-start gap-3">
        <div className="flex flex-wrap gap-2">
          <Button variant="secondary" onClick={onClips}>
            View clip cards
          </Button>
          <Button variant="secondary" onClick={onNarration}>
            <PlayIcon />
            Listen to the narration
          </Button>
          <Button variant="secondary" onClick={() => revealJob(job.path).catch((e) => setError(String(e)))}>
            <FolderIcon />
            Show in Finder
          </Button>
        </div>
        {error && <ErrorText>{error}</ErrorText>}
      </Card.Content>
    </Card>
  );
}
