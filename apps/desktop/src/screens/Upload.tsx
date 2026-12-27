/**
 * Upload panel of the Video stage (TF-00021): the title, description and hashtags the build
 * wrote (or the user's own version, TF-00171), each with a Copy button, the thumbnails to pick from, a way to YouTube Studio, and
 * "Mark as published" with an optional link. The same video also goes on TikTok and Instagram
 * Reels: their captions are made from the YouTube text by the worker (TF-00112). "Make carousel"
 * draws the scenario's steps as 4:5 photo-carousel slides in the job folder (TF-00114).
 *
 * The user uploads the video themselves: Takeforge never signs in to YouTube or automates it
 * (AGENTS.md rule 2). The published mark is a small file in the job folder (`published.json`)
 * written by the worker, which also checks that a link is a YouTube one.
 */
import { dateLocale } from "@/i18n";
import { useEffect, useRef, useState } from "react";
import { CheckIcon, CopyIcon, ExternalLinkIcon, FolderOpenIcon, GalleryHorizontalIcon, PencilIcon, UndoIcon, UploadIcon } from "lucide-react";
import { Badge } from "@/components/panelui/badge";
import { Button } from "@/components/panelui/button";
import { Card } from "@/components/panelui/card";
import { Field } from "@/components/panelui/field";
import { Input } from "@/components/panelui/input";
import { Textarea } from "@/components/panelui/textarea";
import { ErrorText } from "@/components/ScreenHeader";
import {
  carouselMake,
  fileUrl,
  openYoutubeStudio,
  revealJob,
  SHOW_IN_FILES,
  savePublished,
  saveUploadText,
  uploadText,
  type UploadText,
  type UploadWords,
} from "@/lib/ipc";

/** YouTube's limit for a title; the worker checks it too. */
const TITLE_LIMIT = 100;

/** Text being edited, by video: it is still there after a rebuild or a look at another screen. */
const drafts = new Map<string, UploadWords>();

interface Props {
  job: string;
  /** When the video was built: a rebuild reloads the text and the thumbnails. */
  version: number | null;
  /** The published mark changed: refresh the library. */
  onChanged: () => void;
}

