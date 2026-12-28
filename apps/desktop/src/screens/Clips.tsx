/**
 * Clips stage (TF-00018/19): one card per scene with the full Veo prompt, target length, expected
 * filename and a persistent reminder to start a fresh Gemini chat for every scene; downloaded
 * clips are dropped onto (or chosen for) a card and imported.
 *
 * Import: `clip_segments` cuts the file at its hard cuts first. One shot is imported at once; a
 * file where Gemini joined several scenes opens a picker with a frame per shot (the last one, the
 * new scene, chosen). Both are long jobs (FFmpeg) in the `heavy` store, so leaving the stage keeps
 * them and Cancel stops them; a failed import leaves the scene exactly as it was (worker).
 * Several files at once get their scenes in a dialog first (`ClipBatch.tsx`).
 *
 * Drag and drop uses the webview's own event, which gives real file paths. Its position is in
 * logical points on macOS and Linux but in physical pixels on Windows (WebView2), so it is
 * scaled there before `elementFromPoint` finds the card under the cursor (`data-scene`).
 */
import { useCallback, useEffect, useRef, useState } from "react";
import {
  CheckIcon,
  CopyIcon,
  ExternalLinkIcon,
  FilmIcon,
  FolderIcon,
  MicIcon,
  RotateCcwIcon,
  UploadIcon,
  XIcon,
} from "lucide-react";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { open as openFile } from "@tauri-apps/plugin-dialog";
import { Alert } from "@/components/panelui/alert";
import { Badge } from "@/components/panelui/badge";
import { Button } from "@/components/panelui/button";
import { Card } from "@/components/panelui/card";
import { Dialog } from "@/components/panelui/dialog";
import { Spinner } from "@/components/panelui/spinner";
import { Menu } from "@/components/panelui/menu";
import { Micro } from "@/components/panelui/micro";
import { Textarea } from "@/components/panelui/textarea";
import { RouteSelect } from "@/components/RouteSelect";
import { ErrorText } from "@/components/ScreenHeader";
import {
  addClip,
  CANCELLED,
  cancelJob,
  clips,
  clipSegments,
  fileUrl,
  geminiBrowsers,
  claudeSceneClip,
  claudeSceneDraw,
  type SceneCli,
  type SceneWish,
  geminiOpen,
  modelsGet,
  videoServices,
  type Browser,
  revealJob,
  SHOW_IN_FILES,
  type ClipCard,
  type ClipImported,
  type ClipSegments,
  type ClipsData,
  type RouteOption,
} from "@/lib/ipc";
import { FPS, paintDrawing, readDrawing } from "@/lib/drawScene";
import { runHeavy, takeFailure, useHeavyRun } from "@/lib/heavy";
import { BatchDialog, type BatchItem, type BatchResult, fileName, guessScenes, importBatch } from "@/screens/ClipBatch";
import { Loading } from "@/screens/Studio";

interface Props {
  job: string;
  /** The job's state may have changed on disk: refresh the jobs list. */
  onChanged: () => void;
  /** Go back to the Voice stage (when narration/brief is missing or stale). */
  onVoice: () => void;
  /** Go on to the Video assembly stage once every clip is in. */
  onNext: () => void;
}

/** Kind of the import runs in the `heavy` store. */
const IMPORT = "clip-import";
/** Where the choices of video model and browser are kept (localStorage). */
const BROWSER_KEY = "takeforge.geminiBrowser";
const SERVICE_KEY = "takeforge.videoService";
/** Not web pages: the user's own CLI writes an animation that is drawn on this computer (TF-00094, TF-00109). */
const CLIS = [
  { id: "claude", label: "Claude (animation)", name: "Claude", usual: "opus" },
  { id: "codex", label: "Codex (animation)", name: "Codex", usual: "" },
  { id: "agy", label: "Gemini in Antigravity (animation)", name: "Antigravity", usual: "" },
] as const;
/** The model each CLI uses for its animations, kept on this computer. */
const cliModelKey = (id: SceneCli) => `takeforge.sceneModel.${id}`;
const cliModel = (c: (typeof CLIS)[number]) => localStorage.getItem(cliModelKey(c.id)) ?? c.usual;

/** Files the picker offers; a drop of anything else is refused by the worker in plain words. */
const VIDEO_EXTENSIONS = ["mp4", "mov", "m4v", "webm"];
/** A clip this much shorter than its narration is worth a word (a cut-off download?). */
const SHORT_BY = 0.3;

/** A merged download waiting for the user to choose which shot belongs to the scene. */
interface Pick {
  scene: number;
  label: string;
  replaces: boolean;
  found: ClipSegments;
  chosen: number;
}

/** What the last import did, said under the header until the next one. */
interface Notice {
  tone: "success" | "warning" | "info";
  title: string;
  text: string;
}

/** The scene the running import is for; module-level so a remounted screen still knows. */
let importScene: number | null = null;
/** What an import that ended while the stage was closed has to say, per job (once). */
const leftNotices = new Map<string, Notice>();
/** A merged file whose shots were read while the stage was closed: the picker opens on return. */
const leftPicks = new Map<string, Pick>();

/** The Clips screen on show, if any. An import outlives the screen it was started from: what it has
 * to say goes to the one open now, also when that is a later one for the same job. */
