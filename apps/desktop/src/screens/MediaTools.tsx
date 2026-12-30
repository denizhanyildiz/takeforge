/**
 * The "Media tools" card: installs Takeforge's own Python environment for voice, subtitles and
 * video, with progress. Used by Settings → Video engine and by the first-run card (`Setup`).
 */
import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { Button } from "@/components/panelui/button";
import { Frame } from "@/components/panelui/frame";
import { Micro } from "@/components/panelui/micro";
import { ErrorText } from "@/components/ScreenHeader";
import { workEnded } from "@/lib/attention";
import { mediaEnvInstall, mediaEnvStatus, type MediaEnv } from "@/lib/ipc";

interface Progress {
  step: number;
  of: number;
  label: string;
  line: string;
}

// The install takes minutes, so it outlives the screen that started it: where it is and why the
// last one failed are kept here for the next time the card opens.
let running: Promise<string> | null = null;
let reached: Progress | null = null;
let failure: string | null = null;

function startInstall(): Promise<string> {
  if (running) return running;
  reached = null;
  failure = null;
  const startedAt = Date.now();
  const off = listen<Progress>("media-setup", (e) => {
    reached = e.payload;
  });
  running = mediaEnvInstall()
    .catch((e) => {
      failure = String(e);
      throw e;
    })
    .finally(() => {
      running = null;
      workEnded(startedAt);
      void off.then((f) => f());
    });
  return running;
}

/** "Media tools" (TF-00097): Takeforge's own Python environment for voice, subtitles and video. */
export function MediaTools({
  title = "Media tools",
  python,
  onInstalled,
}: {
  title?: string;
  /** The Python the media worker runs with now. */
  python: string | null;
  onInstalled: () => Promise<void>;
}) {
  const [env, setEnv] = useState<MediaEnv | null>(null);
  const [busy, setBusy] = useState(false);
  const [progress, setProgress] = useState<Progress | null>(running && reached);
  const [error, setError] = useState<string | null>(failure);

  useEffect(() => {
    mediaEnvStatus().then(setEnv, (e) => setError(String(e)));
    const off = listen<Progress>("media-setup", (e) =>
      setProgress(e.payload),
    );
    return () => {
      void off.then((f) => f());
    };
  }, []);

  const follow = (install: Promise<string>) => {
    setBusy(true);
    setError(null);
    install
      .then(async () => {
        setEnv(await mediaEnvStatus());
        await onInstalled();
      })
      .catch((e) => setError(String(e)))
      .finally(() => setBusy(false));
  };
  const install = () => {
    setProgress(null);
    follow(startInstall());
  };
  // Opened again while the install goes on: show it instead of offering to start another.
  useEffect(() => {
    if (running) follow(running);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const own = env?.python ?? null;
  const inUse = own !== null && own === python;
  return (
    <Frame>
      <Frame.Header>
        <Frame.Title>{title}</Frame.Title>
      </Frame.Header>
      <Frame.Panel>
        <Frame.Row>
          <Frame.Content className="whitespace-normal">
            <Frame.Title as="p">{!env && !error ? "Checking…" : inUse ? "Takeforge's own media tools are in use" : own ? "Installed" : "Not installed"}</Frame.Title>
            {env?.supported !== false && <Frame.Description className="in-data-[slot=frame-content]:overflow-visible in-data-[slot=frame-content]:text-clip in-data-[slot=frame-content]:whitespace-normal">
              {inUse
                ? "Voice, subtitles and video run in Takeforge's own environment, with its own FFmpeg if this computer has none."
                : "Takeforge can set up its own environment for voice, subtitles and video (about 1 GB, a few minutes). Your engine folder keeps its settings, music and videos."}
            </Frame.Description>}
          </Frame.Content>
          {env?.supported && <Frame.Actions>
            {/* Shown in use too: Update fetches what is missing (e.g. FFmpeg, TF-00118). */}
            <Button size="sm" variant={inUse ? "secondary" : undefined} onClick={install} loading={busy} disabled={busy || env === null || (!env.base && !env.canDownload)}>
              {inUse ? "Update" : own ? "Use and update" : "Install media tools"}
            </Button>
          </Frame.Actions>}
        </Frame.Row>
        {busy && progress && (
          <Frame.Row>
            <Frame.Content className="whitespace-normal">
              <Micro size="sm">
                <Micro.Progress value={progress.step - 1} max={progress.of} label={`Step ${progress.step} of ${progress.of}: ${progress.label}`} />
              </Micro>
              <Frame.Description className="mt-1 truncate font-mono text-xs">{progress.line || "…"}</Frame.Description>
            </Frame.Content>
          </Frame.Row>
        )}
        {env?.supported === false && (
          <Frame.Row>
            <Frame.Content className="whitespace-normal">
              <ErrorText>
                This is the Intel version of Takeforge, and the voice and video tools do not exist for Intel Macs. You
                can write and check scenarios here, but making videos needs a Mac with Apple Silicon (M1 or later) or a
                Windows computer. If this Mac has Apple Silicon, install the download that ends in _aarch64.dmg instead.
              </ErrorText>
            </Frame.Content>
          </Frame.Row>
        )}
        {env !== null && env.supported && !env.base && !own && env.canDownload && (
          <Frame.Row>
            <Frame.Content className="whitespace-normal">
              <Frame.Description>No Python 3.12 was found on this computer, so the install downloads one first (about 22 MB).</Frame.Description>
            </Frame.Content>
          </Frame.Row>
        )}
        {env !== null && env.supported && !env.base && !own && !env.canDownload && (
          <Frame.Row>
            <Frame.Content className="whitespace-normal">
              <ErrorText>Takeforge needs Python 3.12 or newer on this computer. Install it from python.org, then open this page again.</ErrorText>
            </Frame.Content>
          </Frame.Row>
        )}
        {error && (
          <Frame.Row>
            <Frame.Content className="whitespace-normal">
              <ErrorText>{error}</ErrorText>
            </Frame.Content>
          </Frame.Row>
        )}
      </Frame.Panel>
    </Frame>
  );
}
