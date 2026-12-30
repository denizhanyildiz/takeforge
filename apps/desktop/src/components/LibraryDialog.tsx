/**
 * Asks for the name of a library (TF-00205), a new one or one that is renamed, and what a new one is
 * for (TF-00206): that stays as it is. Libraries are saved with their channel. `LibraryButtons`
 * renames or deletes the open one.
 */
import { useId, useState, type FormEvent } from "react";
import { FilmIcon, ImageIcon, ImagePlayIcon, PencilIcon, Trash2Icon } from "lucide-react";
import { AlertDialog } from "@/components/panelui/alert-dialog";
import { Button } from "@/components/panelui/button";
import { ChoiceCards } from "@/components/panelui/choice-cards";
import { Dialog } from "@/components/panelui/dialog";
import { Field } from "@/components/panelui/field";
import { Input } from "@/components/panelui/input";
import { ErrorText } from "@/components/ScreenHeader";
import { channelSave, type Channel, type LibraryName, type PictureKind } from "@/lib/ipc";

/** What a library can hold; one of videos has no `kind`. */
const KINDS = [
  { value: "", label: "Videos", icon: FilmIcon },
  { value: "picture", label: "Pictures", icon: ImageIcon },
  { value: "gif", label: "GIFs", icon: ImagePlayIcon },
];
export const libraryIcon = (kind: PictureKind) => (kind === "gif" ? <ImagePlayIcon /> : <ImageIcon />);

/** What is being named: `library` is null for a new one. */
export interface Naming {
  channel: Channel;
  library: LibraryName | null;
}

interface Props {
  naming: Naming | null;
  onClose: () => void;
  /** The channel as saved, and the library that was named. */
  onSaved: (channel: Channel, library: LibraryName) => void;
}

export function LibraryDialog({ naming, onClose, onSaved }: Props) {
  return (
    <Dialog open={naming !== null} onOpenChange={(open) => !open && onClose()}>
      <Dialog.Content>{naming && <NameForm {...naming} onSaved={onSaved} />}</Dialog.Content>
    </Dialog>
  );
}

function NameForm({ channel, library, onSaved }: Naming & Pick<Props, "onSaved">) {
  const id = useId();
  const [name, setName] = useState(library?.name ?? "");
  const [kind, setKind] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const submit = async (e: FormEvent) => {
    e.preventDefault();
    if (busy || !name.trim()) return;
    setBusy(true);
    setError(null);
    try {
      const libraries = library
        ? channel.libraries.map((l) => (l.id === library.id ? { ...l, name } : l))
        : [...channel.libraries, { id: "", name, ...(kind && { kind: kind as PictureKind }) }];
      const saved = await channelSave({ ...channel, libraries });
      onSaved(saved, saved.libraries.find((l) => l.id === library?.id) ?? saved.libraries.at(-1)!);
    } catch (err) {
      setError(String(err));
      setBusy(false);
    }
  };

  return (
    <>
      <Dialog.Header
        title={library ? "Rename library" : "New library"}
        description={`In the channel ${channel.name}.`}
      />
      <Dialog.Body>
        <form id={id} onSubmit={submit} className="flex flex-col gap-4">
          <Field>
            <Field.Label required>Library name</Field.Label>
            <Input value={name} maxLength={60} onChange={(e) => setName(e.target.value)} placeholder="e.g. Breakfast series" />
          </Field>
          {!library && (
            <div className="flex flex-col gap-2">
              <span id={`${id}-kind`} className="text-sm font-medium">
                What is it for?
              </span>
              <ChoiceCards value={kind} onValueChange={(v) => setKind(String(v))} aria-labelledby={`${id}-kind`}>
                {KINDS.map(({ value, label, icon: Icon }) => (
                  <ChoiceCards.Item key={value} value={value}>
                    <ChoiceCards.Media>
                      <Icon className="size-6" />
                    </ChoiceCards.Media>
                    <ChoiceCards.Label>{label}</ChoiceCards.Label>
                  </ChoiceCards.Item>
                ))}
              </ChoiceCards>
              <p className="text-sm text-muted-foreground">Pictures and GIFs have their own short steps. This cannot be changed later.</p>
            </div>
          )}
          {error && <ErrorText>{error}</ErrorText>}
        </form>
      </Dialog.Body>
      <Dialog.Footer>
        <Dialog.Close render={<Button variant="secondary" />}>Cancel</Dialog.Close>
        <Button type="submit" form={id} disabled={!name.trim()} loading={busy}>
          Save library
        </Button>
      </Dialog.Footer>
    </>
  );
}

/** Rename and delete, for the header of the open library. */
export function LibraryButtons({
  channel,
  library,
  onRename,
  onSaved,
  onError,
}: {
  channel: Channel;
  library: LibraryName;
  onRename: () => void;
  /** The channel without the library. */
  onSaved: (channel: Channel) => void;
  onError: (message: string) => void;
}) {
  const [removing, setRemoving] = useState(false);
  return (
    <>
      <Button size="icon" variant="ghost" aria-label="Rename library" onClick={onRename}>
        <PencilIcon />
      </Button>
      <Button size="icon" variant="ghost" aria-label="Delete library" onClick={() => setRemoving(true)}>
        <Trash2Icon />
      </Button>
      <AlertDialog open={removing} onOpenChange={setRemoving}>
        <AlertDialog.Content tone="warning">
          <AlertDialog.Title>Delete this library?</AlertDialog.Title>
          <AlertDialog.Description>
            {library.kind
              ? `Only an empty library can be deleted. Delete what is in “${library.name}” first.`
              : `Only the library “${library.name}” goes. Its videos move to the channel's first library, Videos.`}
          </AlertDialog.Description>
          <AlertDialog.Footer>
            <AlertDialog.Cancel />
            <AlertDialog.Action
              onClick={() =>
                channelSave({ ...channel, libraries: channel.libraries.filter((l) => l.id !== library.id) }).then(
                  onSaved,
                  (e) => onError(String(e)),
                )
              }
            >
              Delete library
            </AlertDialog.Action>
          </AlertDialog.Footer>
        </AlertDialog.Content>
      </AlertDialog>
    </>
  );
}