let live: {
  job: string;
  setData: (next: (now: ClipsData | null) => ClipsData | null) => void;
  setNotice: (next: Notice) => void;
  setPick: (next: Pick) => void;
} | null = null;

/** Cancel was pressed: an import of several clips stops, also when it is between two of them. */
let stopBatch = false;

export default function Clips({ job, onChanged, onVoice, onNext }: Props) {
  const [data, setData] = useState<ClipsData | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [pick, setPick] = useState<Pick | null>(null);
  const [notice, setNotice] = useState<Notice | null>(null);
  /** Several files waiting for the user to say which scene each belongs to. */
  const [batch, setBatch] = useState<BatchItem[] | null>(null);
  const [dropOver, setDropOver] = useState<number | null>(null);
  // Which video model makes the clips and where it opens, chosen under Open and kept on this computer.
  const [services, setServices] = useState<Browser[]>([]);
  const [service, setService] = useState(() => localStorage.getItem(SERVICE_KEY) ?? "gemini");
  useEffect(() => {
    videoServices()
      .then(setServices)
      .catch(() => setServices([]));
  }, []);
  const models = [...(services.length ? services : [{ id: "gemini", label: "Gemini (Veo)" }]), ...CLIS];
  const cli = CLIS.find((c) => c.id === service) ?? null;
  const claudeMode = cli !== null;
  const [routes, setRoutes] = useState<RouteOption[] | null>(null);
  const [routesError, setRoutesError] = useState<string | null>(null);
  const [, modelPicked] = useState(0);
  useEffect(() => {
    if (!claudeMode) return;
    let live = true;
    setRoutesError(null);
    modelsGet()
      .then((v) => live && setRoutes(v.options))
      .catch((e) => {
        if (!live) return;
        setRoutes([]);
        setRoutesError(String(e));
      });
    return () => {
      live = false;
    };
  }, [claudeMode]);
  const serviceName = (models.find((x) => x.id === service)?.label ?? "Gemini (Veo)").replace(/ \(.*\)$/, "");
  const pickService = (id: string) => {
    localStorage.setItem(SERVICE_KEY, id);
    setService(id);
    if (!CLIS.some((c) => c.id === id)) geminiOpen(browser, undefined, undefined, id).catch((e) => setError(String(e)));
  };
  const [browsers, setBrowsers] = useState<Browser[]>([]);
  const [browser, setBrowser] = useState(() => localStorage.getItem(BROWSER_KEY) ?? "takeforge");
  useEffect(() => {
    geminiBrowsers()
      .then(setBrowsers)
      .catch(() => setBrowsers([]));
  }, []);
  const inTakeforge = browser === "takeforge";
  const openIn = (id: string) => {
    localStorage.setItem(BROWSER_KEY, id);
    setBrowser(id);
    geminiOpen(id, undefined, undefined, service).catch((e) => setError(String(e)));
  };
  const run = useHeavyRun();
  const importing = run?.job === job && run.kind === IMPORT ? run : null;
  const busy = run !== null;
  const open = useRef(true);
  useEffect(() => {
    open.current = true;
    const me = { job, setData, setNotice, setPick };
    live = me;
    return () => {
      open.current = false;
      if (live === me) live = null;
    };
  }, [job]);

  const load = useCallback(
    (refreshList = false) => {
      // Errors stay: a failed import's message must survive the reload that follows it.
      clips(job)
        .then((result) => {
          setData(result);
          if (refreshList) onChanged();
        })
        .catch((e) => setError(String(e)));
    },
    [job, onChanged],
  );

  useEffect(() => {
    load(false);
  }, [load]);

  // An import that failed while this screen was closed still says why when it opens again.
  useEffect(() => {
    const failure = takeFailure(job, IMPORT);
    if (failure) setError(failure);
  }, [job]);
  const wasImporting = useRef(importing !== null);
  useEffect(() => {
    if (wasImporting.current && !importing) {
      const failure = takeFailure(job, IMPORT);
      if (failure) setError(failure);
      load(true);
    }
    wasImporting.current = importing !== null;
  }, [importing, job, load]);

  // Picks up what an import said, or the shot picker it needed, while this stage was closed.
  useEffect(() => {
    const said = leftNotices.get(job);
    if (said) setNotice(said);
    leftNotices.delete(job);
    const waiting = leftPicks.get(job);
    if (waiting) setPick(waiting);
    leftPicks.delete(job);
  }, [job]);

  /** Show `next`, or keep it for the stage's next opening if it was left meanwhile. */
  const say = useCallback(
    (next: Notice) => {
      if (live?.job === job) live.setNotice(next);
      else leftNotices.set(job, next);
    },
    [job],
  );

  const finish = useCallback(
    (result: ClipImported, label: string, replaced: boolean) => {
      if (live?.job === job) live.setData(() => result);
      onChanged();
      say(importNotice(result, label, replaced));
    },
    [onChanged, say],
  );

  /** Import shot `segment` (or the only one) of `src` as `card`'s clip. */
  const importShot = useCallback(
    (card: ClipCard, src: string, segment?: number) => {
      setError(null);
      setNotice(null);
      importScene = card.index;
      runHeavy(job, IMPORT, () => addClip(job, src, card.index, segment), CANCELLED)
        .then((result) => finish(result, `${card.index} · ${card.label}`, card.clip !== null))
        .catch((e) => {
          if (String(e) !== CANCELLED) {
            if (open.current) setError(takeFailure(job, IMPORT) ?? String(e));
            return;
          }
          // The worker undoes a cancelled import on its next call, but the import may have
          // finished just before Cancel arrived: say what the scene really holds now.
          clips(job)
            .then((fresh) => {
              if (live?.job === job) live.setData(() => fresh);
              const now = fresh.cards.find((c) => c.index === card.index);
              const changed = (now?.clip ?? null) !== card.clip || (now?.modified ?? null) !== card.modified;
              say(changed ? finishedBeforeCancel(card) : cancelledNotice(card));
            })
            .catch(() => say(cancelledNotice(card)));
        });
    },
    [job, finish, say],
  );

  /** A file was dropped on, or chosen for, `card`: look at its shots first. */
  const startImport = useCallback(
    (card: ClipCard, src: string) => {
      if (busy) {
        setError("Another long job is running. Wait for it to finish, then try again.");
        return;
      }
      setError(null);
      setNotice(null);
      importScene = card.index;
      runHeavy(job, IMPORT, () => clipSegments(job, src), CANCELLED)
        .then((found) => {
          if (found.segments.length === 1) {
            importShot(card, src);
            return;
          }
          const next: Pick = {
            scene: card.index,
            label: `${card.index} · ${card.label}`,
            replaces: card.clip !== null,
            found,
            // The last shot is the new scene, unless it is a sliver too short to cut.
            chosen: [...found.segments].reverse().find((shot) => shot.usable)?.n ?? found.segments.length,
          };
          if (live?.job === job) live.setPick(next);
          else leftPicks.set(job, next);
        })
        .catch((e) => {
          if (String(e) === CANCELLED) say(cancelledNotice(card));
          else if (open.current) setError(takeFailure(job, IMPORT) ?? String(e));
        });
    },
    [busy, job, importShot, say],
  );

  const startBatch = (items: BatchItem[]) => {
    if (busyRef.current) return; // the dialog says why its button waits
    setBatch(null);
    setError(null);
    setNotice(null);
    stopBatch = false;
    const onItem = (item: BatchItem, last: ClipImported | null) => {
      importScene = item.scene;
      if (live?.job === job) live.setData((now) => last ?? (now && { ...now })); // shows which card is worked on
    };
    void runHeavy(job, IMPORT, () => importBatch(job, items, onItem, () => stopBatch)).then((result) => {
      say(batchNotice(result, items.length));
      load(true);
    });
  };

  /** Files dropped or chosen together: into the dialog, next to those already waiting there. */
  const addToBatch = (paths: string[]) => {
    const isVideo = (path: string) => VIDEO_EXTENSIONS.some((end) => path.toLowerCase().endsWith(`.${end}`));
    const videos = [...new Set(paths)].filter((p) => isVideo(p) && !batch?.some((i) => i.src === p));
    if (videos.length) {
      setError(null);
      setBatch([...(batch ?? []), ...guessScenes(videos, cards.current, batch ?? [])]);
    } else if (!batch) setError("None of those files is a video Takeforge can use: MP4, MOV, M4V or WebM.");
  };

  const chooseSeveral = async () => {
    try {
      const paths = await openFile({
        title: "Choose the clips",
        multiple: true,
        directory: false,
        filters: [{ name: "Video", extensions: VIDEO_EXTENSIONS }],
      });
      if (paths?.length) addToBatch(paths);
    } catch (e) {
      setError(String(e));
    }
  };

  const chooseFile = async (card: ClipCard) => {
    try {
      const path = await openFile({
        title: `Choose the clip for scene ${card.index}`,
        multiple: false,
        directory: false,
        filters: [{ name: "Video", extensions: VIDEO_EXTENSIONS }],
      });
      if (typeof path === "string") startImport(card, path);
    } catch (e) {
      setError(String(e));
    }
  };

  // Files dragged from Finder / Explorer onto a scene card.
  const cards = useRef<ClipCard[]>([]);
  cards.current = data?.cards ?? [];
  const startRef = useRef(startImport);
  startRef.current = startImport;
  const busyRef = useRef(busy);
  busyRef.current = busy;
  const pickRef = useRef(pick);
  pickRef.current = pick;
  const batchRef = useRef(batch);
  batchRef.current = batch;
  const addToBatchRef = useRef(addToBatch);
  addToBatchRef.current = addToBatch;
  useEffect(() => {
    let unlisten: (() => void) | undefined;
    let gone = false;
    const sceneAt = (x: number, y: number) => {
      const scale = navigator.userAgent.includes("Windows") ? window.devicePixelRatio || 1 : 1;
      const hit = document.elementFromPoint(x / scale, y / scale)?.closest<HTMLElement>("[data-scene]");
      return hit ? Number(hit.dataset.scene) : null;
    };
    try {
      getCurrentWebview()
        .onDragDropEvent(({ payload }) => {
          if (payload.type === "leave") {
            setDropOver(null);
          } else if (payload.type === "enter" || payload.type === "over") {
            setDropOver(sceneAt(payload.position.x, payload.position.y));
          } else {
            setDropOver(null);
            const scene = sceneAt(payload.position.x, payload.position.y);
            const card = cards.current.find((c) => c.index === scene);
            const [first] = payload.paths;
            if (!first || pickRef.current) return; // the shot picker covers the cards
            if (batchRef.current) {
              addToBatchRef.current(payload.paths);
              return;
            }
            if (payload.paths.length > 1 && cards.current.length > 0) {
              if (busyRef.current) setError("Another long job is running. Wait for it to finish, then try again.");
              else addToBatchRef.current(payload.paths);
              return;
            }
            if (!card) {
              setError("Drop the clip onto the card of the scene it belongs to.");
              return;
            }
            startRef.current(card, first);
          }
        })
        .then((stop) => {
          if (gone) stop();
          else unlisten = stop;
        })
        .catch(() => {
          // Not in the Tauri window (browser preview): only "Choose file" imports.
        });
    } catch {
      // getCurrentWebview throws outside Tauri.
    }
    return () => {
      gone = true;
      unlisten?.();
    };
  }, []);

  // A clip downloaded in the Gemini window goes onto the scene it was made for.
  useEffect(() => {
    const done = listen<{ job: string; scene: number; path: string }>("gemini-download", ({ payload }) => {
      if (payload.job !== job) return;
      const card = cards.current.find((c) => c.index === payload.scene);
      if (card) startRef.current(card, payload.path);
    });
    const failed = listen<string>("gemini-download-failed", ({ payload }) => setError(payload));
    return () => {
      void done.then((stop) => stop());
      void failed.then((stop) => stop());
    };
  }, [job]);

  if (!data) return error ? <ErrorText>{error}</ErrorText> : <Loading />;

  if (!data.ready) {
    return (
      <Card className="mx-auto max-w-xl">
        <Card.Header>
          <Card.Title>Make the narration first</Card.Title>
          <Card.Description>
            Takeforge builds the clip cards and target scene lengths after the narration is recorded.
          </Card.Description>
        </Card.Header>
        <Card.Content className="flex flex-col items-start gap-3">
          <Button onClick={onVoice}>
            <MicIcon />
            Go to Voice
          </Button>
          {error && <ErrorText>{error}</ErrorText>}
        </Card.Content>
      </Card>
    );
  }

  const missing = Math.max(0, data.total - data.done);

  return (
    <div className="mx-auto flex max-w-5xl flex-col gap-5">
      <div className="flex flex-col gap-2">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <h2 className="text-lg font-semibold">Clips</h2>
          <div className="flex flex-wrap items-center gap-2">
            <Micro size="sm">
              <Micro.Progress value={data.done} max={Math.max(data.total, 1)} label="Clips in" tone="success" />
            </Micro>
            <Menu>
              <Menu.Trigger render={<Button variant="outline" />}>
                {!claudeMode && <ExternalLinkIcon />}
                {cli ? `Video model: ${cli.label}` : `Open ${serviceName}`}
              </Menu.Trigger>
              <Menu.Content>
                <Menu.Group>
                  <Menu.GroupLabel>Video model</Menu.GroupLabel>
                  <Menu.RadioGroup value={service}>
                    {models.map((x) => (
                      <Menu.RadioItem key={x.id} value={x.id} closeOnClick onClick={() => pickService(x.id)}>
                        {x.label}
                      </Menu.RadioItem>
                    ))}
                  </Menu.RadioGroup>
                </Menu.Group>
                <Menu.Separator />
                <Menu.Group>
                  <Menu.GroupLabel>Open in</Menu.GroupLabel>
                  <Menu.RadioGroup value={browser}>
                    {(browsers.length ? browsers : [{ id: "takeforge", label: "In Takeforge" }]).map((b) => (
                      <Menu.RadioItem key={b.id} value={b.id} closeOnClick onClick={() => openIn(b.id)}>
                        {b.label}
                      </Menu.RadioItem>
                    ))}
                  </Menu.RadioGroup>
                </Menu.Group>
              </Menu.Content>
            </Menu>
          </div>
        </div>
        <p className="text-sm text-muted-foreground">
          {cli ? (
            <>
              Press Make with {cli.name} on a scene. Your own {cli.name} plan draws the scene as a short animation and
              Takeforge turns it into a 9:16 clip on this computer. It is a drawing, not camera footage. You see it before it goes onto the scene.
            </>
          ) : (
            <>
              Press Make in {serviceName} on a scene: the prompt is copied and {serviceName} opens{" "}
              {inTakeforge
                ? "in a Takeforge window. Paste it, choose portrait 9:16 and download the video: it comes onto that scene by itself."
                : "in your browser. Paste it, choose portrait 9:16, download the video and drop it onto the scene (or use Choose file)."}{" "}
              A longer clip is fine: the video keeps its start, as long as the narration.
            </>
          )}{" "}
          Choose the video model under the button above.
          {!cli && ` The version of ${serviceName} is chosen on its own page.`}
        </p>
        {cli && (
          <div className="flex flex-wrap items-center gap-x-3 gap-y-2 text-sm">
            <span className="text-muted-foreground">Animations by</span>
            {routes ? (
              <RouteSelect
                key={cli.id}
                label="Model that makes the animations"
                value={{ provider: `cli:${cli.id}`, model: cliModel(cli) }}
                options={routes.filter((r) => r.provider === `cli:${cli.id}`)}
                className="min-w-64 max-w-full"
                onPick={(r) => {
                  if (!r) return;
                  localStorage.setItem(cliModelKey(cli.id), r.model);
                  modelPicked((n) => n + 1);
                }}
              />
            ) : (
              <span className="flex items-center gap-2 text-muted-foreground">
                <Spinner className="size-4" /> Looking at the models you can use…
              </span>
            )}
            {routesError && <ErrorText>{routesError}</ErrorText>}
          </div>
        )}
      </div>

      {!claudeMode && (
        <Alert tone="info">
        <Alert.Icon />
        <Alert.Title>A new chat or generation for every scene</Alert.Title>
        <Alert.Description>
          Paste one prompt at a time. In Gemini, reusing a chat extends the previous video instead of making a new
          scene. Keep
          each clip free of spoken words and on-screen text.
        </Alert.Description>
        </Alert>
      )}

      {notice && (
        <Alert tone={notice.tone} open onOpenChange={(open) => !open && setNotice(null)}>
          <Alert.Icon />
          <Alert.Title>{notice.title}</Alert.Title>
          <Alert.Description>{notice.text}</Alert.Description>
          {/* Not `Alert.Actions`: those sit in a strip under the card, which left it empty. */}
          <Alert.Close />
        </Alert>
      )}

      {data.stale && (
        <Alert tone="warning">
          <Alert.Icon />
          <Alert.Title>The script or the language changed after these clip cards were built</Alert.Title>
          <Alert.Description>
            Make the narration again on the Voice stage so every prompt and target length matches the current script.
          </Alert.Description>
          <Alert.Actions>
            <Button size="sm" variant="secondary" onClick={onVoice}>
              <MicIcon />
              Go to Voice
            </Button>
          </Alert.Actions>
        </Alert>
      )}

      {error && <ErrorText>{error}</ErrorText>}

      <div className="-mb-2 flex flex-wrap items-center justify-between gap-3">
        <p className="min-w-0 flex-1 basis-80 text-sm text-muted-foreground">
          You can also drop a downloaded clip onto its scene, or use Choose file. A video where the model joined several
          scenes is split, and you pick the shot that belongs to the scene.
        </p>
        <Button variant="outline" size="sm" disabled={busy} onClick={() => void chooseSeveral()}>
          <UploadIcon />
          Add several clips
        </Button>
      </div>

      {/* The room the stage has, not the window: the conversation beside it can be any width. */}
      <div className="@container">
        <div className="grid gap-4 @3xl:grid-cols-2">
          {data.cards.map((card) => (
            <SceneClipCard
              key={card.index}
              card={card}
              dropOver={dropOver === card.index}
              busy={busy}
              working={importing !== null && importScene === card.index}
              stage={importing?.stage ?? null}
              onChoose={() => void chooseFile(card)}
              serviceName={serviceName}
              claude={cli ? { job, scenes: data.cards.length, cli: cli.id, model: cliModel(cli), name: cli.name, onKeep: (path: string) => startImport(card, path) } : null}
              onGemini={() => geminiOpen(browser, job, card.index, service).catch((e) => setError(String(e)))}
              onCancel={() => {
                stopBatch = true;
                void cancelJob();
              }}
            />
          ))}
        </div>
      </div>

      {batch && !pick && (
        <BatchDialog
          items={batch}
          cards={data.cards}
          busy={busy}
          onChange={setBatch}
          onClose={() => setBatch(null)}
          onStart={startBatch}
        />
      )}

      {pick && (
        <Dialog
          open
          onOpenChange={(next) => {
            if (!next) setPick(null);
          }}
        >
          <Dialog.Content size="lg">
            <Dialog.Header
              title={`Which shot is scene ${pick.label}?`}
              description={`${fileName(pick.found.src)} holds ${pick.found.segments.length} scenes (${pick.found.duration.toFixed(1)} s): the model added this one to an earlier video. The last shot is usually the new scene.${pick.found.segments.some((shot) => shot.usable && shot.seconds < 1) ? " Shots under a second are often a camera move inside one shot." : ""}${pick.replaces ? " The scene's current clip moves to old_clips." : ""}`}
            />
            <Dialog.Body>
              <div role="radiogroup" aria-label="Shots" className="grid grid-cols-3 gap-3 sm:grid-cols-4">
                {pick.found.segments.map((shot) => {
                  const chosen = shot.n === pick.chosen;
                  return (
                    <button
                      key={shot.n}
                      type="button"
                      role="radio"
                      aria-checked={chosen}
                      disabled={!shot.usable}
                      onClick={() => setPick({ ...pick, chosen: shot.n })}
                      className={`flex flex-col items-center gap-1.5 rounded-lg border-2 p-1.5 text-xs outline-none transition-colors focus-visible:ring-2 focus-visible:ring-ring ${
                        chosen ? "border-primary bg-primary/10" : "border-transparent hover:bg-muted"
                      } ${shot.usable ? "" : "cursor-not-allowed opacity-40"}`}
                    >
                      {shot.preview ? (
                        <img
                          src={fileUrl(shot.preview)}
                          alt={`Shot ${shot.n}`}
                          className="aspect-[9/16] w-full rounded-md bg-black object-cover"
                        />
                      ) : (
                        <span className="flex aspect-[9/16] w-full items-center justify-center rounded-md bg-muted">
                          <FilmIcon className="size-4 text-muted-foreground" />
                        </span>
                      )}
                      <span className="tabular-nums">
                        Shot {shot.n} · {shot.seconds.toFixed(1)} s{shot.usable ? "" : " · too short"}
                      </span>
                    </button>
                  );
                })}
              </div>
            </Dialog.Body>
            <Dialog.Footer>
              <Dialog.Close render={<Button variant="secondary" />}>Cancel</Dialog.Close>
              <Button
                onClick={() => {
                  const card = data.cards.find((c) => c.index === pick.scene);
                  const { src } = pick.found;
                  const shot = pick.chosen;
                  setPick(null);
                  if (card) importShot(card, src, shot);
                }}
              >
                Use shot {pick.chosen}
              </Button>
            </Dialog.Footer>
          </Dialog.Content>
        </Dialog>
      )}

      <div className="flex flex-wrap items-center justify-between gap-3 pt-1">
        <div className="flex flex-wrap gap-2">
          <Button
            variant="secondary"
            onClick={() => revealJob(job).catch((e) => setError(String(e)))}
          >
            <FolderIcon />
            {SHOW_IN_FILES}
          </Button>
          <Button
            variant="ghost"
            onClick={() => {
              setError(null);
              load(true);
            }}
          >
            <RotateCcwIcon />
            Refresh
          </Button>
        </div>
        {missing === 0 && data.total > 0 ? (
          <Button onClick={onNext}>Next: build the video</Button>
        ) : (
          <Button disabled>
            Next: build the video · {missing} {missing === 1 ? "clip" : "clips"} missing
          </Button>
        )}
      </div>
    </div>
  );
}

