/**
 * App shell: PanelUI NavRail on the left, the active screen on the right. Screens are switched by
 * state (no router dependency) and each loads its own data when it opens. Owns only navigation
 * state; every call to the core goes through `lib/ipc`.
 */
import { lazy, Suspense, useEffect, useState } from "react";
import { FilmIcon, SettingsIcon } from "lucide-react";
import { NavRail } from "@/components/panelui/nav-rail";
import { LogoMark } from "@/components/Logo";
import { appInfo, type AppInfo } from "@/lib/ipc";
import { Videos } from "@/screens/Videos";

// Screens other than the home screen load on first use (PERFORMANCE.md rule 6).
const Topic = lazy(() => import("@/screens/Topic").then((m) => ({ default: m.Topic })));
const Scenario = lazy(() => import("@/screens/Scenario").then((m) => ({ default: m.Scenario })));
const Quality = lazy(() => import("@/screens/Quality").then((m) => ({ default: m.Quality })));
const Cast = lazy(() => import("@/screens/Cast").then((m) => ({ default: m.Cast })));
const PipelineSettings = lazy(() =>
  import("@/screens/PipelineSettings").then((m) => ({ default: m.PipelineSettings })),
);

type Screen = "videos" | "settings" | "topic" | "scenario" | "quality" | "cast";

/** The job the Scenario, Quality and Cast screens work on. */
interface OpenJob {
  path: string;
  title: string;
}

export default function App() {
  const [screen, setScreen] = useState<Screen>("videos");
  const [job, setJob] = useState<OpenJob | null>(null);
  const [info, setInfo] = useState<AppInfo | null>(null);

  useEffect(() => {
    appInfo().then(setInfo).catch(() => setInfo(null));
  }, []);

  const openJob = (path: string, title: string, at: "scenario" | "quality") => {
    setJob({ path, title });
    setScreen(at);
  };
  const toVideos = () => setScreen("videos");

  let body;
  if (screen === "settings") {
    body = <PipelineSettings />;
  } else if (screen === "topic") {
    body = <Topic onCreated={(path, title) => openJob(path, title, "scenario")} onCancel={toVideos} />;
  } else if (screen === "scenario" && job) {
    body = (
      <Scenario
        key={job.path}
        job={job.path}
        title={job.title}
        onBack={toVideos}
        onSaved={(title) => setJob((j) => (j ? { ...j, title } : j))}
        onNext={() => setScreen("quality")}
      />
    );
  } else if (screen === "quality" && job) {
    body = (
      <Quality
        key={job.path}
        job={job.path}
        title={job.title}
        onBack={toVideos}
        onFixScenario={() => setScreen("scenario")}
        onOpenCast={() => setScreen("cast")}
      />
    );
  } else if (screen === "cast" && job) {
    body = (
      <Cast
        key={job.path}
        job={job.path}
        title={job.title}
        onBack={() => setScreen("quality")}
        onApproved={() => setScreen("quality")}
      />
    );
  } else {
    body = (
      <Videos
        onOpenSettings={() => setScreen("settings")}
        onNewVideo={() => setScreen("topic")}
        onOpenJob={openJob}
      />
    );
  }

  return (
    <NavRail.Provider storageKey="takeforge-rail">
      <div className="flex h-svh w-full">
        <NavRail aria-label="Main">
          <NavRail.Header>
            <NavRail.Brand icon={<LogoMark />}>Takeforge</NavRail.Brand>
          </NavRail.Header>
          <NavRail.Content>
            <NavRail.Group label="Studio">
              <NavRail.Item active={screen !== "settings"} icon={<FilmIcon />} onClick={toVideos}>
                Videos
              </NavRail.Item>
            </NavRail.Group>
          </NavRail.Content>
          <NavRail.Footer>
            <NavRail.Item
              active={screen === "settings"}
              icon={<SettingsIcon />}
              onClick={() => setScreen("settings")}
            >
              Settings
            </NavRail.Item>
            {info && <p className="px-3 pb-1 text-xs text-muted-foreground">v{info.version}</p>}
          </NavRail.Footer>
          <NavRail.Rail />
        </NavRail>
        <NavRail.Inset>
          {/* NavRail.Inset is the page's <main>; this is only its scroll area. */}
          <div className="min-h-0 flex-1 overflow-y-auto px-8 py-6">
            <Suspense fallback={null}>{body}</Suspense>
          </div>
        </NavRail.Inset>
      </div>
    </NavRail.Provider>
  );
}
