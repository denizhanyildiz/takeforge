/**
 * A library of pictures or GIFs (TF-00206): everything in it as cards, newest first. The list comes
 * from the shell (`App`), like the videos'.
 */
import { useState } from "react";
import { DownloadIcon, FolderIcon, ImageIcon, MoreVerticalIcon, PlusIcon, RefreshCwIcon, Trash2Icon } from "lucide-react";
import { AlertDialog } from "@/components/panelui/alert-dialog";
import { Badge } from "@/components/panelui/badge";
import { Button } from "@/components/panelui/button";
import { Menu } from "@/components/panelui/menu";
import { ChannelBar } from "@/components/ChannelBar";
import { LibraryButtons } from "@/components/LibraryDialog";
import { ErrorText } from "@/components/ScreenHeader";
import { fileUrl, pictureDelete, pictureReveal, SHOW_IN_FILES, type Channel, type LibraryName, type Picture } from "@/lib/ipc";
import { jobDate } from "@/lib/jobs";
import { finished } from "@/lib/pictures";
import { savePictureCopy } from "@/lib/saveCopy";

interface Props {
  /** What is in this library. */
  pictures: Picture[];
  /** Why they cannot be listed. */
  problem: string | null;
  loading: boolean;
  channel: Channel;
  library: LibraryName;
  onRenameLibrary: () => void;
  onChannelSaved: (channel: Channel) => void;
  onRefresh: () => void;
  onNew: () => void;
  onOpen: (picture: Picture) => void;
}

export function Pictures({
  pictures,
  problem,
  loading,
  channel,
  library,
  onRenameLibrary,
  onChannelSaved,
  onRefresh,
  onNew,
  onOpen,
}: Props) {
  const [notice, setNotice] = useState<string | null>(null);
  const [deleting, setDeleting] = useState<Picture | null>(null);
  const gif = library.kind === "gif";
  return (
    <div className="min-h-0 flex-1 overflow-y-auto px-8 py-6">
      <section className="mx-auto flex max-w-6xl flex-col gap-5">
        <header className="flex flex-wrap items-end gap-4">
          <div className="min-w-0 flex-1">
            <h1 className="text-2xl font-semibold tracking-tight">{library.name}</h1>
            <p className="text-muted-foreground">
              {gif ? "Every GIF of this library, newest first." : "Every picture of this library, newest first."}
            </p>
          </div>
          <div className="flex gap-2">
            <LibraryButtons
              channel={channel}
              library={library}
              onRename={onRenameLibrary}
              onSaved={onChannelSaved}
              onError={setNotice}
            />
            <Button variant="outline" onClick={onRefresh} loading={loading}>
              <RefreshCwIcon />
              Refresh
            </Button>
            <Button onClick={onNew}>
              <PlusIcon />
              {gif ? "New GIF" : "New picture"}
            </Button>
          </div>
        </header>
        <ChannelBar channel={channel} onSaved={onChannelSaved} />
        {(problem ?? notice) && <ErrorText>{problem ?? notice}</ErrorText>}
        {problem ? null : pictures.length === 0 ? (
          <p className="rounded-2xl border border-dashed p-6 text-muted-foreground">
            {gif
              ? "No GIFs yet. Start one with New GIF: say what should move, and your AI draws it."
              : "No pictures yet. Start one with New picture: say what it should show, and your AI draws it."}
          </p>
        ) : (
          <ul className="grid grid-cols-[repeat(auto-fill,minmax(200px,1fr))] gap-4">
            {pictures.map((p) => (
              <li key={p.id} className="[contain-intrinsic-size:auto_17rem] [content-visibility:auto]">
                <PictureCard picture={p} onOpen={() => onOpen(p)} onError={setNotice} onDelete={() => setDeleting(p)} />
              </li>
            ))}
          </ul>
        )}
      </section>
      <AlertDialog open={deleting !== null} onOpenChange={(open) => !open && setDeleting(null)}>
        <AlertDialog.Content tone="destructive">
          <AlertDialog.Title>{gif ? "Delete this GIF?" : "Delete this picture?"}</AlertDialog.Title>
          <AlertDialog.Description>
            It moves to the Trash with all its versions, so you can still restore it from there.
          </AlertDialog.Description>
          <AlertDialog.Footer>
            <AlertDialog.Cancel />
            <AlertDialog.Action
              onClick={() => pictureDelete(deleting?.path ?? "").then(onRefresh, (e) => setNotice(String(e)))}
            >
              Delete
            </AlertDialog.Action>
          </AlertDialog.Footer>
        </AlertDialog.Content>
      </AlertDialog>
    </div>
  );
}

/** A card: the open button plus a "…" menu laid over its corner, as in the Library. */
function PictureCard({
  picture,
  onOpen,
  onError,
  onDelete,
}: {
  picture: Picture;
  onOpen: () => void;
  onError: (message: string) => void;
  onDelete: () => void;
}) {
  const file = finished(picture);
  return (
    <div className="group relative">
      <Menu>
        <Menu.Trigger
          render={
            <Button
              variant="secondary"
              size="icon"
              aria-label={`Options for ${picture.idea}`}
              className="absolute right-2 top-2 z-10 size-8 opacity-0 transition focus-visible:opacity-100 group-hover:opacity-100 data-[popup-open]:opacity-100"
            />
          }
        >
          <MoreVerticalIcon />
        </Menu.Trigger>
        <Menu.Content>
          {file && (
            <>
              <Menu.Item onClick={() => void savePictureCopy(picture)}>
                <DownloadIcon />
                Save a copy…
              </Menu.Item>
              <Menu.Item onClick={() => pictureReveal(picture.path).catch((e) => onError(String(e)))}>
                <FolderIcon />
                {SHOW_IN_FILES}
              </Menu.Item>
              <Menu.Separator />
            </>
          )}
          <Menu.Item onClick={onDelete}>
            <Trash2Icon />
            Delete…
          </Menu.Item>
        </Menu.Content>
      </Menu>
      <button
        type="button"
        onClick={onOpen}
        className="flex w-full flex-col gap-2 rounded-2xl text-left outline-none focus-visible:ring-2 focus-visible:ring-ring"
      >
        <div className="relative flex aspect-square w-full items-center justify-center overflow-hidden rounded-2xl border bg-muted">
          {file ? (
            <img src={fileUrl(file)} alt="" loading="lazy" decoding="async" className="size-full object-contain" />
          ) : (
            <ImageIcon className="size-6 text-muted-foreground/60" />
          )}
          {!file && (
            <Badge variant="secondary" size="sm" dot className="absolute left-2 top-2 bg-background/80 backdrop-blur">
              Idea
            </Badge>
          )}
        </div>
        <div className="px-0.5">
          <p translate="no" className="line-clamp-2 text-sm font-medium leading-snug">
            {picture.idea}
          </p>
          <p className="text-xs text-muted-foreground">{jobDate(picture.id)}</p>
        </div>
      </button>
    </div>
  );
}
