/**
 * One picture or GIF on its way (TF-00206): Idea, Drawing (Animation for a GIF), Save. The user's
 * own CLI draws it; every drawing is kept as a version, and the chosen one is shown, changed and
 * saved.
 */
import { useEffect, useState, type FormEvent } from "react";
import { CheckIcon, DownloadIcon, FolderIcon, PlusIcon } from "lucide-react";
import { Button } from "@/components/panelui/button";
import { Card } from "@/components/panelui/card";
import { ChoiceCards } from "@/components/panelui/choice-cards";
import { Field } from "@/components/panelui/field";
import { Select } from "@/components/panelui/select";
import { Spinner } from "@/components/panelui/spinner";
import { Steps } from "@/components/panelui/steps";
import { Textarea } from "@/components/panelui/textarea";
import { RouteSelect } from "@/components/RouteSelect";
import { ErrorText, ScreenHeader } from "@/components/ScreenHeader";
import {
  fileUrl,
  modelsGet,
  pictureChoose,
  pictureIdea,
  pictureReveal,
  SHOW_IN_FILES,
  type LibraryName,
  type Picture as PictureInfo,
  type PictureShape,
  type RouteChoice,
  type RouteOption,
} from "@/lib/ipc";
import { drawPicture, finished, nameOf, PICTURE_STEPS, SHAPES, usePictureWork } from "@/lib/pictures";
import { savePictureCopy } from "@/lib/saveCopy";
import { CLIS } from "@/lib/sceneMaker";

/** Who drew the last picture, kept on this computer. */
const ARTIST_KEY = "takeforge.pictureModel";
const SHAPE_KEY = "takeforge.pictureShape";
const SECONDS = [2, 3, 4, 6];
const IDEA_MAX = 1500;

interface Props {
  /** Null = a new one. */
  picture: PictureInfo | null;
  channel: string;
  library: LibraryName;
  onBack: () => void;
  onNew: () => void;
  onCreated: (picture: PictureInfo) => void;
  /** Its idea, drawing or choice changed, maybe after this screen was left. */
  onChanged: (picture: PictureInfo) => void;
}

export function Picture({ picture, channel, library, onBack, onNew, onCreated, onChanged }: Props) {
  const [stage, setStage] = useState(!picture ? 0 : picture.versions.length > 0 ? 2 : 1);
  const kind = picture?.kind ?? library.kind ?? "picture";
  const reached = !picture ? 0 : picture.versions.length > 0 ? 2 : 1;
  return (
    <section aria-label="Stage" className="flex min-h-0 min-w-0 flex-1 flex-col">
      <header className="flex h-20 shrink-0 items-center border-b px-8">
        <Steps value={stage} onValueChange={setStage} className="mx-auto w-full max-w-2xl" aria-label="Progress">
          {PICTURE_STEPS[kind].map((name, i) => (
            <Steps.Item key={name} step={i} completed={i < Math.max(stage, reached)} reachable={i <= reached}>
              <Steps.Trigger>
                <Steps.Indicator />
                <Steps.Title>{name}</Steps.Title>
              </Steps.Trigger>
            </Steps.Item>
          ))}
        </Steps>
      </header>
      <div className="min-h-0 flex-1 overflow-y-auto px-8 py-6">
        <div className="mx-auto max-w-2xl">
          {stage === 0 || !picture ? (
            <IdeaStep
              picture={picture}
              gif={kind === "gif"}
              channel={channel}
              library={library}
              onBack={onBack}
              onSaved={(p) => {
                (picture ? onChanged : onCreated)(p);
                setStage(1);
              }}
            />
          ) : stage === 1 ? (
            <DrawStep picture={picture} library={library} onBack={onBack} onChanged={onChanged} onNext={() => setStage(2)} />
          ) : (
            <SaveStep picture={picture} library={library} onBack={onBack} onChange={() => setStage(1)} onNew={onNew} />
          )}
        </div>
      </div>
    </section>
  );
}

