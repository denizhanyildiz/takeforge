/**
 * Asks for the name of a library (TF-00205), a new one or one that is renamed. Libraries are saved
 * with their channel.
 */
import { useId, useState, type FormEvent } from "react";
import { Button } from "@/components/panelui/button";
import { Dialog } from "@/components/panelui/dialog";
import { Field } from "@/components/panelui/field";
import { Input } from "@/components/panelui/input";
import { ErrorText } from "@/components/ScreenHeader";
import { channelSave, type Channel, type LibraryName } from "@/lib/ipc";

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
        : [...channel.libraries, { id: "", name }];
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
