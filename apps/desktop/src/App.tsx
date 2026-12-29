/**
 * App shell: PanelUI NavRail (new video, library, recent videos, settings) and the active view —
 * the Library grid, the Studio (conversation + stage) or Settings. Views are switched by state
 * (no router). The shell owns the jobs list: it loads once at start and again on Refresh or when
 * a job changes, never on a timer (PERFORMANCE.md rule 5). Every call to the core goes through
 * `lib/ipc`.
 */
import { lazy, Suspense, useCallback, useEffect, useState } from "react";
import { FilmIcon, PlusIcon, SettingsIcon } from "lucide-react";
import { NavRail } from "@/components/panelui/nav-rail";
import { Spinner } from "@/components/panelui/spinner";
import { Toast } from "@/components/panelui/toast";
import { LogoMark } from "@/components/Logo";
import { RepairDialog } from "@/components/RepairDialog";
import { onAgentChange } from "@/lib/chat";
import {
  appInfo,
  getPipelineSettings,
  listJobs,
  type AppInfo,
  type JobSummary,
  type PipelineSettings,
} from "@/lib/ipc";
import { STEP_BADGE, stageIndex } from "@/lib/jobs";
import { toaster } from "@/lib/saveCopy";
import { Library } from "@/screens/Library";

// Views other than the home screen load on first use (PERFORMANCE.md rule 6).
const Studio = lazy(() => import("@/screens/Studio").then((m) => ({ default: m.Studio })));
const Topic = lazy(() => import("@/screens/Topic").then((m) => ({ default: m.Topic })));
const ChosenTopic = lazy(() => import("@/screens/Topic").then((m) => ({ default: m.ChosenTopic })));
const Scenario = lazy(() => import("@/screens/Scenario").then((m) => ({ default: m.Scenario })));
const Quality = lazy(() => import("@/screens/Quality").then((m) => ({ default: m.Quality })));
const Cast = lazy(() => import("@/screens/Cast").then((m) => ({ default: m.Cast })));
const Voice = lazy(() => import("@/screens/Voice"));
const Clips = lazy(() => import("@/screens/Clips"));
const Video = lazy(() => import("@/screens/Video"));
const Settings = lazy(() => import("@/screens/Settings").then((m) => ({ default: m.Settings })));

/** What the stage shows for the open job. */
type StageScreen = "topic" | "scenario" | "quality" | "cast" | "voice" | "clips" | "video" | "job";

type View =
  | { kind: "library" }
  | { kind: "settings"; page?: "engine" | "models" }
  | { kind: "studio"; screen: StageScreen; job: JobSummary | null };

/** How many recent videos the rail lists. */
const RECENT = 4;

/** Stand-in summary for a job that was just created and is not in the list yet. */
function freshJob(path: string, title: string): JobSummary {
  const id = path.split(/[\\/]/).pop() ?? path;
  return { id, path, title, step: "scenario", clipsDone: 0, clipsTotal: 0, thumbnail: null, video: null, published: false };
}

