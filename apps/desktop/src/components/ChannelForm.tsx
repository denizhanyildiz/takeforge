/**
 * What a channel is (TF-00203): name, purpose, audience, style and language. `Welcome` asks for the
 * first one, before any video can be made; `ChannelDialog` adds and changes the others.
 */
import { useEffect, useId, useState, type FormEvent } from "react";
import { Button } from "@/components/panelui/button";
import { Card } from "@/components/panelui/card";
import { Dialog } from "@/components/panelui/dialog";
import { Field } from "@/components/panelui/field";
import { Input } from "@/components/panelui/input";
import { Select } from "@/components/panelui/select";
import { Textarea } from "@/components/panelui/textarea";
import { ErrorText } from "@/components/ScreenHeader";
import { appLanguage } from "@/i18n";
import { channelSave, getLooks, type Channel } from "@/lib/ipc";

/** What "What is your channel about?" was answered with before there were channels. */
const OLD_ABOUT = "takeforge.channelAbout";
const TEXT_MAX = 500;

const fresh = (purpose = ""): Channel => ({
  id: "",
  name: "",
  purpose,
  audience: "",
  style: "",
  language: appLanguage(),
  libraries: [],
});

/** The fields and saving them; the button that submits is the caller's (`form={id}`). */
function useChannelForm(start: Channel, onSaved: (channel: Channel) => void) {
  const id = useId();
  const [draft, setDraft] = useState(start);
  const [languages, setLanguages] = useState<[string, string][]>([]);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    getLooks().then((v) => setLanguages(v.languages), (e) => setError(String(e)));
  }, []);
  const change = (part: Partial<Channel>) => setDraft((d) => ({ ...d, ...part }));

  const submit = async (e: FormEvent) => {
    e.preventDefault();
    if (busy) return;
    setBusy(true);
    setError(null);
    try {
      onSaved(await channelSave(draft));
    } catch (err) {
      setError(String(err));
    } finally {
      setBusy(false);
    }
  };

  const fields = (
    <form id={id} onSubmit={submit} className="flex flex-col gap-4">
      <Field>
        <Field.Label required>Channel name</Field.Label>
        <Input value={draft.name} maxLength={60} onChange={(e) => change({ name: e.target.value })} placeholder="e.g. Kitchen Basics" />
      </Field>
      <Field>
        <Field.Label required>What is it for?</Field.Label>
        <Textarea
          rows={3}
          value={draft.purpose}
          maxLength={TEXT_MAX}
          onChange={(e) => change({ purpose: e.target.value })}
          placeholder="e.g. Teaches simple cooking, one task per video. Or: explains the science behind everyday things."
        />
        <Field.Description>This decides what kind of videos are written: the same topic comes out differently on another channel.</Field.Description>
      </Field>
      <Field>
        <Field.Label optional>Who watches it?</Field.Label>
        <Input value={draft.audience} maxLength={TEXT_MAX} onChange={(e) => change({ audience: e.target.value })} placeholder="e.g. students cooking for the first time" />
      </Field>
      <Field>
        <Field.Label optional>How does it sound?</Field.Label>
        <Input value={draft.style} maxLength={TEXT_MAX} onChange={(e) => change({ style: e.target.value })} placeholder="e.g. warm and a little funny, short sentences" />
      </Field>
      <Field>
        <Field.Label>Language of its videos</Field.Label>
        <Select
          items={languages.map(([value, label]) => ({ value, label }))}
          value={draft.language}
          onValueChange={(v) => v !== null && change({ language: String(v) })}
        >
          <Select.Trigger aria-label="Language of its videos" className="w-56">
            <Select.Value />
          </Select.Trigger>
          <Select.Content>
            {languages.map(([value, name]) => (
              <Select.Item key={value} value={value}>
                {name}
              </Select.Item>
            ))}
          </Select.Content>
        </Select>
      </Field>
      {error && <ErrorText>{error}</ErrorText>}
    </form>
  );
  return { id, fields, busy, ready: draft.name.trim() !== "" && draft.purpose.trim() !== "" };
}

/** The first channel. Videos that exist already become its videos. */
export function Welcome({ hasVideos, onSaved }: { hasVideos: boolean; onSaved: (channel: Channel) => void }) {
  const { id, fields, busy, ready } = useChannelForm(fresh(localStorage.getItem(OLD_ABOUT) ?? ""), onSaved);
  return (
    <div className="min-h-0 flex-1 overflow-y-auto px-8 py-6">
      <section className="mx-auto flex max-w-2xl flex-col gap-5">
        <header>
          <h1 className="text-2xl font-semibold tracking-tight">Introduce your channel</h1>
          <p className="text-muted-foreground">
            Ideas, scripts and checks are written for the channel you describe here. You can change it and add others later.
          </p>
        </header>
        <Card>
          <Card.Content className="flex flex-col gap-5">
            {fields}
            {hasVideos && (
              <p className="text-sm text-muted-foreground">The videos you already have become this channel's. Their files stay where they are.</p>
            )}
            <Button type="submit" form={id} size="lg" className="self-end" disabled={!ready} loading={busy}>
              Save channel
            </Button>
          </Card.Content>
        </Card>
      </section>
    </div>
  );
}

interface DialogProps {
  /** The channel to change, "new" for another one, null while closed. */
  editing: Channel | "new" | null;
  onClose: () => void;
  onSaved: (channel: Channel) => void;
}

export function ChannelDialog({ editing, onClose, onSaved }: DialogProps) {
  return (
    <Dialog open={editing !== null} onOpenChange={(open) => !open && onClose()}>
      <Dialog.Content>
        {editing && <Editor start={editing === "new" ? fresh() : editing} onSaved={onSaved} />}
      </Dialog.Content>
    </Dialog>
  );
}

function Editor({ start, onSaved }: { start: Channel; onSaved: (channel: Channel) => void }) {
  const { id, fields, busy, ready } = useChannelForm(start, onSaved);
  return (
    <>
      <Dialog.Header
        title={start.id ? "Edit channel" : "New channel"}
        description={start.id ? "Counts for everything written from now on." : "It gets its own library."}
      />
      <Dialog.Body>{fields}</Dialog.Body>
      <Dialog.Footer>
        <Dialog.Close render={<Button variant="secondary" />}>Cancel</Dialog.Close>
        <Button type="submit" form={id} disabled={!ready} loading={busy}>
          Save channel
        </Button>
      </Dialog.Footer>
    </>
  );
}
