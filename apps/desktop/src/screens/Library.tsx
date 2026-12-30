/**
 * Library: the home screen. Every job in the videos folder as a 9:16 card with its cover, step and
 * date; finished videos play in the built-in player, the rest open on the stage where they were
 * left. The list comes from the shell (`App`), which loads it once and on Refresh — no polling
 * (PERFORMANCE.md rule 5). Covers load lazily and off-screen cards skip layout (rule 6).
 */
import { useEffect, useMemo, useState } from "react";
import {
  ClapperboardIcon,
  DownloadIcon,
  FilmIcon,
  FolderIcon,
  FolderInputIcon,
  MoreVerticalIcon,
  PencilIcon,
  PlayIcon,
  PlusIcon,
  RefreshCwIcon,
  SearchIcon,
  Trash2Icon,
} from "lucide-react";
import { AlertDialog } from "@/components/panelui/alert-dialog";
import { Menu } from "@/components/panelui/menu";
import { Switch } from "@/components/panelui/switch";
import { Badge } from "@/components/panelui/badge";
import { Button } from "@/components/panelui/button";
import { Chip } from "@/components/panelui/chip";
import { Input } from "@/components/panelui/input";
import { Spinner } from "@/components/panelui/spinner";
import { ErrorText } from "@/components/ScreenHeader";
import { ChannelBar } from "@/components/ChannelBar";
import { Player } from "@/components/Player";
import {
  channelSave,
  deleteJob,
  fileUrl,
  IS_MAC,
  jobDeleteInfo,
  jobLibrary,
  openPrivacySettings,
  revealJob,
  SHOW_IN_FILES,
  type Channel,
  type DeleteInfo,
  type JobSummary,
  type LibraryName,
  type PipelineSettings,
} from "@/lib/ipc";
import { plain } from "@/i18n";
import { saveVideoCopy } from "@/lib/saveCopy";
import { jobDate, STEP_BADGE } from "@/lib/jobs";
import { Setup } from "@/screens/Setup";

interface Props {
  /** The videos of the open channel. */
  jobs: JobSummary[];
  channels: Channel[];
  /** The open channel, once known. */
  channel: Channel | undefined;
  /** The open library of the channel; null = its first one. */
  library: LibraryName | null;
  onRenameLibrary: () => void;
  /** A channel was added or changed. */
  onChannelSaved: (channel: Channel) => void;
  hint: string | null;
  /** The system refused access to the videos folder: the hint links to the privacy settings. */
  denied: boolean;
  error: string | null;
  /** Why the channels cannot be read; the videos are listed all the same. */
  channelError: string | null;
  onRepairChannels: () => void;
  loading: boolean;
  onRefresh: () => Promise<void>;
  onNewVideo: () => void;
  onOpenJob: (job: JobSummary) => void;
  onOpenSettings: (page: "engine" | "models") => void;
  /** Where the engine is, once known: without a folder or a Python the setup steps show. */
  paths: PipelineSettings | null;
}

/** After this long without a list, the first read is most likely waiting on macOS's access question. */
const ACCESS_PROMPT_MS = 3000;