export default function App() {
  const [view, setView] = useState<View>({ kind: "library" });
  const [info, setInfo] = useState<AppInfo | null>(null);
  const [jobs, setJobs] = useState<JobSummary[]>([]);
  const [hint, setHint] = useState<string | null>(null);
  const [denied, setDenied] = useState(false);
  const [paths, setPaths] = useState<PipelineSettings | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);
  const [repairing, setRepairing] = useState<JobSummary | null>(null);

  const loadJobs = useCallback(async () => {
    setLoading(true);
    setError(null);
    // Apart from the list, which can wait for macOS's question about the Documents folder.
    getPipelineSettings().then(setPaths, () => {});
    try {
      const list = await listJobs();
      setJobs(list.jobs);
      setHint(list.hint);
      setDenied(list.denied);
    } catch (e) {
      setJobs([]);
      setError(String(e));
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    appInfo().then(setInfo).catch(() => setInfo(null));
    void loadJobs();
  }, [loadJobs]);

  // Bumped when the conversation's tool changes a video, so the stage reads it again.
  const [revision, setRevision] = useState(0);
  useEffect(
    () =>
      onAgentChange(({ created, topic }) => {
        setRevision((r) => r + 1);
        void loadJobs();
        // A video created from "New video" opens, with the conversation that made it.
        if (created) {
          setView((v) =>
            v.kind === "studio" && v.job === null
              ? { kind: "studio", screen: "scenario", job: freshJob(created, topic ?? "") }
              : v,
          );
        }
      }),
    [loadJobs],
  );

  const toLibrary = () => {
    setView({ kind: "library" });
    void loadJobs();
  };

  /** Open a job on the stage at the screen that fits its step. */
  const openJob = (job: JobSummary) => {
    if (job.step === "damaged") return setRepairing(job);
    const byStep: Partial<Record<JobSummary["step"], StageScreen>> = {
      scenario: "scenario",
      quality: "quality",
      narration: "voice",
      clips: "clips",
      assemble: "video",
      done: "video",
    };
    const screen = byStep[job.step] ?? "job";
    setView({ kind: "studio", screen, job });
  };

  const setScreen = (screen: StageScreen) =>
    setView((v) => (v.kind === "studio" ? { ...v, screen } : v));

  let body;
  if (view.kind === "settings") {
    body = <Settings start={view.page} onPathsChanged={loadJobs} />;
  } else if (view.kind === "studio") {
    // Prefer the job's latest summary, so the stage follows changes once the list reloads.
    const job = (view.job && jobs.find((j) => j.path === view.job?.path)) ?? view.job;
    body = (
      <StudioView
        revision={revision}
        view={{ ...view, job }}
        onScreen={setScreen}
        onOpen={openJob}
        onBack={toLibrary}
        onChanged={loadJobs}
      />
    );
  } else {
    body = (
      <Library
        jobs={jobs}
        hint={hint}
        denied={denied}
        error={error}
        loading={loading}
        onRefresh={loadJobs}
        onNewVideo={() => setView({ kind: "studio", screen: "topic", job: null })}
        onOpenJob={openJob}
        onOpenSettings={(page) => setView({ kind: "settings", page })}
        paths={paths}
      />
    );
  }

  const openPath = view.kind === "studio" ? view.job?.path : undefined;

  return (
    <Toast.Provider toastManager={toaster} position="bottom-left">
      <NavRail.Provider storageKey="takeforge-rail">
        <div className="flex h-svh w-full">
          <NavRail aria-label="Main">
            <NavRail.Header>
              <NavRail.Brand icon={<LogoMark />}>Takeforge</NavRail.Brand>
            </NavRail.Header>
            <NavRail.Content>
              <NavRail.Group label="Studio">
                <NavRail.Item
                  active={view.kind === "studio" && view.job === null}
                  icon={<PlusIcon />}
                  onClick={() => setView({ kind: "studio", screen: "topic", job: null })}
                >
                  New video
                </NavRail.Item>
                <NavRail.Item active={view.kind === "library"} icon={<FilmIcon />} onClick={toLibrary}>
                  Library
                </NavRail.Item>
              </NavRail.Group>
              {jobs.length > 0 && (
                <NavRail.Group label="Recent">
                  {jobs.slice(0, RECENT).map((job) => (
                    <NavRail.Item
                      key={job.id}
                      active={openPath === job.path}
                      icon={<StepDot job={job} />}
                      onClick={() => openJob(job)}
                    >
                      {(job.title || job.id).replace(/^How to /i, "")}
                    </NavRail.Item>
                  ))}
                </NavRail.Group>
              )}
            </NavRail.Content>
            <NavRail.Footer>
              <NavRail.Item
                active={view.kind === "settings"}
                icon={<SettingsIcon />}
                onClick={() => setView({ kind: "settings" })}
              >
                Settings
              </NavRail.Item>
              {info && <p className="px-3 pb-1 text-xs text-muted-foreground">v{info.version}</p>}
            </NavRail.Footer>
            <NavRail.Rail label="Toggle navigation" />
          </NavRail>
          <NavRail.Inset>
            <Suspense
              fallback={
                <div className="flex flex-1 items-center justify-center text-muted-foreground">
                  <Spinner className="size-5" />
                </div>
              }
            >
              {body}
            </Suspense>
          </NavRail.Inset>
        </div>
        <RepairDialog job={repairing} onClose={() => setRepairing(null)} onRepaired={() => void loadJobs()} />
      </NavRail.Provider>
    </Toast.Provider>
  );
}

