/**
 * Studio: the conversation on the left, the stage on the right (ADR-0008). The stage shows where
 * the job is in the flow and hosts the step's screen (Topic, Scenario, Review, Cast, Voice, Clips, Video).
 */
import { Suspense, type ReactNode } from "react";
import { Badge } from "@/components/panelui/badge";
import { Conversation } from "@/components/Conversation";
import { Spinner } from "@/components/panelui/spinner";
import { Steps } from "@/components/panelui/steps";
import { TokensUsed } from "@/components/TokensUsed";
import { STAGE_STEPS, type StepVariant } from "@/lib/jobs";
import type { StepScreen } from "@/lib/steps";

/** The screen each stop of the progress bar shows. */
const STAGE_SCREENS: (StepScreen | undefined)[] = ["topic", "scenario", "quality", "cast", "voice", "clips", "video"];

interface Props {
  /** Job folder of the video, once it exists. */
  job: string | null;
  /** Title in the conversation header. */
  title: string;
  /** Badge next to the title, if the job exists yet. */
  badge?: { label: string; variant: StepVariant };
  /** Active stop in `STAGE_STEPS`; `STAGE_STEPS.length` marks every stop done. */
  stage: number;
  /** How far the job has got (`stageIndex`): earlier stops show as done even when the stage went back. */
  reached?: number;
  /** Opens a step's screen on the stage (from a card in the conversation). */
  onOpenStep?: (screen: StepScreen) => void;
  /** The step's screen. */
  children: ReactNode;
}

export function Studio({ job, title, badge, stage, reached = 0, onOpenStep, children }: Props) {
  return (
    <div className="flex min-h-0 flex-1">
      <Conversation
        key={job ?? ""}
        job={job}
        title={title}
        onOpenStep={onOpenStep}
        currentStep={STAGE_SCREENS[stage]}
        badge={
          badge && (
            <Badge variant={badge.variant} dot={badge.variant !== "success"} className="shrink-0">
              {badge.label}
            </Badge>
          )
        }
      />

      <section aria-label="Stage" className="flex min-w-0 flex-1 flex-col">
        {job && <TokensUsed key={job} job={job} />}
        <header className="flex h-20 shrink-0 items-center border-b px-6">
          <Steps
            value={stage}
            onValueChange={(v) => {
              const screen = STAGE_SCREENS[v];
              if (screen) onOpenStep?.(screen);
            }}
            className="w-full max-w-2xl"
            aria-label="Progress"
          >
            {STAGE_STEPS.map((name, i) => (
              <Steps.Item
                key={name}
                step={i}
                completed={i < Math.max(stage, reached)}
                reachable={!!onOpenStep && i <= reached}
              >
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
