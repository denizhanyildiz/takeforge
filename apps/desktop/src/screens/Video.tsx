/**
 * Video stage (TF-00020): build `video.mp4` from the clips and the narration, then watch it.
 *
 * Building runs the legacy steps in the media worker (fit each clip to its scene, join, word-timed
 * subtitles, mix with music, thumbnails, upload text), usually a few minutes. The worker reports
 * each step as it starts, and the clip fitting scene by scene, so the screen shows real progress
 * instead of an invented percentage. The run lives in `lib/heavy`: leaving the stage keeps it,
 * and Cancel stops the worker with its FFmpeg; the video built before stays until a new one is
 * complete (the worker undoes a stopped build).
 */
import { useCallback, useEffect, useRef, useState } from "react";
import { ClapperboardIcon, DownloadIcon, FilmIcon, FolderIcon, MicIcon, RotateCcwIcon, XIcon } from "lucide-react";
import { Alert } from "@/components/panelui/alert";
import { Button } from "@/components/panelui/button";
import { Card } from "@/components/panelui/card";
import { Micro } from "@/components/panelui/micro";
import { Spinner } from "@/components/panelui/spinner";
import { Steps } from "@/components/panelui/steps";
import { ErrorText } from "@/components/ScreenHeader";
import { Loading } from "@/screens/Studio";
import { Upload } from "@/screens/Upload";
import {
  assembleJob,
  CANCELLED,
  cancelJob,
  fileUrl,
  revealJob,
  SHOW_IN_FILES,
  videoStage,
  type VideoStage,
} from "@/lib/ipc";
import { saveVideoCopy } from "@/lib/saveCopy";
import { runHeavy, takeFailure, useHeavyRun, type HeavyRun } from "@/lib/heavy";

interface Props {
  job: string;
  /** The video's title: the name of a saved copy. */
  title: string;
  /** The jobs list says this video is finished. */
  done: boolean;
  /** The job's files changed (video built): refresh the jobs list. */
  onChanged: () => void;
  /** Go to the Clips stage (clips missing). */
  onClips: () => void;
  /** Go to the Voice stage (no narration yet). */
  onVoice: () => void;
}

/** Kind of the build run in the `heavy` store. */
const BUILD = "assembly";

/** The worker's steps, in order, as the user reads them. */
const STEPS: { stage: string; title: string; detail: string }[] = [
  { stage: "fit", title: "Fit the clips", detail: "Each clip is trimmed to its scene's narration." },
  { stage: "join", title: "Join", detail: "The scenes become one video." },
  { stage: "subtitles", title: "Subtitles", detail: "Each word is timed to the voice." },
  { stage: "mix", title: "Sound", detail: "Narration and music, at YouTube loudness." },
  { stage: "thumbnails", title: "Thumbnails", detail: "Cover pictures from the best scenes." },
  { stage: "upload_text", title: "Upload text", detail: "Title, description and hashtags." },
];

const clock = (seconds: number) =>
  `${Math.floor(seconds / 60)}:${String(Math.floor(seconds % 60)).padStart(2, "0")}`;