/** What a finished import says: in, or shorter than the narration it has to cover. */
function importNotice(result: ClipImported, label: string, replaced: boolean): Notice {
  const card = result.cards[result.imported - 1];
  const needs = card?.seconds ?? null;
  const length = `${result.seconds.toFixed(1)} s`;
  if (needs !== null && result.seconds > 0 && result.seconds < needs - SHORT_BY) {
    return {
      tone: "warning",
      title: `${label}: the clip is shorter than its narration`,
      text: `The clip runs ${length} but the narration needs ${needs.toFixed(1)} s. If the download was cut off, download it again and drop it here.`,
    };
  }
  return {
    tone: "success",
    title: `${label}: clip in`,
    text: replaced
      ? `${length}. The previous clip was moved to the old_clips folder.`
      : `${length}, saved as ${card?.file ?? "the scene's clip"}.`,
  };
}

/** What an import of several clips did: how many are in, and every one that needs a look. */
function batchNotice({ done, several, failed, cancelled }: BatchResult, asked: number): Notice {
  const lines = done
    .map((r) => {
      const card = r.cards[r.imported - 1];
      return importNotice(r, `Scene ${r.imported} · ${card?.label ?? ""}`, false);
    })
    .filter((n) => n.tone === "warning")
    .map((n) => `${n.title}. ${n.text}`);
  for (const i of several)
    lines.push(`${fileName(i.src)} holds several shots: drop it alone onto scene ${i.scene} and pick the shot.`);
  for (const { item, why } of failed) lines.push(`${fileName(item.src)}: ${why}`);
  if (cancelled) lines.push("You cancelled the rest.");
  return {
    tone: lines.length === 0 ? "success" : "warning",
    title: `${done.length} of ${asked} clips are in`,
    text: lines.join(" ") || "Every scene you chose has its clip.",
  };
}