/** A small dot in the step's colour role, for the rail. */
function StepDot({ job }: { job: JobSummary }) {
  const tone = {
    secondary: "bg-muted-foreground/50",
    warning: "bg-warning",
    info: "bg-info",
    success: "bg-success",
    destructive: "bg-destructive",
  }[STEP_BADGE[job.step].variant];
  return <span aria-hidden="true" className={`size-2 rounded-full ${tone}`} />;
}

interface StudioViewProps {
  view: Extract<View, { kind: "studio" }>;
  onScreen: (screen: StageScreen) => void;
  onOpen: (job: JobSummary) => void;
  onBack: () => void;
  onChanged: () => void;
  revision: number;
}

/** The studio with the stage content for the open job and screen. */
function StudioView({ view, onScreen, onOpen, onBack, onChanged, revision }: StudioViewProps) {
  const { job, screen } = view;
  const title = job ? job.title || job.id : "New video";

  let stage: number;
  let content;
  if (screen === "topic" || !job) {
    stage = 0;
    content = job ? (
      <ChosenTopic key={`${job.path}:${revision}`} job={job.path} onBack={onBack} onNext={() => onScreen("scenario")} />
    ) : (
      <Topic
        onCreated={(path, topic) => {
          onChanged();
          onOpen(freshJob(path, topic));
        }}
        onCancel={onBack}
      />
    );
  } else if (screen === "scenario") {
    stage = 1;
    content = (
      <Scenario
        key={`${job.path}:${revision}`}
        job={job.path}
        title={title}
        onBack={onBack}
        onSaved={onChanged}
        onNext={() => onScreen("quality")}
      />
    );
  } else if (screen === "quality") {
    stage = 2;
    content = (
      <Quality
        key={`${job.path}:${revision}`}
        job={job.path}
        title={title}
        onBack={onBack}
        onFixScenario={() => onScreen("scenario")}
        onOpenCast={() => onScreen("cast")}
        onNext={() => onScreen("voice")}
      />
    );
  } else if (screen === "cast") {
    stage = 3;
    content = (
      <Cast
        key={`${job.path}:${revision}`}
        job={job.path}
        title={title}
        onBack={() => onScreen("quality")}
        onApproved={() => {
          onChanged();
          onScreen("quality");
        }}
      />
    );
  } else if (screen === "voice" || (screen === "job" && job.step === "narration")) {
    stage = 4;
    content = <Voice key={`${job.path}:${revision}`} job={job.path} clipsDone={job.clipsDone} onChanged={onChanged} onNext={() => onScreen("clips")} />;
  } else if (screen === "clips" || (screen === "job" && job.step === "clips")) {
    stage = 5;
    content = (
      <Clips
        key={`${job.path}:${revision}`}
        job={job.path}
        onChanged={onChanged}
        onVoice={() => onScreen("voice")}
        onNext={() => onScreen("video")}
      />
    );
  } else {
    stage = stageIndex(job.step === "done" ? "done" : "assemble");
    content = (
      <Video
        key={`${job.path}:${revision}`}
        job={job.path}
        title={job.title || job.id}
        done={job.step === "done"}
        onChanged={onChanged}
        onClips={() => onScreen("clips")}
        onVoice={() => onScreen("voice")}
      />
    );
  }

  return (
    <Studio job={job?.path ?? null} title={title} badge={job ? STEP_BADGE[job.step] : undefined} stage={stage}
      reached={job ? stageIndex(job.step) : 0}
      onOpenStep={job ? onScreen : undefined}
    >
      {content}
    </Studio>
  );
}