export default function Video({ job, title, done, onChanged, onClips, onVoice }: Props) {
  const run = useHeavyRun();
  const [data, setData] = useState<VideoStage | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [cancelled, setCancelled] = useState(false);
  const open = useRef(true);
  useEffect(() => {
    open.current = true;
    return () => {
      open.current = false;
    };
  }, []);

  // Keeps any error on screen: after a failed build the reload must not hide why it failed.
  const load = useCallback(() => {
    videoStage(job)
      .then((stage) => {
        if (open.current) setData(stage);
      })
      .catch((e) => {
        if (open.current) setError(String(e));
      });
  }, [job]);
  useEffect(load, [load]);

  // A build that failed while this screen was closed still says why when it opens again.
  useEffect(() => {
    const failure = takeFailure(job, BUILD);
    if (failure) setError(failure);
  }, [job]);

  const busy = run !== null;
  const mine = run?.job === job && run.kind === BUILD;

  // Opened while a build was going: when it ends, pick up its result or why it failed.
  const wasMine = useRef(mine);
  useEffect(() => {
    if (wasMine.current && !mine) {
      const failure = takeFailure(job, BUILD);
      if (failure) setError(failure);
      load();
      onChanged();
    }
    wasMine.current = mine;
  }, [mine, job, load, onChanged]);

  // Reading the stage gave back the video of a stopped build: the list must say so too.
  const givenBack = Boolean(data?.video) && !done && !busy;
  useEffect(() => {
    if (givenBack) onChanged();
  }, [givenBack, onChanged]);

  const build = () => {
    setError(null);
    setCancelled(false);
    runHeavy(job, BUILD, () => assembleJob(job), CANCELLED)
      .then((stage) => {
        if (open.current) {
          setData(stage);
          if (stage.warning) setError(stage.warning);
        }
        onChanged();
      })
      .catch((e) => {
        onChanged(); // the library shows the step the worker left the job at
        if (!open.current) return; // the next Video screen for this job shows it
        if (String(e) === CANCELLED) setCancelled(true);
        else {
          setError(String(e));
          takeFailure(job, BUILD); // shown here; not again on the next visit
        }
        load();
      });
  };

  if (mine) return <Building run={run} />;
  if (!data) return error ? <ErrorText>{error}</ErrorText> : <Loading />;

  const blocked = busy ? "Another long job is running. The video can be built when it is done." : null;

  if (!data.video && !data.narrated)
    return (
      <Card className="mx-auto max-w-xl">
        <Card.Header>
          <Card.Title>Make the narration first</Card.Title>
          <Card.Description>The video is built on the narration and the clips made for it.</Card.Description>
        </Card.Header>
        <Card.Content>
          <Button onClick={onVoice}>
            <MicIcon />
            Go to Voice
          </Button>
        </Card.Content>
      </Card>
    );

  if (!data.video)
    return (
      <Card className="mx-auto max-w-xl">
        <Card.Header>
          <Card.Title>Build the video</Card.Title>
          <Card.Description>
            Takeforge fits every clip to its scene, joins them, adds subtitles, the narration and music, and
            makes the thumbnails and the upload text, on this Mac. It usually takes a few minutes.
          </Card.Description>
        </Card.Header>
        <Card.Content className="flex flex-col items-start gap-3">
          {data.missing.length > 0 ? (
            <Alert tone="warning">
              <Alert.Icon />
              <Alert.Title>
                {data.missing.length} {data.missing.length === 1 ? "clip is" : "clips are"} missing
              </Alert.Title>
              <Alert.Description>
                {data.missing.map((m) => `${m.index} · ${m.label}`).join(", ")}
              </Alert.Description>
              <Alert.Actions>
                <Button size="sm" variant="secondary" onClick={onClips}>
                  <FilmIcon />
                  Go to Clips
                </Button>
              </Alert.Actions>
            </Alert>
          ) : (
            <Button onClick={build} disabled={busy}>
              <ClapperboardIcon />
              Build the video
            </Button>
          )}
          {blocked && <p className="text-sm text-muted-foreground">{blocked}</p>}
          {cancelled && <p className="text-sm text-muted-foreground">Building was cancelled; nothing was kept.</p>}
          {error && <ErrorText>{error}</ErrorText>}
        </Card.Content>
      </Card>
    );

  return (
    <div className="mx-auto flex max-w-4xl flex-col gap-5">
      <div className="flex flex-wrap items-end gap-4">
        <div className="min-w-0 flex-1 basis-60">
          <h2 className="text-lg font-semibold">Video</h2>
          <p className="mt-1 text-sm text-muted-foreground">
            {data.duration > 0 ? `${clock(data.duration)} · ` : ""}Watch it once before you upload it.
          </p>
        </div>
        <div className="flex shrink-0 flex-wrap gap-2">
          <Button variant="secondary" onClick={() => revealJob(job).catch((e) => setError(String(e)))}>
            <FolderIcon />
            {SHOW_IN_FILES}
          </Button>
          <Button variant="secondary" onClick={() => void saveVideoCopy(job, title)}>
            <DownloadIcon />
            Save a copy…
          </Button>
          <Button variant="outline" onClick={build} disabled={busy || !data.ready}>
            <RotateCcwIcon />
            Build again
          </Button>
        </div>
      </div>

      {data.stale && (
        <Alert tone="warning">
          <Alert.Icon />
          <Alert.Title>A clip or the narration changed after this video was built</Alert.Title>
          <Alert.Description>Build it again so the video has the latest clips and narration.</Alert.Description>
        </Alert>
      )}
      {data.restyled && !data.stale && (
        <Alert tone="info">
          <Alert.Icon />
          <Alert.Title>You changed the look or the music after this video was built</Alert.Title>
          <Alert.Description>Build it again to use the new subtitles and music. The video below keeps the old ones.</Alert.Description>
        </Alert>
      )}
      {cancelled && (
        <Alert tone="info">
          <Alert.Icon />
          <Alert.Title>Building was cancelled</Alert.Title>
          <Alert.Description>The video below is the one built before.</Alert.Description>
        </Alert>
      )}
      {blocked && <p className="text-sm text-muted-foreground">{blocked}</p>}
      {error && <ErrorText>{error}</ErrorText>}

      <video
        key={`${data.video}?${data.modified ?? ""}`}
        src={`${fileUrl(data.video)}?v=${data.modified ?? 0}`}
        poster={data.thumbnails[0] ? fileUrl(data.thumbnails[0]) : undefined}
        controls
        preload="metadata"
        className="mx-auto max-h-[65vh] rounded-xl bg-black"
        onError={() => setError(`This video could not be played here. Use ${SHOW_IN_FILES} to open it.`)}
      />

      <Upload job={job} version={data.modified} onChanged={onChanged} />
    </div>
  );
}

