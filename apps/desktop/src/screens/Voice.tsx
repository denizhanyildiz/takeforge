/**
 * Voice stage (TF-00011): make the narration, then listen to it scene by scene.
 *
 * Making it runs Kokoro in the media worker (about a minute) and also writes the clip brief, so
 * the Clips stage can follow. The worker only reports which part started (`narration`, then
 * `brief`), so the screen shows that and the elapsed time instead of an invented percentage.
 * The run lives in `lib/heavy`, so leaving the stage and coming back still shows it.
 *
 * Playback: the timeline runs its own clock while playing; the audio element runs beside it and
 * is re-synced only when the two drift apart (a scrub), which keeps playback smooth.
 */
import { useCallback, useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { MicIcon, PauseIcon, PlayIcon, RotateCcwIcon, XIcon } from "lucide-react";
import { Alert } from "@/components/panelui/alert";
import { AlertDialog } from "@/components/panelui/alert-dialog";
import { Button } from "@/components/panelui/button";
import { Card } from "@/components/panelui/card";
import { Frame } from "@/components/panelui/frame";
import { Micro } from "@/components/panelui/micro";
import { Spinner } from "@/components/panelui/spinner";
import { Timeline } from "@/components/panelui/timeline";
import { ErrorText } from "@/components/ScreenHeader";
import { Loading } from "@/screens/Studio";
import { CANCELLED, cancelJob, fileUrl, narration, prepareJob, type Narration } from "@/lib/ipc";
import { voiceName } from "@/lib/voices";
import { runHeavy, takeFailure, useHeavyRun, type HeavyRun } from "@/lib/heavy";

interface Props {
  job: string;
  /** Clips already imported: making the narration again changes the lengths they were made for. */
  clipsDone: number;
  /** The job's files changed (narration made): refresh the jobs list. */
  onChanged: () => void;
  /** Go on to the Clips stage. */
  onNext: () => void;
}

const secs = (s: number) => `${s.toFixed(1)} s`;

export default function Voice({ job, clipsDone, onChanged, onNext }: Props) {
  const run = useHeavyRun();
  const [data, setData] = useState<Narration | null>(null);
  const [error, setError] = useState<string | null>(null);
  // A run that failed while this screen was closed still says why when it opens again.
  useEffect(() => {
    const failure = takeFailure(job, "narration");
    if (failure) setError(failure);
  }, [job]);
  const [confirmAgain, setConfirmAgain] = useState(false);
  // A run outlives the screen: only a screen that is still open may take its failure message.
  const open = useRef(true);
  useEffect(() => {
    open.current = true;
    return () => {
      open.current = false;
    };
  }, []);
  // Changes after every new recording so the audio element does not replay a cached file.
  const [version, setVersion] = useState(0);

  // Keeps any error on screen: after a failed run the reload must not hide why it failed.
  const load = useCallback(() => {
    narration(job)
      .then(setData)
      .catch((e) => setError(String(e)));
  }, [job]);
  useEffect(load, [load]);

  const busy = run !== null;
  const mine = run?.job === job;

  // Opened while a run was going: when it ends, pick up its result or why it failed.
  const wasMine = useRef(mine);
  useEffect(() => {
    if (wasMine.current && !mine) {
      const failure = takeFailure(job, "narration");
      if (failure) setError(failure);
      load();
    }
    wasMine.current = mine;
  }, [mine, job, load]);

  const make = () => {
    setError(null);
    runHeavy(job, "narration", () => prepareJob(job), CANCELLED)
      .then((n) => {
        setData(n);
        setVersion((v) => v + 1);
        onChanged();
      })
      .catch((e) => {
        if (!open.current) return; // the next Voice screen for this job shows it
        if (String(e) !== CANCELLED) {
          setError(String(e));
          takeFailure(job, "narration"); // shown here; do not show it again on the next visit
        }
        load();
      });
  };

  if (mine) return <Working run={run} scenes={data?.scenes.length ?? 0} />;
  if (!data) return error ? <ErrorText>{error}</ErrorText> : <Loading />;

  const blocked = busy && !mine ? "Another long job is running. This one can start when it is done." : null;

  if (!data.ready)
    return (
      <Card className="mx-auto max-w-xl">
        <Card.Header>
          <Card.Title>Make the narration</Card.Title>
          <Card.Description>
            Takeforge reads the script aloud with the narrator voice, on this Mac, and works out how long
            each scene is. The clip cards come from those lengths. It usually takes under a minute.
          </Card.Description>
        </Card.Header>
        <Card.Content className="flex flex-col items-start gap-3">
          <div className="flex items-center gap-3">
            <Button onClick={make} disabled={busy}>
              <MicIcon />
              Make narration
            </Button>
            <span className="text-sm text-muted-foreground">
              {data.scenes.length} scenes and the outro{data.voice && ` · ${voiceName(data.voice)}`}
            </span>
          </div>
          {blocked && <p className="text-sm text-muted-foreground">{blocked}</p>}
          {error && <ErrorText>{error}</ErrorText>}
        </Card.Content>
      </Card>
    );

  return (
    <div className="mx-auto flex max-w-4xl flex-col gap-6">
      <div className="flex flex-wrap items-end gap-4">
        <div className="min-w-0 flex-1">
          <h2 className="text-lg font-semibold">Narration</h2>
          <p className="mt-1 text-sm text-muted-foreground">
            {secs(data.duration)} in {data.scenes.length} scenes. Listen once; if a word sounds wrong, fix it in
            the script and make it again.
          </p>
        </div>
        <div className="flex shrink-0 gap-2">
          <Button variant="secondary" onClick={() => (clipsDone > 0 ? setConfirmAgain(true) : make())} disabled={busy}>
            <RotateCcwIcon />
            Make again
          </Button>
          <Button onClick={onNext}>Next: clips</Button>
        </div>
      </div>
      {data.stale && (
        <Alert tone="warning">
          <Alert.Icon />
          <Alert.Title>The script or the language changed after this narration was made</Alert.Title>
          <Alert.Description>Make it again so the voice, the captions and the clip lengths match the script.</Alert.Description>
        </Alert>
      )}
      {blocked && <p className="text-sm text-muted-foreground">{blocked}</p>}
      {error && <ErrorText>{error}</ErrorText>}
      {data.audio && <Listen key={version} data={data} src={`${fileUrl(data.audio)}?v=${version}`} />}
      <AlertDialog open={confirmAgain} onOpenChange={setConfirmAgain}>
        <AlertDialog.Content tone="warning">
          <AlertDialog.Title>Make the narration again?</AlertDialog.Title>
          <AlertDialog.Description>
            {clipsDone} {clipsDone === 1 ? "clip was" : "clips were"} made for the current scene lengths. A new
            recording can change them, so check the clip lengths on the Clips stage afterwards. The clips
            themselves are kept.
          </AlertDialog.Description>
          <AlertDialog.Footer>
            <AlertDialog.Cancel />
            <AlertDialog.Action
              onClick={() => {
                setConfirmAgain(false);
                make();
              }}
            >
              Make again
            </AlertDialog.Action>
          </AlertDialog.Footer>
        </AlertDialog.Content>
      </AlertDialog>
    </div>
  );
}

/** The narration on a timeline (scenes over the waveform) and the scene list with play buttons. */
function Listen({ data, src }: { data: Narration; src: string }) {
  const audio = useRef<HTMLAudioElement>(null);
  const [time, setTime] = useState(0);
  const [playing, setPlaying] = useState(false);
  const [playError, setPlayError] = useState<string | null>(null);
  const [box, zoom, setZoom] = useFitZoom(data.duration);
  /** Whether playback was started, known at once (the state above lags a render behind). */
  const running = useRef(false);

  const lengths = data.scenes.map((s) => s.seconds ?? 0);
  const starts = lengths.map((_, i) => lengths.slice(0, i).reduce((a, b) => a + b, 0));
  const current = starts.reduce((found, start, i) => (start <= time ? i : found), 0);

  const play = (on: boolean) => {
    const el = audio.current;
    if (!el) return;
    running.current = on;
    if (on) {
      el.currentTime = time >= data.duration - 0.05 ? 0 : time;
      el.play().catch(() => {
        running.current = false;
        setPlaying(false);
      });
    } else el.pause();
    setPlaying(on);
  };
  const seek = (t: number) => {
    const el = audio.current;
    // While playing, the sound is the clock: the timeline's own clock may run ahead while the
    // audio starts or buffers, and re-syncing the sound to it would make it jump back and forth.
    if (el && running.current && !el.paused) {
      setTime(Math.min(el.currentTime, data.duration));
      return;
    }
    setTime(t);
    if (el && Math.abs(el.currentTime - t) > 0.3) el.currentTime = t;
  };
  const playScene = (i: number) => {
    const start = starts[i] ?? 0;
    setTime(start);
    const el = audio.current;
    if (!el) return;
    el.currentTime = start;
    running.current = true;
    el.play().catch(() => {
        running.current = false;
        setPlaying(false);
      });
    setPlaying(true);
  };

  return (
    <>
      <audio
        ref={audio}
        src={src}
        preload="auto"
        onEnded={() => {
          running.current = false;
          setPlaying(false);
        }}
        onError={() => setPlayError("The narration could not be played. Make it again.")}
      />
      {playError && <ErrorText>{playError}</ErrorText>}
      <div ref={box}>
        {zoom > 0 && (
          <Timeline
            duration={data.duration}
            time={time}
            onTimeChange={seek}
            playing={playing}
            onPlayingChange={play}
            zoom={zoom}
            onZoomChange={setZoom}
            readOnly
          >
            <Timeline.Header>
              <Button variant="ghost" size="icon-sm" aria-label={playing ? "Pause" : "Play"} onClick={() => play(!playing)}>
                {playing ? <PauseIcon /> : <PlayIcon />}
              </Button>
              <Timeline.Time />
              <Timeline.Zoom className="ml-auto" />
            </Timeline.Header>
            <Timeline.Viewport>
              <Timeline.Ruler />
              <Timeline.Track label="Scenes">
                {data.scenes.map((s, i) => (
                  <Timeline.Clip
                    key={s.index}
                    start={starts[i] ?? 0}
                    end={(starts[i] ?? 0) + (lengths[i] ?? 0)}
                    color={s.label === "Outro" ? "chart-3" : i === 0 ? "warning" : "info"}
                    label={`Scene ${s.index}`}
                  >
                    <Timeline.ClipLabel>
                      {s.index} · {s.label}
                    </Timeline.ClipLabel>
                  </Timeline.Clip>
                ))}
              </Timeline.Track>
              <Timeline.Track size="lg" label="Narration">
                <Timeline.Clip start={0} end={data.duration} color="primary" label="Narration">
                  <Timeline.Waveform peaks={data.peaks} />
                </Timeline.Clip>
              </Timeline.Track>
              <Timeline.Playhead />
            </Timeline.Viewport>
          </Timeline>
        )}
      </div>

      <Frame>
        <Frame.Header>
          <Frame.Title>Scenes</Frame.Title>
          <Frame.Action>{secs(data.duration)}</Frame.Action>
        </Frame.Header>
        <Frame.Panel>
          {data.scenes.map((s, i) => (
            <Frame.Row key={s.index} className={playing && i === current ? "bg-accent/60" : undefined}>
              <Frame.Media>
                <Button variant="ghost" size="icon-sm" aria-label={`Play scene ${s.index}`} onClick={() => playScene(i)}>
                  <PlayIcon />
                </Button>
              </Frame.Media>
              <Frame.Content>
                <Frame.Title>
                  {s.index} · {s.label}
                </Frame.Title>
                <Frame.Description><span translate="no">{s.narration}</span></Frame.Description>
              </Frame.Content>
              <Frame.Actions>
                <span className="font-mono text-xs text-muted-foreground">{secs(lengths[i] ?? 0)}</span>
              </Frame.Actions>
            </Frame.Row>
          ))}
        </Frame.Panel>
      </Frame>
    </>
  );
}

/**
 * Pixels per second that make `duration` fill the box's width (the user can still zoom). The
 * timeline is only drawn once the width is known, so it never flashes at a wrong scale.
 */
function useFitZoom(duration: number) {
  const box = useRef<HTMLDivElement>(null);
  const [zoom, setZoom] = useState(0);
  useLayoutEffect(() => {
    const el = box.current;
    if (!el || duration <= 0) return;
    // Room for the track's padding and the playhead's head at the end.
    const fit = () => setZoom((z) => z || Math.max(2, Math.floor((el.clientWidth - 32) / duration)));
    fit();
    const observer = new ResizeObserver(fit);
    observer.observe(el);
    return () => observer.disconnect();
  }, [duration]);
  return [box, zoom, setZoom] as const;
}

/** A long step in the worker: what is happening, how long it has taken, and a way to stop it. */
function Working({ run, scenes }: { run: HeavyRun; scenes: number }) {
  const [now, setNow] = useState(Date.now());
  const [stopping, setStopping] = useState(false);
  useEffect(() => {
    const timer = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(timer);
  }, []);
  const elapsed = Math.max(0, Math.floor((now - run.startedAt) / 1000));
  const detail: ReactNode =
    run.stage === "brief"
      ? "Writing the clip cards from the scene lengths."
      : `Reading ${scenes || "the"} scenes aloud and timing them. Usually under a minute.`;
  return (
    <Card className="mx-auto max-w-xl">
      <Card.Content className="flex flex-col items-center gap-4 py-10 text-center">
        <Spinner className="size-6 text-primary" />
        <div>
          <p className="font-medium">Making the narration…</p>
          <p className="mt-1 text-sm text-muted-foreground">{detail}</p>
        </div>
        <Micro size="sm">
          <Micro.Label>Elapsed</Micro.Label>
          <Micro.Mono>{`${Math.floor(elapsed / 60)}:${String(elapsed % 60).padStart(2, "0")}`}</Micro.Mono>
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
      </Card.Content>
    </Card>
  );
}
