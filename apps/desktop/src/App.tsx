/**
 * App shell: PanelUI NavRail (new video, library, recent videos, settings) and the active view —
 * the Library grid, the Studio (conversation + stage), a library of pictures or one of its pictures
 * (TF-00206), the Dashboard or Settings. Views are switched by state
 * (no router). The shell owns the jobs list: it loads once at start and again on Refresh or when
 * a job changes, never on a timer (PERFORMANCE.md rule 5). Every call to the core goes through
 * `lib/ipc`.
 */
import { lazy, Suspense, useCallback, useEffect, useState, type ReactNode } from "react";
import { ChartColumnIcon, FilmIcon, FolderIcon, PlusIcon, SettingsIcon, TvIcon } from "lucide-react";
import { NavRail } from "@/components/panelui/nav-rail";
import { Spinner } from "@/components/panelui/spinner";
import { Toast } from "@/components/panelui/toast";
import { LogoMark } from "@/components/Logo";
import { ChannelBar } from "@/components/ChannelBar";
import { ChannelDialog, Welcome } from "@/components/ChannelForm";
import { LibraryDialog, libraryIcon, type Naming } from "@/components/LibraryDialog";
import { RepairDialog } from "@/components/RepairDialog";
import { ErrorText } from "@/components/ScreenHeader";
import { onAgentChange } from "@/lib/chat";
import {
  openChannelId,
  openLibraryId,
  pickChannel,
  pickLibrary,
  rememberChannel,
  rememberLibrary,
  videosOf,
} from "@/lib/channel";
import {
  appInfo,
  getChannels,
  repairChannels,
  getPictures,
  getPipelineSettings,
  jobLibrary,
  listJobs,
  type AppInfo,
  type Channel,
  type JobSummary,
  type Picture as PictureInfo,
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
const Pictures = lazy(() => import("@/screens/Pictures").then((m) => ({ default: m.Pictures })));
const Picture = lazy(() => import("@/screens/Picture").then((m) => ({ default: m.Picture })));
const Dashboard = lazy(() => import("@/screens/Dashboard").then((m) => ({ default: m.Dashboard })));
const Settings = lazy(() => import("@/screens/Settings").then((m) => ({ default: m.Settings })));

/** What the stage shows for the open job. */
type StageScreen = "topic" | "scenario" | "quality" | "cast" | "voice" | "clips" | "video" | "job";

type View =
  | { kind: "library" }
  | { kind: "dashboard" }
  /** A picture; null = a new one for the open library. `opened` goes up to start the screen afresh. */
  | { kind: "picture"; path: string | null; opened: number }
  | { kind: "settings"; page?: "engine" | "models" }
  | { kind: "studio"; screen: StageScreen; job: JobSummary | null };

/** How many recent videos the rail lists. */
const RECENT = 4;

/** Stand-in summary for a job that was just created and is not in the list yet. */
function freshJob(path: string, title: string): JobSummary {
  const id = path.split(/[\\/]/).pop() ?? path;
  return { id, path, title, step: "scenario", clipsDone: 0, clipsTotal: 0, thumbnail: null, video: null, published: false, channel: openChannelId(), library: openLibraryId() };
}

/** Put a new video into the open library; if that fails, or it is not for videos, it is in the first one. */
async function intoOpenLibrary(job: string) {
  const library = openLibraryId();
  if (library) await jobLibrary(job, library).catch(() => {});
}

export default function App() {
  const [view, setView] = useState<View>({ kind: "library" });
  const [info, setInfo] = useState<AppInfo | null>(null);
  const [jobs, setJobs] = useState<JobSummary[]>([]);
  const [pictures, setPictures] = useState<PictureInfo[]>([]);
  const [pictureError, setPictureError] = useState<string | null>(null);
  const [hint, setHint] = useState<string | null>(null);
  const [denied, setDenied] = useState(false);
  const [paths, setPaths] = useState<PipelineSettings | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);
  /** null until they are read, or when they cannot be. */
  const [channels, setChannels] = useState<Channel[] | null>(null);
  const [channelError, setChannelError] = useState<string | null>(null);
  const [openId, setOpenId] = useState(openChannelId);
  const [libraryId, setLibraryId] = useState(openLibraryId);
  /** The channel being made, and the library being named, in their dialogs. */
  const [newChannel, setNewChannel] = useState(false);
  const [naming, setNaming] = useState<Naming | null>(null);
  const channel = channels ? pickChannel(channels, openId) : undefined;
  const library = pickLibrary(channel, libraryId);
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
      // Without a folder, or without access to it, the list says so itself.
      setChannelError(null);
      setChannels(
        list.hint
          ? null
          : await getChannels().catch((e) => {
              // The videos are still there without them.
              setChannelError(String(e));
              return null;
            }),
      );
      setPictureError(null);
      setPictures(
        list.hint
          ? []
          : await getPictures().catch((e) => {
              setPictureError(String(e));
              return [];
            }),
      );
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
        void (created ? intoOpenLibrary(created) : Promise.resolve()).then(loadJobs);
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

  const openChannel = useCallback((id: string, library: string | null) => {
    rememberChannel(id);
    setOpenId(id);
    rememberLibrary(library);
    setLibraryId(library);
  }, []);
  /** A channel was added or changed: it is the open one now. */
  const channelSaved = (saved: Channel) => {
    openChannel(saved.id, saved.id === channel?.id ? libraryId : null);
    void loadJobs();
  };

  /** Show the videos of a library. */
  const showLibrary = (channel: Channel, library: string | null) => {
    openChannel(channel.id, library);
    setView({ kind: "library" });
  };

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

  const openPicture = (path: string | null) =>
    setView((v) => ({ kind: "picture", path, opened: v.kind === "picture" ? v.opened + 1 : 0 }));
  /** A picture was made, drawn or changed. */
  const pictureChanged = (saved: PictureInfo) => {
    setPictures((all) =>
      all.some((p) => p.path === saved.path) ? all.map((p) => (p.path === saved.path ? saved : p)) : [saved, ...all],
    );
  };
  /** The new picture on the screen has its folder now. Not for one drawn meanwhile, which may end
   *  while the user types the idea of another. */
  const pictureCreated = (made: PictureInfo) => {
    pictureChanged(made);
    setView((v) => (v.kind === "picture" && v.path === null ? { ...v, path: made.path } : v));
  };
  const newVideo = () => {
    // A library of pictures takes no video: it goes to the first one, and so does Back.
    if (channel && library?.kind) openChannel(channel.id, null);
    setView({ kind: "studio", screen: "topic", job: null });
  };

  const setScreen = (screen: StageScreen) =>
    setView((v) => (v.kind === "studio" ? { ...v, screen } : v));

  const shown = videosOf(jobs, channels ?? [], channel);
  const inLibrary = channel ? shown.filter((j) => pickLibrary(channel, j.library)?.id === library?.id) : shown;
  const picture = view.kind === "picture" ? (pictures.find((p) => p.path === view.path) ?? null) : null;
  let body;
  if (view.kind === "settings") {
    body = <Settings start={view.page} onPathsChanged={loadJobs} />;
  } else if (channels?.length === 0) {
    body = <Welcome hasVideos={jobs.length > 0} onSaved={channelSaved} />;
  } else if (view.kind === "dashboard") {
    body = (
      <Dashboard
        jobs={[...jobs, ...pictures.map((p) => ({ ...p, title: p.idea }))]}
        problem={error ?? hint}
        loading={loading && jobs.length === 0}
        channels={channels ?? []}
        channel={channel}
        onOpenJob={({ path }) => {
          const job = jobs.find((j) => j.path === path);
          if (job) return openJob(job);
          const found = pictures.find((p) => p.path === path);
          if (!found) return;
          openChannel(found.channel, found.library);
          openPicture(path);
        }}
      />
    );
  } else if (view.kind === "picture" && channel && library?.kind) {
    body = (
      <Picture
        key={view.opened}
        picture={picture}
        channel={channel.id}
        library={library}
        onBack={toLibrary}
        onNew={() => openPicture(null)}
        onCreated={pictureCreated}
        onChanged={pictureChanged}
      />
    );
  } else if (view.kind === "studio") {
    // Prefer the job's latest summary, so the stage follows changes once the list reloads.
    const job = (view.job && jobs.find((j) => j.path === view.job?.path)) ?? view.job;
    const jobChannel = job && pickChannel(channels ?? [], job.channel);
    body = (
      <StudioView
        revision={revision}
        view={{ ...view, job }}
        channel={channel}
        channelBar={
          job
            ? jobChannel && <ChannelBar channel={jobChannel} onSaved={() => void loadJobs()} />
            : channel && (
                <ChannelBar channels={channels ?? []} channel={channel} library={library?.kind ? null : (library?.id ?? null)} onPick={openChannel} onSaved={channelSaved} />
              )
        }
        onScreen={setScreen}
        onOpen={openJob}
        onBack={toLibrary}
        onChanged={loadJobs}
      />
    );
  } else if (channel && library?.kind) {
    body = (
      <Pictures
        key={library.id}
        pictures={pictures.filter((p) => p.channel === channel.id && p.library === library.id)}
        problem={error ?? pictureError}
        loading={loading}
        channel={channel}
        library={library}
        onRenameLibrary={() => setNaming({ channel, library })}
        onChannelSaved={channelSaved}
        onRefresh={() => void loadJobs()}
        onNew={() => openPicture(null)}
        onOpen={(p) => openPicture(p.path)}
      />
    );
  } else {
    body = (
      <Library
        jobs={inLibrary}
        channels={channels ?? []}
        channel={channel}
        library={library}
        onRenameLibrary={() => channel && setNaming({ channel, library })}
        onChannelSaved={channelSaved}
        hint={hint}
        denied={denied}
        error={error}
        channelError={channelError}
        onRepairChannels={() => repairChannels().then(loadJobs, (e) => setChannelError(String(e)))}
        loading={loading}
        onRefresh={loadJobs}
        onNewVideo={newVideo}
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
                  onClick={newVideo}
                >
                  New video
                </NavRail.Item>
                {!channels?.length && (
                  <NavRail.Item active={view.kind === "library"} icon={<FilmIcon />} onClick={toLibrary}>
                    Library
                  </NavRail.Item>
                )}
                <NavRail.Item
                  active={view.kind === "dashboard"}
                  icon={<ChartColumnIcon />}
                  onClick={() => setView({ kind: "dashboard" })}
                >
                  Dashboard
                </NavRail.Item>
              </NavRail.Group>
              {channels && channels.length > 0 && (
                <NavRail.Group label="Channels">
                  {channels.map((c) => {
                    const here = (view.kind === "library" || view.kind === "picture") && c.id === channel?.id;
                    return (
                      <NavRail.Item key={c.id} icon={<TvIcon />} label={c.name} onClick={() => showLibrary(c, null)}>
                        {c.name}
                        <NavRail.Sub defaultOpen>
                          <NavRail.Item active={here && !library} icon={<FilmIcon />} onClick={() => showLibrary(c, null)}>
                            Videos
                          </NavRail.Item>
                          {c.libraries.map((l) => (
                            <NavRail.Item
                              key={l.id}
                              active={here && library?.id === l.id}
                              icon={l.kind ? libraryIcon(l.kind) : <FolderIcon />}
                              onClick={() => showLibrary(c, l.id)}
                            >
                              {l.name}
                            </NavRail.Item>
                          ))}
                          <NavRail.Item icon={<PlusIcon />} onClick={() => setNaming({ channel: c, library: null })}>
                            New library
                          </NavRail.Item>
                        </NavRail.Sub>
                      </NavRail.Item>
                    );
                  })}
                  <NavRail.Item icon={<PlusIcon />} onClick={() => setNewChannel(true)}>
                    New channel
                  </NavRail.Item>
                </NavRail.Group>
              )}
              {shown.length > 0 && (
                <NavRail.Group label="Recent">
                  {shown.slice(0, RECENT).map((job) => (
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
            {/* Down to the edge: else a long list shows under it. */}
            <NavRail.Footer className="-bottom-2 -mb-2 pb-2">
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
        <ChannelDialog
          editing={newChannel ? "new" : null}
          onClose={() => setNewChannel(false)}
          onSaved={(saved) => {
            setNewChannel(false);
            channelSaved(saved);
            setView({ kind: "library" });
          }}
        />
        <LibraryDialog
          naming={naming}
          onClose={() => setNaming(null)}
          onSaved={(saved, { id }) => {
            setNaming(null);
            openChannel(saved.id, id);
            setView({ kind: "library" });
            void loadJobs();
          }}
        />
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
  /** The open channel, once known. */
  channel: Channel | undefined;
  /** What the Topic step shows of the channel. */
  channelBar: ReactNode;
  view: Extract<View, { kind: "studio" }>;
  onScreen: (screen: StageScreen) => void;
  onOpen: (job: JobSummary) => void;
  onBack: () => void;
  onChanged: () => void;
  revision: number;
}

/** The studio with the stage content for the open job and screen. */
function StudioView({ channel, channelBar, view, onScreen, onOpen, onBack, onChanged, revision }: StudioViewProps) {
  const { job, screen } = view;
  const title = job ? job.title || job.id : "New video";

  let stage: number;
  let content;
  if (screen === "topic" || !job) {
    stage = 0;
    content = job ? (
      <ChosenTopic key={`${job.path}:${revision}`} job={job.path} channelBar={channelBar} onBack={onBack} onNext={() => onScreen("scenario")} />
    ) : !channel ? (
      <ErrorText>The Library is not ready yet. Open it to see what is missing.</ErrorText>
    ) : (
      <Topic
        channel={channel}
        channelBar={channelBar}
        onCreated={(path, topic) => {
          void intoOpenLibrary(path).then(onChanged);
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