export function Library({
  jobs,
  channels,
  channel,
  library,
  onRenameLibrary,
  onChannelSaved,
  hint,
  denied,
  error,
  channelError,
  onRepairChannels,
  loading,
  onRefresh,
  onNewVideo,
  onOpenJob,
  onOpenSettings,
  paths,
}: Props) {
  const [filter, setFilter] = useState<string[]>([]);
  const [query, setQuery] = useState("");
  const [playing, setPlaying] = useState<JobSummary | null>(null);
  const [deleting, setDeleting] = useState<JobSummary | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [removing, setRemoving] = useState(false);
  const [slow, setSlow] = useState(false);

  useEffect(() => {
    setSlow(false);
    if (!loading || !IS_MAC) return;
    const timer = window.setTimeout(() => setSlow(true), ACCESS_PROMPT_MS);
    return () => window.clearTimeout(timer);
  }, [loading]);

  const shown = useMemo(() => {
    const q = plain(query.trim());
    return jobs.filter((j) => {
      const done = j.step === "done";
      const byStep =
        filter.length === 0 ||
        (filter.includes("done") && done) ||
        (filter.includes("publish") && done && !j.published) ||
        (filter.includes("progress") && !done);
      return byStep && (q === "" || plain(j.title || j.id).includes(q));
    });
  }, [jobs, filter, query]);

  /** The other libraries of the channel, where a video can go. */
  const moveTo: { id: string | null; name: string }[] = [
    ...(library ? [{ id: null, name: "Videos" }] : []),
    ...(channel?.libraries ?? []).filter((l) => l.id !== library?.id),
  ];

  const open = (job: JobSummary) => (job.video ? setPlaying(job) : onOpenJob(job));

  return (
    <div className="min-h-0 flex-1 overflow-y-auto px-8 py-6">
      <section className="mx-auto flex max-w-6xl flex-col gap-5">
        <header className="flex flex-wrap items-end gap-4">
          <div className="min-w-0 flex-1">
            <h1 className="text-2xl font-semibold tracking-tight">{!channel ? "Library" : library ? library.name : "Videos"}</h1>
            <p className="text-muted-foreground">
              Every Short of this library, newest first. Finished ones play here; the rest open where you left off.
            </p>
          </div>
          <div className="flex gap-2">
            {library && (
              <>
                <Button size="icon" variant="ghost" aria-label="Rename library" onClick={onRenameLibrary}>
                  <PencilIcon />
                </Button>
                <Button size="icon" variant="ghost" aria-label="Delete library" onClick={() => setRemoving(true)}>
                  <Trash2Icon />
                </Button>
              </>
            )}
            <Button variant="outline" onClick={onRefresh} loading={loading}>
              <RefreshCwIcon />
              Refresh
            </Button>
            <Button onClick={onNewVideo} disabled={hint !== null}>
              <PlusIcon />
              New video
            </Button>
          </div>
        </header>

        {channel && (
          <ChannelBar channels={channels} channel={channel} onSaved={onChannelSaved} onDeleted={onRefresh} />
        )}

        {channelError && (
          <div className="flex flex-col items-start gap-2">
            <ErrorText>{channelError}</ErrorText>
            <p className="text-sm text-muted-foreground">
              Repair brings back your channels as they were before the last change. Without such a copy you describe them
              again. Your videos stay as they are.
            </p>
            <Button size="sm" variant="outline" onClick={onRepairChannels}>
              Repair the channels
            </Button>
          </div>
        )}
        {notice && <ErrorText>{notice}</ErrorText>}
        {paths && !denied && (!paths.shortsRoot || !paths.python) && (
          <Setup paths={paths} onChanged={onRefresh} onOpenSettings={onOpenSettings} />
        )}
        {paths && !paths.shortsRoot ? null : error ? (
          <ErrorText>{error}</ErrorText>
        ) : loading && jobs.length === 0 ? (
          <div className="flex flex-col items-center gap-3 py-16 text-muted-foreground">
            <Spinner className="size-5" />
            {slow && (
              <p className="max-w-md text-center text-sm">
                If macOS asks whether Takeforge may open your Documents folder, choose Allow. Your videos appear
                as soon as you answer.
              </p>
            )}
          </div>
        ) : hint || (!loading && jobs.length === 0) ? (
          <div className="flex flex-col items-start gap-3 rounded-2xl border border-dashed p-6">
            <p className="text-muted-foreground">
              {hint ?? "No videos yet. Start one with New video: type a topic, or let Takeforge suggest some."}
            </p>
            {hint && denied && IS_MAC && (
              <Button variant="outline" onClick={() => openPrivacySettings().catch((e) => setNotice(String(e)))}>
                Open Privacy settings
              </Button>
            )}
            {hint && !denied && (
              <Button variant="outline" onClick={() => onOpenSettings("engine")}>
                Open Settings
              </Button>
            )}
          </div>
        ) : (
          <>
            <div className="flex flex-wrap items-center gap-3">
              <Chip.Group value={filter} onValueChange={setFilter} aria-label="Show">
                <Chip value="done">Finished</Chip>
                <Chip value="publish">To publish</Chip>
                <Chip value="progress">In progress</Chip>
              </Chip.Group>
              <Input.Group className="ml-auto w-64">
                <Input.Addon>
                  <SearchIcon />
                </Input.Addon>
                <Input
                  placeholder="Search titles"
                  aria-label="Search titles"
                  value={query}
                  onChange={(e) => setQuery(e.target.value)}
                />
              </Input.Group>
            </div>
            {shown.length === 0 ? (
              <p className="text-muted-foreground">No videos match.</p>
            ) : (
              <ul className="grid grid-cols-[repeat(auto-fill,minmax(170px,1fr))] gap-4">
                {shown.map((job) => (
                  <li key={job.id} className="[content-visibility:auto] [contain-intrinsic-size:auto_22rem]">
                    <JobCard
                      job={job}
                      libraries={moveTo}
                      onMove={(to) => jobLibrary(job.path, to).then(onRefresh, (e) => setNotice(String(e)))}
                      onOpen={() => open(job)}
                      onStages={() => onOpenJob(job)}
                      onError={setNotice}
                      onDelete={() => setDeleting(job)}
                    />
                  </li>
                ))}
              </ul>
            )}
          </>
        )}
      </section>
      <Player job={playing} onClose={() => setPlaying(null)} />
      {channel && library && (
        <AlertDialog open={removing} onOpenChange={setRemoving}>
          <AlertDialog.Content tone="warning">
            <AlertDialog.Title>Delete this library?</AlertDialog.Title>
            <AlertDialog.Description>
              Only the library “{library.name}” goes. Its videos move to the channel's first library, Videos.
            </AlertDialog.Description>
            <AlertDialog.Footer>
              <AlertDialog.Cancel />
              <AlertDialog.Action
                onClick={() =>
                  channelSave({ ...channel, libraries: channel.libraries.filter((l) => l.id !== library.id) }).then(
                    onChannelSaved,
                    (e) => setNotice(String(e)),
                  )
                }
              >
                Delete library
              </AlertDialog.Action>
            </AlertDialog.Footer>
          </AlertDialog.Content>
        </AlertDialog>
      )}
      <DeleteDialog
        job={deleting}
        onClose={() => setDeleting(null)}
        onDeleted={(note) => {
          setNotice(note);
          onRefresh();
        }}
      />
    </div>
  );
}

