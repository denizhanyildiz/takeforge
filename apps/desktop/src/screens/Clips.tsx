/**
 * Clips stage (TF-00018): one card per scene with the full Veo prompt, target length, expected
 * filename and a persistent reminder to start a fresh Gemini chat for every scene.
 *
 * Reads `veo_brief.json` via `shorts.clips` (light; never runs FFmpeg or the narrator). Drag-and-drop
 * clip import and merged-video splitting arrive in TF-00019; until then, missing slots name the
 * target file and a Refresh button re-scans what is on disk.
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
} from "lucide-react";
import { Alert } from "@/components/panelui/alert";
import { Badge } from "@/components/panelui/badge";
import { Button } from "@/components/panelui/button";
import { Card } from "@/components/panelui/card";
import { Micro } from "@/components/panelui/micro";
import { Textarea } from "@/components/panelui/textarea";
import { ErrorText } from "@/components/ScreenHeader";
import { clips, fileUrl, openGemini, revealJob, type ClipCard, type ClipsData } from "@/lib/ipc";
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

export default function Clips({ job, onChanged, onVoice, onNext }: Props) {
  const [data, setData] = useState<ClipsData | null>(null);
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(
    (refreshList = false) => {
      setError(null);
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
      <div className="flex flex-wrap items-end gap-4">
        <div className="min-w-0 flex-1">
          <h2 className="text-lg font-semibold">Clips</h2>
          <p className="mt-1 text-sm text-muted-foreground">
            Copy each scene&apos;s prompt into a new Gemini chat, choose Portrait 9:16 and the length on the card.
          </p>
        </div>
        <div className="flex shrink-0 flex-wrap items-center gap-2">
          <Micro size="sm">
            <Micro.Progress value={data.done} max={Math.max(data.total, 1)} label="Clips in" tone="success" />
          </Micro>
          <Button
            variant="outline"
            onClick={() => openGemini().catch((e) => setError(String(e)))}
          >
            <ExternalLinkIcon />
            Open Gemini
          </Button>
        </div>
      </div>

      <Alert tone="info">
        <Alert.Icon />
        <Alert.Title>A new Gemini chat for every scene</Alert.Title>
        <Alert.Description>
          Paste one prompt per chat, choose Portrait 9:16 and the length on the card. Reusing a chat extends the
          previous video instead of making a new scene; save each clip with no spoken words and no on-screen text.
        </Alert.Description>
      </Alert>

      {data.stale && (
        <Alert tone="warning">
          <Alert.Icon />
          <Alert.Title>The script changed after these clip cards were built</Alert.Title>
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

      <div className="grid gap-4 xl:grid-cols-2">
        {data.cards.map((card) => (
          <SceneClipCard key={card.index} card={card} />
        ))}
      </div>

      <div className="flex flex-wrap items-center justify-between gap-3 pt-1">
        <div className="flex flex-wrap gap-2">
          <Button
            variant="secondary"
            onClick={() => revealJob(job).catch((e) => setError(String(e)))}
          >
            <FolderIcon />
            Show in Finder
          </Button>
          <Button variant="ghost" onClick={() => load(true)}>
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

function SceneClipCard({ card }: { card: ClipCard }) {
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
    card.target !== null ? `Ask for ~${card.target} s` : null,
    `save as ${card.file}`,
    card.seconds !== null ? `narration ${card.seconds.toFixed(1)} s` : null,
  ].filter(Boolean);

  return (
    <Card>
      <Card.Header>
        <Card.Title>
          {card.index} · {card.label}
        </Card.Title>
        <Card.Description>{parts.join(" · ")}</Card.Description>
        <Card.Action>
          {card.clip ? <Badge variant="success">In</Badge> : <Badge variant="warning" dot>Missing</Badge>}
        </Card.Action>
      </Card.Header>
      <Card.Content className="flex gap-4">
        <div className="min-w-0 flex-1 space-y-3">
          {card.narration && <p className="text-sm italic text-muted-foreground">“{card.narration}”</p>}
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
            <div className="mt-2 flex items-center gap-2">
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
        </div>
        {card.clip ? (
          <div className="flex w-24 shrink-0 flex-col items-center gap-1.5">
            <video
              src={fileUrl(card.clip)}
              muted
              playsInline
              preload="metadata"
              aria-label={`Clip for scene ${card.index}`}
              className="aspect-[9/16] w-24 rounded-lg bg-black object-cover"
            />
          </div>
        ) : (
          <div
            aria-label={`Missing clip ${card.file}`}
            className="flex aspect-[9/16] w-24 shrink-0 flex-col items-center justify-center gap-1.5 rounded-lg border-2 border-dashed border-warning/40 bg-warning/5 px-2 text-center text-xs text-muted-foreground"
          >
            <FilmIcon className="size-4 text-warning" />
            <span className="font-mono">{card.file}</span>
          </div>
        )}
      </Card.Content>
    </Card>
  );
}
