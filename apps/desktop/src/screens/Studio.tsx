/**
 * Studio: the conversation on the left, the stage on the right (ADR-0008). The stage shows where
 * the job is in the flow and hosts the step's screen (Topic, Scenario, Review, Cast, Voice, Clips, Video).
 *
 * The conversation pane is in place but not wired yet: talking to the user's own AI arrives with
 * TF-00015 (CLI sessions). Until then it says so plainly instead of offering a dead input.
 */
import { Suspense, type ReactNode } from "react";
import { Badge } from "@/components/panelui/badge";
import { Message } from "@/components/panelui/message";
import { Spinner } from "@/components/panelui/spinner";
import { Steps } from "@/components/panelui/steps";
import { STAGE_STEPS } from "@/lib/jobs";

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
