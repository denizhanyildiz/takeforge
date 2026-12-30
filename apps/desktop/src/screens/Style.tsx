/**
 * Settings → Look & sound (TF-00162): speaking speed, subtitles and background music for every
 * video. The values live in the engine folder's `settings.json`, which the worker reads; the
 * worker checks and writes them (`shorts.save_style`), so nothing is kept here.
 *
 * Each change is saved by itself shortly after the last movement; there is no Save button to
 * forget. While a narration or a build runs the page is locked: the worker is busy with it.
 */
import { useEffect, useRef, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { Button } from "@/components/panelui/button";
import { Frame } from "@/components/panelui/frame";
import { Input } from "@/components/panelui/input";
import { Slider } from "@/components/panelui/slider";
import { Switch } from "@/components/panelui/switch";
import { ErrorText } from "@/components/ScreenHeader";
import { Loading } from "@/screens/Studio";
import { useHeavyRun } from "@/lib/heavy";
import { saveStyle, videoStyle, type VideoStyle } from "@/lib/ipc";

const SAMPLE = ["WARM", "THE", "MUG", "BEFORE", "YOU"];

export function Style() {
  const [style, setStyle] = useState<VideoStyle | null>(null);
  const [error, setError] = useState<string | null>(null);
  const busy = useHeavyRun() !== null;
  const waiting = useRef<Partial<VideoStyle>>({});
  const timer = useRef<number | undefined>(undefined);
  const newest = useRef(0);

  const save = () => {
    window.clearTimeout(timer.current);
    const patch = waiting.current;
    waiting.current = {};
    if (Object.keys(patch).length === 0) return;
    const mine = ++newest.current;
    saveStyle(patch).then(
      // Only the newest save's answer is shown, and a change still waiting stays on screen.
      (saved) => {
        if (mine !== newest.current) return;
        setStyle({ ...saved, ...waiting.current });
      },
      (e) => {
        setError(String(e)); // stays until the next change
        videoStyle().then(
          (saved) => mine === newest.current && setStyle({ ...saved, ...waiting.current }),
          () => {},
        );
      },
    );
  };
  const change = (patch: Partial<VideoStyle>) => {
    setError(null);
    setStyle((s) => s && { ...s, ...patch });
    waiting.current = { ...waiting.current, ...patch };
    window.clearTimeout(timer.current);
    timer.current = window.setTimeout(save, 400);
  };
  useEffect(() => {
    videoStyle().then(setStyle, (e) => setError(String(e)));
    return save; // leaving the page keeps the last change
  }, []);

  const chooseMusic = async () => {
    try {
      const file = await open({
        title: "Choose the background music",
        filters: [{ name: "Music", extensions: ["mp3", "m4a", "aac", "wav", "ogg", "flac"] }],
      });
      if (typeof file === "string") change({ music: file });
    } catch (e) {
      setError(`Could not open the file picker: ${e}`);
    }
  };

  if (!style) return error ? <ErrorText>{error}</ErrorText> : <Loading />;
  const color = (label: string, key: "fill" | "outline" | "accent") => (
    <label className="flex items-center gap-2 text-sm">
      <Input
        type="color"
        className="w-14 p-1"
        value={style[key]}
        disabled={busy}
        onChange={(e) => change({ [key]: e.target.value })}
      />
      {label}
    </label>
  );

  return (
    <>
      <p className="text-sm text-muted-foreground">
        For every video from now on. For a finished video, press Build again; a new speaking speed needs a new narration
        first.
      </p>
      {busy && (
        <p className="text-sm text-muted-foreground">A video is being made. You can change these when it is done.</p>
      )}
      {error && <ErrorText>{error}</ErrorText>}
      <Frame>
        <Frame.Header>
          <Frame.Title>Voice</Frame.Title>
        </Frame.Header>
        <Frame.Panel>
          <Frame.Row>
            <Frame.Content className="flex flex-col gap-2 whitespace-normal">
              <Slider
                label="Speaking speed"
                min={0.7}
                max={1.3}
                step={0.05}
                ticks={false}
                format={(v) => `${v.toFixed(2)}×`}
                value={style.speed}
                disabled={busy}
                onValueChange={(speed) => change({ speed })}
              />
              <Frame.Description>The voice itself is chosen under Models.</Frame.Description>
            </Frame.Content>
          </Frame.Row>
        </Frame.Panel>
      </Frame>
      <Frame>
        <Frame.Header>
          <Frame.Title>Subtitles</Frame.Title>
        </Frame.Header>
        <Frame.Panel>
          <Frame.Row>
            <div className="flex w-full min-w-0 flex-wrap gap-6">
              <Preview style={style} />
              <div className="flex min-w-56 flex-1 flex-col gap-3">
                <Slider label="Size" min={40} max={110} step={2} ticks={false} value={style.size} disabled={busy} onValueChange={(size) => change({ size })} />
                <Slider label="Height on the picture" min={300} max={1400} step={20} ticks={false} showValue={false} value={style.height} disabled={busy} onValueChange={(height) => change({ height })} />
                <Slider label="Words at a time" min={1} max={5} step={1} value={style.words} disabled={busy} onValueChange={(words) => change({ words })} />
                <label className="flex items-center justify-between gap-3 text-sm">
                  Colour the word being spoken
                  <Switch size="sm" checked={style.highlight} disabled={busy} onCheckedChange={(highlight) => change({ highlight })} />
                </label>
                <div className="flex flex-wrap gap-4">
                  {color("Text", "fill")}
                  {color("Outline", "outline")}
                  {color("Spoken word", "accent")}
                </div>
              </div>
            </div>
          </Frame.Row>
        </Frame.Panel>
      </Frame>
      <Frame>
        <Frame.Header>
          <Frame.Title>Background music</Frame.Title>
        </Frame.Header>
        <Frame.Panel>
          <Frame.Row>
            <Frame.Content className="whitespace-normal">
              <Frame.Title as="p">{style.music?.split(/[\\/]/).pop() ?? "No music"}</Frame.Title>
              <Frame.Description className="in-data-[slot=frame-content]:whitespace-normal">
                It plays quietly under the voice and repeats if it is shorter than the video. Use music you are allowed to
                publish, or YouTube may claim or mute the video.
              </Frame.Description>
            </Frame.Content>
            <Frame.Actions>
              {style.music && (
                <Button size="sm" variant="ghost" disabled={busy} onClick={() => change({ music: null })}>
                  Remove
                </Button>
              )}
              <Button size="sm" variant="outline" disabled={busy} onClick={chooseMusic}>
                Choose…
              </Button>
            </Frame.Actions>
          </Frame.Row>
          {style.music && (
            <Frame.Row>
              <Frame.Content>
                <Slider
                  label="Music volume"
                  min={0}
                  max={0.5}
                  step={0.02}
                  ticks={false}
                  format={(v) => `${Math.round(v * 200)}%`}
                  value={style.musicLevel}
                  disabled={busy}
                  onValueChange={(musicLevel) => change({ musicLevel })}
                />
              </Frame.Content>
            </Frame.Row>
          )}
        </Frame.Panel>
      </Frame>
    </>
  );
}

/** A 9:16 picture with the subtitle where it will be; the video itself uses the Poppins font. */
function Preview({ style }: { style: VideoStyle }) {
  const scale = 180 / 1080;
  const words = SAMPLE.slice(0, style.words);
  const spoken = Math.min(1, words.length - 1);
  return (
    <figure className="flex w-[180px] flex-col gap-2">
      <div className="relative h-[320px] overflow-hidden rounded-lg border bg-linear-to-b from-muted-foreground/35 to-muted" aria-hidden>
        <p
          className="absolute inset-x-[13px] text-center font-bold leading-tight"
          style={{
            bottom: style.height * scale,
            // ASS sizes count the whole line; Poppins letters are about 1/1.4 of it.
            fontSize: (style.size / 1.4) * scale,
            color: style.fill,
            WebkitTextStroke: `${8 * scale}px ${style.outline}`,
            paintOrder: "stroke fill",
          }}
        >
          {words.map((w, i) => (
            <span key={w} style={style.highlight && words.length > 1 && i === spoken ? { color: style.accent } : undefined}>
              {w}{" "}
            </span>
          ))}
        </p>
      </div>
      <figcaption className="text-xs text-muted-foreground">Rough preview</figcaption>
    </figure>
  );
}