function Building({ run }: { run: HeavyRun }) {
  const [now, setNow] = useState(Date.now());
  const [stopping, setStopping] = useState(false);
  useEffect(() => {
    const timer = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(timer);
  }, []);
  const active = Math.max(
    0,
    STEPS.findIndex((s) => s.stage === run.stage),
  );
  const elapsed = Math.max(0, (now - run.startedAt) / 1000);
  return (
    <Card className="mx-auto max-w-xl">
      <Card.Header>
        <Card.Title className="flex items-center gap-2">
          <Spinner size="sm" className="text-primary" />
          Building the video…
        </Card.Title>
        <Card.Description>
          {run.stage === "fit" && run.index && run.total
            ? `Fitting scene ${run.index} of ${run.total}.`
            : (STEPS[active]?.detail ?? "Starting.")}
        </Card.Description>
      </Card.Header>
      <Card.Content className="flex flex-col gap-5">
        <Steps value={active} orientation="vertical">
          {STEPS.map((step, i) => (
            <Steps.Item key={step.stage} step={i}>
              <Steps.Indicator />
              <Steps.Title>{step.title}</Steps.Title>
            </Steps.Item>
          ))}
        </Steps>
        <div className="flex items-center justify-between">
          <Micro size="sm">
            <Micro.Label>Elapsed</Micro.Label>
            <Micro.Mono>{clock(elapsed)}</Micro.Mono>
          </Micro>
          <Button
            variant="ghost"
            size="sm"
            disabled={stopping}
            onClick={() => {
              setStopping(true);
              void cancelJob();
            }}
          >
            <XIcon />
            {stopping ? "Stopping…" : "Cancel"}
          </Button>
        </div>
      </Card.Content>
    </Card>
  );
}