/** Cancel came too late: the import had already finished, and its clip stays. */
const finishedBeforeCancel = (card: ClipCard): Notice => ({
  tone: "info",
  title: "The import finished before Cancel",
  text: card.clip
    ? `Scene ${card.index} has the new clip; the previous one is in the old_clips folder. If the download was cut off, drop it again.`
    : `Scene ${card.index} has the new clip. If the download was cut off, drop it again.`,
});

/** After Cancel: the worker puts the scene back as it was before its next answer. */
const cancelledNotice = (card: ClipCard): Notice => ({
  tone: "info",
  title: "Import cancelled",
  text: `Scene ${card.index} is as it was before.`,
});

interface CardProps {
  card: ClipCard;
  /** A file is being dragged over this card. */
  dropOver: boolean;
  /** Some long job runs (this or another): importing waits. */
  busy: boolean;
  /** The running import is for this card. */
  working: boolean;
  /** The worker's latest stage of that import, if any. */
  stage: string | null;
  onChoose: () => void;
  /** Set when Claude (animation) is the video model: the scene is made here, then kept. */
  claude: { job: string; scenes: number; cli: SceneCli; model: string; name: string; onKeep: (path: string) => void } | null;
  /** The chosen video model's short name, for the button. */
  serviceName: string;
  /** Opens the video model; in Takeforge's window its next download is imported onto this scene. */
  onGemini: () => void;
  onCancel: () => void;
}