/** Confirm moving a video to the Trash; offers to free its topic for the duplicate check. */
function DeleteDialog({
  job,
  onClose,
  onDeleted,
}: {
  job: JobSummary | null;
  onClose: () => void;
  onDeleted: (note: string | null) => void;
}) {
  const [info, setInfo] = useState<DeleteInfo | null>(null);
  const [forget, setForget] = useState(true);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    setInfo(null);
    setError(null);
    setForget(true);
    if (!job) return;
    let current = true;
    jobDeleteInfo(job.path).then(
      (i) => current && setInfo(i),
      (e) => current && setError(String(e)),
    );
    return () => {
      current = false;
    };
  }, [job]);

  const title = job ? job.title || job.id : "";
  return (
    <AlertDialog open={job !== null} onOpenChange={(open) => !open && onClose()}>
      <AlertDialog.Content tone="destructive">
        <AlertDialog.Title>Delete this video?</AlertDialog.Title>
        <AlertDialog.Description>
          “{title}”{info ? ` (${formatSize(info.bytes)})` : ""} moves to the Trash, so you can still restore it
          from there. Its saved conversations are removed.
        </AlertDialog.Description>
        {info?.topicLogged && (
          <label className="flex items-center gap-3 text-sm">
            <Switch checked={forget} onCheckedChange={setForget} label="Also remove its topic from the topic log" />
            <span>Also remove its topic from the topic log, so the same topic can be made again.</span>
          </label>
        )}
        {error && <ErrorText>{error}</ErrorText>}
        <AlertDialog.Footer>
          <AlertDialog.Cancel />
          <AlertDialog.Action
            disabled={!job || !info}
            onClick={() =>
              deleteJob(job?.path ?? "", Boolean(info?.topicLogged && forget)).then(
                (note) => onDeleted(note),
                (e) => {
                  setError(String(e));
                  throw e;
                },
              )
            }
          >
            Delete video
          </AlertDialog.Action>
        </AlertDialog.Footer>
      </AlertDialog.Content>
    </AlertDialog>
  );
}