export function Upload({ job, version, onChanged }: Props) {
  const [data, setData] = useState<UploadText | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [url, setUrl] = useState("");
  const [saving, setSaving] = useState(false);
  const [drawing, setDrawing] = useState(false);
  const [drawn, setDrawn] = useState(0);
  /** The text being edited; null while it is only shown. */
  const [draft, showDraft] = useState<UploadWords | null>(() => drafts.get(job) ?? null);
  /** Edit text was pressed here: only then the form takes the focus (and the scroll). */
  const pressed = useRef(false);
  const [textError, setTextError] = useState<string | null>(null);
  const setDraft = (text: UploadWords | null) => {
    if (text) drafts.set(job, text);
    else drafts.delete(job);
    showDraft(text);
  };

  useEffect(() => {
    let live = true;
    uploadText(job)
      .then((d) => live && setData(d))
      .catch((e) => live && setError(String(e)));
    return () => {
      live = false;
    };
  }, [job, version]);

  if (!data) return error ? <ErrorText>{error}</ErrorText> : null;
  if (!data.ready)
    return (
      <p className="text-sm text-muted-foreground">
        The upload text is written when the video is built. Build the video again to get it.
      </p>
    );

  const makeCarousel = () => {
    setDrawing(true);
    setError(null);
    carouselMake(job)
      .then((d) => {
        setData(d);
        setDrawn(Date.now());
      })
      .catch((e) => {
        setError(String(e));
        // Show what is on disk now (the earlier slides are kept on a failure).
        uploadText(job).then(setData, () => {});
      })
      .finally(() => setDrawing(false));
  };

  const titleLength = [...(draft?.title.trim() ?? "")].length;
  const original = data.original;
  const isOriginal =
    draft?.title === original?.title &&
    draft?.description === original?.description &&
    draft?.hashtags === original?.hashtags;
  // Nothing to save yet; also what a double click on Edit text hits, as Save text takes its place.
  const unchanged =
    draft?.title === data.title && draft?.description === data.description && draft?.hashtags === data.hashtags;
  const keepText = (text: UploadWords) => {
    setSaving(true);
    setTextError(null);
    saveUploadText(job, text)
      .then((d) => {
        setData(d);
        setDraft(null);
      })
      .catch((e) => setTextError(String(e)))
      .finally(() => setSaving(false));
  };

  const mark = (published: boolean) => {
    setSaving(true);
    setError(null);
    savePublished(job, published, published ? url : undefined)
      .then((d) => {
        setData(d);
        setUrl("");
        onChanged();
      })
      .catch((e) => setError(String(e)))
      .finally(() => setSaving(false));
  };

  return (
    <Card>
      <Card.Header>
        <Card.Title className="flex items-center gap-2">
          Upload to YouTube
          {data.published && (
            <Badge variant="success" size="sm">
              Published
            </Badge>
          )}
        </Card.Title>
        <Card.Description>
          Upload the video in YouTube Studio and paste these in. Takeforge never signs in to YouTube for you.
        </Card.Description>
      </Card.Header>
      <Card.Content className="flex flex-col gap-4">
        {draft ? (
          <form
            className="flex flex-col gap-4"
            onSubmit={(e) => {
              e.preventDefault();
              keepText(draft);
            }}
          >
            <fieldset disabled={saving} className="contents">
              <Field invalid={titleLength > TITLE_LIMIT}>
                <Field.Label>Title</Field.Label>
                <Input autoFocus={pressed.current} value={draft.title} onChange={(e) => setDraft({ ...draft, title: e.target.value })} />
                <Field.Description>
                  {titleLength} of {TITLE_LIMIT} characters
                </Field.Description>
              </Field>
              <Field>
                <Field.Label>Description</Field.Label>
                <Textarea
                  rows={6}
                  value={draft.description}
                  onChange={(e) => setDraft({ ...draft, description: e.target.value })}
                />
              </Field>
              <Field>
                <Field.Label>Hashtags</Field.Label>
                <Input value={draft.hashtags} onChange={(e) => setDraft({ ...draft, hashtags: e.target.value })} />
              </Field>
              {textError && <ErrorText>{textError}</ErrorText>}
              <div className="flex flex-wrap gap-2">
                <Button
                  type="submit"
                  disabled={saving || unchanged || (!isOriginal && (!draft.title.trim() || titleLength > TITLE_LIMIT))}
                >
                  Save text
                </Button>
                <Button
                  type="button"
                  variant="ghost"
                  disabled={saving}
                  onClick={() => {
                    setDraft(null);
                    setTextError(null);
                  }}
                >
                  Cancel
                </Button>
                {original && !isOriginal && (
                  <Button type="button" variant="ghost" disabled={saving} onClick={() => setDraft(original)}>
                    <UndoIcon />
                    Fill in the original text
                  </Button>
                )}
              </div>
            </fieldset>
          </form>
        ) : (
          <>
            <CopyField label="Title" text={data.title} />
            <CopyField label="Description" text={data.description} multiline />
            <CopyField label="Hashtags" text={data.hashtags} />
            <div className="flex flex-wrap items-center gap-2">
              <Button
                size="sm"
                variant="secondary"
                disabled={saving}
                onClick={() => {
                  setTextError(null);
                  pressed.current = true;
                  // Not kept as a draft before something is typed.
                  showDraft({ title: data.title, description: data.description, hashtags: data.hashtags });
                }}
              >
                <PencilIcon />
                Edit text
              </Button>
              {data.edited && (
                <span className="text-xs text-muted-foreground">Your own text. Building again keeps it.</span>
              )}
            </div>
          </>
        )}

        {data.thumbnails.length > 0 && (
          <div className="flex flex-col gap-2">
            <span className="text-sm font-medium">Thumbnails</span>
            <p className="text-xs text-muted-foreground">
              Pick one in YouTube Studio; {SHOW_IN_FILES} opens the folder they are in.
            </p>
            <div className="flex flex-wrap gap-3">
              {data.thumbnails.map((path, i) => (
                <img
                  key={path}
                  src={`${fileUrl(path)}?v=${version ?? 0}`}
                  alt={`Thumbnail ${i + 1}`}
                  className="h-40 rounded-lg border bg-muted object-cover"
                />
              ))}
            </div>
          </div>
        )}

        {data.srt && (
          <div className="flex flex-wrap items-center gap-3 rounded-lg border p-3">
            <div className="flex min-w-64 flex-1 flex-col gap-0.5">
              <span className="text-sm font-medium">Subtitle file (captions.srt)</span>
              <p className="text-xs text-muted-foreground">
                Add it in YouTube Studio under Subtitles, with timing. Viewers can then turn captions on or have
                them translated.
              </p>
            </div>
            <Button variant="ghost" onClick={() => revealJob(job).catch((e) => setError(String(e)))}>
              <FolderOpenIcon />
              {SHOW_IN_FILES}
            </Button>
          </div>
        )}

        <div className="flex flex-col gap-3 rounded-lg border p-3">
          <div className="flex flex-col gap-0.5">
            <span className="text-sm font-medium">Also post it on TikTok or Instagram Reels</span>
            <p className="text-xs text-muted-foreground">
              The same video file works on both. These captions fit each app&apos;s limits; Instagram keeps 5
              hashtags.
            </p>
          </div>
          <CopyField label="TikTok caption" text={data.captions.tiktok} multiline />
          <CopyField label="Instagram Reels caption" text={data.captions.instagram} multiline />
        </div>

        <div className="flex flex-col gap-3 rounded-lg border p-3">
          <div className="flex flex-col gap-0.5">
            <span className="text-sm font-medium">Carousel</span>
            <p className="text-xs text-muted-foreground">
              The steps as 4:5 image slides for an Instagram or TikTok photo post. Drawn on this computer from the
              script; no model is used.
            </p>
          </div>
          {data.carousel.length > 0 && (
            <div className="flex gap-2 overflow-x-auto pb-1">
              {data.carousel.map((path, i) => (
                <img
                  key={path}
                  src={`${fileUrl(path)}?v=${drawn}`}
                  alt={`Carousel slide ${i + 1}`}
                  className="h-40 shrink-0 rounded-lg border bg-muted"
                />
              ))}
            </div>
          )}
          <div className="flex flex-wrap gap-2">
            <Button variant="secondary" disabled={drawing} onClick={makeCarousel}>
              <GalleryHorizontalIcon />
              {drawing ? "Drawing the slides…" : data.carousel.length ? "Draw again" : "Make carousel"}
            </Button>
            {data.carousel.length > 0 && (
              <Button variant="ghost" onClick={() => revealJob(job).catch((e) => setError(String(e)))}>
                <FolderOpenIcon />
                {SHOW_IN_FILES}
              </Button>
            )}
          </div>
        </div>

        <div className="flex flex-wrap gap-2">
          <Button variant="secondary" onClick={() => openYoutubeStudio().catch((e) => setError(String(e)))}>
            <ExternalLinkIcon />
            Open YouTube Studio
          </Button>
        </div>

        {data.published ? (
          <div className="flex flex-wrap items-center gap-3 rounded-lg border p-3 text-sm">
            <CheckIcon className="size-4 text-success" />
            <span className="min-w-0 flex-1">
              Marked published on {new Date(data.published.at).toLocaleDateString(dateLocale())}
              {data.published.url && (
                <span className="block truncate text-muted-foreground">{data.published.url}</span>
              )}
            </span>
            <Button size="sm" variant="ghost" disabled={saving} onClick={() => mark(false)}>
              <UndoIcon />
              Not published
            </Button>
          </div>
        ) : (
          <div className="flex flex-wrap items-end gap-2">
            <Field className="min-w-64 flex-1">
              <Field.Label optional>YouTube link</Field.Label>
              <Input
                value={url}
                placeholder="https://youtube.com/shorts/…"
                onChange={(e) => setUrl(e.target.value)}
              />
            </Field>
            <Button disabled={saving} onClick={() => mark(true)}>
              <UploadIcon />
              Mark as published
            </Button>
          </div>
        )}
        {error && <ErrorText>{error}</ErrorText>}
      </Card.Content>
    </Card>
  );
}

function CopyField({ label, text, multiline }: { label: string; text: string; multiline?: boolean }) {
  const [state, setState] = useState<"idle" | "copied" | "failed">("idle");
  useEffect(() => {
    if (state === "idle") return;
    const timer = setTimeout(() => setState("idle"), 2000);
    return () => clearTimeout(timer);
  }, [state]);
  const copy = () =>
    navigator.clipboard.writeText(text).then(
      () => setState("copied"),
      () => setState("failed"),
    );
  return (
    <div className="flex flex-col gap-1.5">
      <div className="flex items-center justify-between gap-2">
        <span className="text-sm font-medium">{label}</span>
        <Button size="sm" variant="ghost" disabled={!text} onClick={copy}>
          {state === "copied" ? <CheckIcon /> : <CopyIcon />}
          {state === "copied" ? "Copied" : state === "failed" ? "Select and copy it" : "Copy"}
        </Button>
      </div>
      <div
        className={`select-text rounded-lg border bg-muted/40 px-3 py-2 text-sm ${multiline ? "whitespace-pre-wrap" : "truncate"}`}
      >
        {text || <span className="text-muted-foreground">Empty</span>}
      </div>
    </div>
  );
}