function IdeaStep({
  picture,
  gif,
  channel,
  library,
  onBack,
  onSaved,
}: Pick<Props, "picture" | "channel" | "library" | "onBack"> & { gif: boolean; onSaved: (picture: PictureInfo) => void }) {
  const [idea, setIdea] = useState(picture?.idea ?? "");
  const [shape, setShape] = useState<PictureShape>(
    () => picture?.shape ?? SHAPES.find((s) => s.id === localStorage.getItem(SHAPE_KEY))?.id ?? "portrait",
  );
  const [seconds, setSeconds] = useState(picture?.seconds ?? 3);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  // The drawing under way is for the idea and shape it was asked with.
  const drawing = usePictureWork(picture?.path ?? "").percent !== null;
  const lengths = SECONDS.map((s) => ({ value: s, label: `${s} seconds` }));

  const submit = async (e: FormEvent) => {
    e.preventDefault();
    if (busy || !idea.trim()) return;
    setBusy(true);
    setError(null);
    try {
      const saved = await pictureIdea({ path: picture?.path ?? null, idea, shape, seconds, channel, library: library.id });
      localStorage.setItem(SHAPE_KEY, shape);
      onSaved(saved);
    } catch (err) {
      setError(String(err));
      setBusy(false);
    }
  };

  return (
    <>
      <ScreenHeader
        title={picture ? "Idea" : gif ? "New GIF" : "New picture"}
        subtitle={gif ? "What should it show, and what moves?" : "What should it show?"}
        back={{ label: library.name, onClick: onBack }}
      />
      <form onSubmit={submit} className="flex flex-col gap-5">
        <Card>
          <Card.Content className="flex flex-col gap-5">
            <Field>
              <Field.Label required>{gif ? "What should the GIF show?" : "What should the picture show?"}</Field.Label>
              <Textarea
                value={idea}
                minRows={3}
                maxRows={8}
                maxLength={IDEA_MAX}
                autoFocus
                placeholder={
                  gif
                    ? "e.g. A kettle on the stove, steam rises and the lid rattles"
                    : "e.g. A cup of tea on a wooden table in the morning light, with the words “Good morning”"
                }
                onChange={(e) => setIdea(e.target.value)}
              />
              <Field.Description>Put words that must appear in it in quotation marks.</Field.Description>
            </Field>
            <div className="flex flex-col gap-2">
              <span id="picture-shape" className="text-sm font-medium">
                Shape
              </span>
              <ChoiceCards value={shape} onValueChange={(v) => setShape(v as PictureShape)} aria-labelledby="picture-shape">
                {SHAPES.map(({ id, label, size }) => (
                  <ChoiceCards.Item key={id} value={id}>
                    <ChoiceCards.Media>
                      <span
                        aria-hidden="true"
                        className="block rounded-sm border-2 border-current"
                        style={{ width: size.w / 40, height: size.h / 40 }}
                      />
                    </ChoiceCards.Media>
                    <ChoiceCards.Label>{label}</ChoiceCards.Label>
                  </ChoiceCards.Item>
                ))}
              </ChoiceCards>
            </div>
            {gif && (
              <Field>
                <Field.Label>Length</Field.Label>
                <Select items={lengths} value={seconds} onValueChange={(v) => v !== null && setSeconds(v)}>
                  <Select.Trigger className="w-44">
                    <Select.Value />
                  </Select.Trigger>
                  <Select.Content>
                    {lengths.map((l) => (
                      <Select.Item key={l.value} value={l.value}>
                        {l.label}
                      </Select.Item>
                    ))}
                  </Select.Content>
                </Select>
                <Field.Description>Then it starts again, without a jump.</Field.Description>
              </Field>
            )}
          </Card.Content>
        </Card>
        {error && <ErrorText>{error}</ErrorText>}
        {drawing && (
          <p className="text-sm text-muted-foreground">Being drawn. This takes a minute or two; you can leave this screen.</p>
        )}
        <Button type="submit" size="lg" className="self-end" disabled={!idea.trim() || drawing} loading={busy}>
          {gif ? "Next: animation" : "Next: drawing"}
        </Button>
      </form>
    </>
  );
}