function formatSize(bytes: number): string {
  if (bytes >= 1e9) return `${(bytes / 1e9).toFixed(1)} GB`;
  if (bytes >= 1e6) return `${Math.round(bytes / 1e6)} MB`;
  return `${Math.max(1, Math.round(bytes / 1e3))} KB`;
}

/** A card: the open button plus a "…" menu laid over its corner (a button cannot hold a button). */
function JobCard({
  job,
  libraries,
  onMove,
  onOpen,
  onStages,
  onError,
  onDelete,
}: {
  job: JobSummary;
  libraries: { id: string | null; name: string }[];
  onMove: (library: string | null) => void;
  onOpen: () => void;
  /** Open its stages, also when it is finished (the card itself plays it then). */
  onStages: () => void;
  onError: (message: string) => void;
  onDelete: () => void;
}) {
  const title = job.title || job.id;
  return (
    <div className="group relative">
      <Menu>
        <Menu.Trigger
          render={
            <Button
              variant="secondary"
              size="icon"
              aria-label={`Options for ${title}`}
              className="absolute right-2 top-2 z-10 size-8 opacity-0 transition focus-visible:opacity-100 group-hover:opacity-100 data-[popup-open]:opacity-100"
            />
          }
        >
          <MoreVerticalIcon />
        </Menu.Trigger>
        <Menu.Content>
          <Menu.Item onClick={onStages}>
            <ClapperboardIcon />
            Open its stages
          </Menu.Item>
          {job.video && (
            <Menu.Item onClick={() => void saveVideoCopy(job.path, title)}>
              <DownloadIcon />
              Save a copy…
            </Menu.Item>
          )}
          <Menu.Item onClick={() => revealJob(job.path).catch((e) => onError(String(e)))}>
            <FolderIcon />
            {SHOW_IN_FILES}
          </Menu.Item>
          {libraries.map((l) => (
            <Menu.Item key={l.id} onClick={() => onMove(l.id)}>
              <FolderInputIcon />
              Move to {l.name}
            </Menu.Item>
          ))}
          <Menu.Separator />
          <Menu.Item onClick={onDelete}>
            <Trash2Icon />
            Delete…
          </Menu.Item>
        </Menu.Content>
      </Menu>
      <JobButton job={job} onOpen={onOpen} />
    </div>
  );
}

function JobButton({ job, onOpen }: { job: JobSummary; onOpen: () => void }) {
  const badge = STEP_BADGE[job.step];
  const title = job.title || job.id;
  return (
    <button
      type="button"
      onClick={onOpen}
      className="flex w-full flex-col gap-2 rounded-2xl text-left outline-none focus-visible:ring-2 focus-visible:ring-ring"
    >
      <div className="relative aspect-[9/16] w-full overflow-hidden rounded-2xl border bg-muted">
        {job.thumbnail ? (
          <img
            src={fileUrl(job.thumbnail)}
            alt=""
            loading="lazy"
            decoding="async"
            className="size-full object-cover"
          />
        ) : (
          <div className="flex size-full items-center justify-center">
            <FilmIcon className="size-6 text-muted-foreground/60" />
          </div>
        )}
        <Badge
          variant={badge.variant}
          size="sm"
          dot={job.step !== "done"}
          className="absolute left-2 top-2 bg-background/80 backdrop-blur"
        >
          {job.published ? "Published" : badge.label}
        </Badge>
        {job.video && (
          <span className="absolute inset-0 flex items-center justify-center opacity-0 transition group-hover:bg-black/30 group-hover:opacity-100 group-has-[:focus-visible]:opacity-100">
            <span className="flex size-12 items-center justify-center rounded-full bg-primary text-primary-foreground">
              <PlayIcon className="size-5 fill-current" />
            </span>
          </span>
        )}
      </div>
      <div className="px-0.5">
        <p className="line-clamp-2 text-sm font-medium leading-snug">{title}</p>
        <p className="text-xs text-muted-foreground">
          {jobDate(job.id)}
          {job.step === "clips" && job.clipsTotal > 0 && ` · ${job.clipsDone}/${job.clipsTotal} clips`}
        </p>
      </div>
    </button>
  );
}