function SceneClipCard({ card, dropOver, busy, working, stage, onChoose, claude, serviceName, onGemini, onCancel }: CardProps) {
  const [expanded, setExpanded] = useState(false);
  const [copied, setCopied] = useState(false);
  const [copyBlocked, setCopyBlocked] = useState(false);
  const [selectFallback, setSelectFallback] = useState(false);
  const fallbackBox = useRef<HTMLTextAreaElement>(null);

  useEffect(() => {
    if (!copied) return;
    const timer = setTimeout(() => setCopied(false), 1500);
    return () => clearTimeout(timer);
  }, [copied]);

  useEffect(() => {
    if (selectFallback && fallbackBox.current) {
      fallbackBox.current.focus();
      fallbackBox.current.select();
      setSelectFallback(false);
    }
  }, [selectFallback, copyBlocked]);

  const copyPrompt = async () => {
    try {
      await navigator.clipboard.writeText(card.prompt);
      setCopyBlocked(false);
      setCopied(true);
    } catch {
      // Clipboard API refused: show an auto-selected box so Cmd/Ctrl+C works directly.
      setExpanded(true);
      setCopyBlocked(true);
      setSelectFallback(true);
    }
  };

  const parts = [
    card.target !== null ? `action within ~${card.target} s` : null,
    `save as ${card.file}`,
    card.seconds !== null ? `narration ${card.seconds.toFixed(1)} s` : null,
  ].filter(Boolean);

  return (
    <Card
      data-scene={card.index}
      className={`transition-shadow ${dropOver ? "ring-2 ring-primary ring-offset-2 ring-offset-background" : ""}`}
    >
      <Card.Header>
        <Card.Title>
          {card.index} · {card.label}
        </Card.Title>
        <Card.Description>{parts.join(" · ")}</Card.Description>
        <Card.Action>
          {working ? (
            <Badge variant="info">
              <Spinner size="sm" />
              {stage === "add_clip" ? "Importing" : "Reading"}
            </Badge>
          ) : card.clip ? (
            <Badge variant="success">In</Badge>
          ) : (
            <Badge variant="warning" dot>
              Missing
            </Badge>
          )}
        </Card.Action>
      </Card.Header>
      <Card.Content className="flex gap-4">
        <div className="min-w-0 flex-1 space-y-3">
          {card.narration && <p translate="no" className="text-sm italic text-muted-foreground">“{card.narration}”</p>}
          {claude ? (
            <ClaudeMaker card={card} job={claude.job} scenes={claude.scenes} cli={claude.cli} model={claude.model} name={claude.name} busy={busy} onKeep={claude.onKeep} />
          ) : (
          <div className="rounded-lg border bg-muted/30 p-3">
            {copyBlocked ? (
              <>
                <Textarea
                  ref={fallbackBox}
                  readOnly
                  variant="ghost"
                  size="sm"
                  value={card.prompt}
                  minRows={4}
                  maxRows={10}
                  aria-label={`Prompt for scene ${card.index}`}
                  className="font-mono text-xs leading-relaxed"
                />
                <p className="mt-2 text-xs text-warning">
                  Copying was blocked — the prompt is selected above; press Cmd/Ctrl+C.
                </p>
              </>
            ) : (
              <p className={`font-mono text-xs leading-relaxed ${expanded ? "" : "line-clamp-3"}`}>
                {card.prompt}
              </p>
            )}
            <div className="mt-2 flex flex-wrap items-center gap-2">
              <Button
                size="sm"
                disabled={busy}
                onClick={() => {
                  void copyPrompt();
                  onGemini();
                }}
              >
                <ExternalLinkIcon />
                Make in {serviceName}
              </Button>
              <Button variant="outline" size="sm" onClick={copyPrompt}>
                {copied ? <CheckIcon /> : <CopyIcon />}
                {copied ? "Copied" : "Copy prompt"}
              </Button>
              {!copyBlocked && (
                <Button variant="ghost" size="sm" onClick={() => setExpanded((v) => !v)}>
                  {expanded ? "Less" : "Show all"}
                </Button>
              )}
            </div>
          </div>
          )}
        </div>
        <div className="flex w-24 shrink-0 flex-col items-center gap-1.5">
          {card.clip ? (
            <video
              // The file name stays the same when a clip is replaced: a new URL reloads it.
              key={`${card.clip}?${card.modified ?? ""}`}
              src={`${fileUrl(card.clip)}?v=${card.modified ?? 0}#t=1`}
              muted
              playsInline
              preload="metadata"
              aria-label={`Clip for scene ${card.index}`}
              className="aspect-[9/16] w-24 rounded-lg bg-black object-cover"
            />
          ) : (
            <div
              aria-label={`Missing clip ${card.file}`}
              className={`flex aspect-[9/16] w-24 flex-col items-center justify-center gap-1.5 rounded-lg border-2 border-dashed px-2 text-center text-xs text-muted-foreground ${
                dropOver ? "border-primary bg-primary/10" : "border-warning/40 bg-warning/5"
              }`}
            >
              <FilmIcon className={`size-4 ${dropOver ? "text-primary" : "text-warning"}`} />
              <span>{dropOver ? "Drop to import" : "Drop the clip here"}</span>
              <span className="font-mono">{card.file}</span>
            </div>
          )}
          {working ? (
            <Button variant="ghost" size="sm" onClick={onCancel}>
              Cancel
            </Button>
          ) : (
            <Button variant="outline" size="sm" disabled={busy} onClick={onChoose}>
              <UploadIcon />
              {card.clip ? "Replace" : "Choose file"}
            </Button>
          )}
        </div>
      </Card.Content>
    </Card>
  );
}