function DrawStep({
  picture,
  library,
  onBack,
  onChanged,
  onNext,
}: {
  picture: PictureInfo;
  library: LibraryName;
  onBack: () => void;
  onChanged: (picture: PictureInfo) => void;
  onNext: () => void;
}) {
  const { percent, error } = usePictureWork(picture.path);
  const [change, setChange] = useState("");
  const [routes, setRoutes] = useState<RouteOption[] | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [picked, setPicked] = useState<RouteChoice | null>(savedArtist);
  const gif = picture.kind === "gif";
  const shown = finished(picture);
  useEffect(() => {
    let live = true;
    modelsGet().then(
      (v) => live && setRoutes(v.options.filter((r) => CLIS.some((c) => r.provider === `cli:${c.id}`))),
      (e) => {
        if (!live) return;
        setRoutes([]);
        setProblem(String(e));
      },
    );
    return () => {
      live = false;
    };
  }, []);

  const usable = (r: RouteChoice | null) =>
    routes?.find((o) => o.available && o.provider === r?.provider && o.model === r.model);
  const artist = usable(picked) ?? usable({ provider: "cli:claude", model: "opus" }) ?? routes?.find((o) => o.available) ?? null;
  const cli = CLIS.find((c) => artist?.provider === `cli:${c.id}`);
  const working = percent !== null;

  const draw = async () => {
    if (!artist || !cli) return;
    setProblem(null);
    const kept = await drawPicture(picture, cli.id, artist.model, picture.versions.length > 0 ? change : "");
    if (!kept) return;
    setChange("");
    onChanged(kept);
  };

  return (
    <>
      <ScreenHeader
        title={gif ? "Animation" : "Drawing"}
        subtitle={<span translate="no">{picture.idea}</span>}
        back={{ label: library.name, onClick: onBack }}
      />
      <Card>
        <Card.Content className="flex flex-col gap-4">
          {shown && <Preview file={shown} idea={picture.idea} />}
          {picture.versions.length > 1 && (
            <div role="radiogroup" aria-label="Versions" className="flex flex-wrap gap-2">
              {picture.versions.map((file, i) => (
                <button
                  key={file}
                  type="button"
                  role="radio"
                  aria-checked={file === shown}
                  aria-label={`Version ${String(i + 1)}`}
                  disabled={working}
                  onClick={() => pictureChoose(picture.path, nameOf(file)).then(onChanged, (e) => setProblem(String(e)))}
                  className="relative size-16 overflow-hidden rounded-lg border bg-muted outline-none focus-visible:ring-2 focus-visible:ring-ring aria-checked:border-primary aria-checked:ring-1 aria-checked:ring-primary disabled:opacity-60"
                >
                  <img src={fileUrl(file)} alt="" loading="lazy" className="size-full object-contain" />
                  {file === shown && (
                    <CheckIcon className="absolute right-1 top-1 size-4 rounded-full bg-primary p-0.5 text-primary-foreground" />
                  )}
                </button>
              ))}
            </div>
          )}
          {shown && (
            <Field>
              <Field.Label>What should change?</Field.Label>
              <Textarea
                size="sm"
                value={change}
                minRows={1}
                maxRows={5}
                maxLength={500}
                placeholder="Make the background darker"
                onChange={(e) => setChange(e.target.value)}
              />
              <Field.Description>Leave it empty for another idea. The version above stays.</Field.Description>
            </Field>
          )}
          <div className="flex flex-wrap items-center gap-x-3 gap-y-2 text-sm">
            <span className="text-muted-foreground">Drawn by</span>
            {!routes ? (
              <span className="flex items-center gap-2 text-muted-foreground">
                <Spinner className="size-4" /> Looking at the models you can use…
              </span>
            ) : artist ? (
              <RouteSelect
                label="Model that draws"
                value={artist}
                options={routes}
                disabled={working}
                className="min-w-64 max-w-full"
                onPick={(r) => {
                  if (!r) return;
                  localStorage.setItem(ARTIST_KEY, JSON.stringify(r));
                  setPicked(r);
                }}
              />
            ) : (
              !problem && (
                <span>Claude, Codex or Antigravity draws it on your own plan. Connect one of them in Settings → Connected models first.</span>
              )
            )}
          </div>
          <div className="flex flex-wrap items-center gap-3">
            <Button variant={shown ? "outline" : "default"} loading={working} disabled={!artist} onClick={() => void draw()}>
              {!shown ? (gif ? "Make the GIF" : "Draw the picture") : change.trim() ? "Change it" : "Try again"}
            </Button>
            {shown && (
              <Button disabled={working} onClick={onNext}>
                Next: save
              </Button>
            )}
            <span className="text-xs text-muted-foreground" aria-live="polite">
              {percent === null
                ? cli && `Uses your ${cli.name} plan, about one message.`
                : percent < 0
                  ? "Being drawn. This takes a minute or two; you can leave this screen."
                  : `Making the GIF: ${percent}%`}
            </span>
          </div>
          {(error ?? problem) && <ErrorText>{error ?? problem}</ErrorText>}
        </Card.Content>
      </Card>
    </>
  );
}

function savedArtist(): RouteChoice | null {
  try {
    return JSON.parse(localStorage.getItem(ARTIST_KEY) ?? "null") as RouteChoice | null;
  } catch {
    return null;
  }
}

function SaveStep({
  picture,
  library,
  onBack,
  onChange,
  onNew,
}: {
  picture: PictureInfo;
  library: LibraryName;
  onBack: () => void;
  onChange: () => void;
  onNew: () => void;
}) {
  const [error, setError] = useState<string | null>(null);
  const gif = picture.kind === "gif";
  const file = finished(picture);
  return (
    <>
      <ScreenHeader
        title={gif ? "Your GIF is ready" : "Your picture is ready"}
        subtitle={<span translate="no">{picture.idea}</span>}
        back={{ label: library.name, onClick: onBack }}
      />
      <Card>
        <Card.Content className="flex flex-col gap-4">
          {file && <Preview file={file} idea={picture.idea} />}
          <div className="flex flex-wrap gap-2">
            <Button onClick={() => void savePictureCopy(picture)}>
              <DownloadIcon />
              Save a copy…
            </Button>
            <Button variant="outline" onClick={() => pictureReveal(picture.path).catch((e) => setError(String(e)))}>
              <FolderIcon />
              {SHOW_IN_FILES}
            </Button>
            <Button variant="outline" onClick={onChange}>
              Change it
            </Button>
            <Button variant="ghost" className="ml-auto" onClick={onNew}>
              <PlusIcon />
              {gif ? "New GIF" : "New picture"}
            </Button>
          </div>
          {error && <ErrorText>{error}</ErrorText>}
        </Card.Content>
      </Card>
    </>
  );
}

const Preview = ({ file, idea }: { file: string; idea: string }) => (
  <img src={fileUrl(file)} alt={idea} className="max-h-[45vh] max-w-full self-center rounded-xl border" />
);