/** Seconds a drawn scene lasts: the spoken line and a little rest after it. */
const drawnSeconds = (card: ClipCard) =>
  Math.min(20, Math.max(2, card.seconds !== null ? card.seconds + 0.6 : (card.target ?? 5)));

const KINDS = [
  ["drawing", "Drawn scene"],
  ["diagram", "Diagram"],
  ["text", "Moving text"],
] as const;

/** "Make with <CLI>" on one scene card (TF-00094, TF-00187): the CLI draws the scene, the frames
 *  are painted here, and the user sees the clip before keeping it. */
function ClaudeMaker({
  card,
  job,
  scenes,
  cli,
  model,
  name,
  busy,
  onKeep,
}: {
  card: ClipCard;
  job: string;
  scenes: number;
  cli: SceneCli;
  model: string;
  name: string;
  busy: boolean;
  onKeep: (path: string) => void;
}) {
  const [show, setShow] = useState(card.action || card.narration);
  const [kind, setKind] = useState<SceneWish["kind"]>("drawing");
  const [change, setChange] = useState("");
  /** Null = idle; -1 = the CLI is drawing; 0 to 100 = painting. */
  const [percent, setPercent] = useState<number | null>(null);
  const [made, setMade] = useState<{ path: string; at: number; drawing: string } | null>(null);
  const [error, setError] = useState<string | null>(null);
  const gone = useRef(false);
  useEffect(() => {
    gone.current = false;
    return () => {
      gone.current = true;
    };
  }, []);

  const make = async () => {
    setPercent(-1);
    setError(null);
    const seconds = drawnSeconds(card);
    try {
      const reply = await claudeSceneDraw({
        job,
        scene: card.index,
        scenes,
        seconds,
        narration: card.narration,
        show,
        kind,
        cli,
        model,
        previous: made?.drawing,
        change: made ? change : "",
      });
      const drawing = readDrawing(reply);
      const frames: Blob[] = [];
      await paintDrawing(drawing, seconds, async (jpeg, n, total) => {
        // The screen was left: nobody waits for this clip.
        if (gone.current) throw new Error("left");
        frames.push(jpeg);
        setPercent(Math.round(((n + 1) * 100) / total));
      });
      const clip = await claudeSceneClip(job, card.index, FPS, await new Blob(frames).arrayBuffer());
      setMade({ path: clip.path, at: Date.now(), drawing });
      setChange("");
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setPercent(null);
    }
  };

  return (
    <div className="space-y-3 rounded-lg border bg-muted/30 p-3">
      <label className="block text-sm font-medium" htmlFor={`show-${card.index}`}>
        What should it show?{" "}
        <span className="font-normal text-muted-foreground">(from the script; change it if you like)</span>
      </label>
      <Textarea
        id={`show-${card.index}`}
        size="sm"
        value={show}
        minRows={2}
        maxRows={6}
        maxLength={1500}
        onChange={(e) => setShow(e.target.value)}
      />
      <div role="radiogroup" aria-label="Kind of animation" className="flex flex-wrap gap-2">
        {KINDS.map(([id, label]) => (
          <Button
            key={id}
            size="sm"
            role="radio"
            aria-checked={kind === id}
            variant={kind === id ? "secondary" : "outline"}
            onClick={() => setKind(id)}
          >
            {kind === id && <CheckIcon />}
            {label}
          </Button>
        ))}
      </div>
      {made && (
        <>
          <div className="flex flex-wrap items-end gap-3">
            <video
              key={made.at}
              src={`${fileUrl(made.path)}?v=${made.at}#t=1`}
              controls
              loop
              muted
              playsInline
              aria-label={`Animation made by ${name} for scene ${card.index}`}
              className="aspect-[9/16] w-36 rounded-lg bg-black object-cover"
            />
            <Button
              size="sm"
              disabled={busy || percent !== null}
              onClick={() => {
                onKeep(made.path);
                setMade(null);
              }}
            >
              <CheckIcon />
              Keep it
            </Button>
          </div>
          <label className="block text-sm font-medium" htmlFor={`change-${card.index}`}>
            What should change?{" "}
            <span className="font-normal text-muted-foreground">(leave it empty for another idea)</span>
          </label>
          <Textarea
            id={`change-${card.index}`}
            size="sm"
            value={change}
            minRows={1}
            maxRows={4}
            maxLength={500}
            placeholder="Make the drop bigger and let it fall slower"
            onChange={(e) => setChange(e.target.value)}
          />
        </>
      )}
      <div className="flex flex-wrap items-center gap-2">
        <Button
          size="sm"
          variant={made ? "outline" : "default"}
          loading={percent !== null}
          disabled={busy || !show.trim()}
          onClick={() => void make()}
        >
          {made ? (change.trim() ? "Change it" : "Try again") : `Make with ${name}`}
        </Button>
        <span className="text-xs text-muted-foreground" aria-live="polite">
          {percent === null
            ? `Uses your ${name} plan, about one message.`
            : percent < 0
              ? `${name} is drawing the scene. This takes about a minute.`
              : `Making the clip: ${percent}%`}
        </span>
      </div>
      {error && <ErrorText>{error}</ErrorText>}
    </div>
  );
}
