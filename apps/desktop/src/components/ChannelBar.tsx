/**
 * The channel that is open and what the user said about it (TF-00203), with buttons to change it.
 * New video also chooses another channel or library here, and the Library deletes the channel; a
 * video that exists shows its own channel, which stays the same.
 */
import { useState } from "react";
import { PencilIcon, Trash2Icon } from "lucide-react";
import { ChannelDialog } from "@/components/ChannelForm";
import { AlertDialog } from "@/components/panelui/alert-dialog";
import { Button } from "@/components/panelui/button";
import { Card } from "@/components/panelui/card";
import { Select } from "@/components/panelui/select";
import { ErrorText } from "@/components/ScreenHeader";
import { APP_LANGUAGES } from "@/i18n";
import { channelDelete, type Channel } from "@/lib/ipc";

interface Props {
  channel: Channel;
  onSaved: (channel: Channel) => void;
  /** Every channel to choose from; without `onPick` the channel cannot be changed for another. */
  channels?: Channel[];
  onPick?: (id: string, library: string | null) => void;
  /** The library new videos go to, while one can be chosen. */
  library?: string | null;
  onDeleted?: () => void;
}

export function ChannelBar({ channel, onSaved, channels = [], onPick, library = null, onDeleted }: Props) {
  const libraries = channel.libraries.filter((l) => !l.kind);
  const [editing, setEditing] = useState<Channel | null>(null);
  const [deleting, setDeleting] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const remove = () => {
    setError(null);
    // A refusal (it has videos) is told on the card, under the closed question.
    return channelDelete(channel.id).then(onDeleted, (e) => setError(String(e)));
  };
  const language = APP_LANGUAGES.find(([id]) => id === channel.language)?.[1] ?? channel.language;
  const facts: [string, string][] = [
    ["What it is for", channel.purpose],
    ["Who watches it", channel.audience],
    ["How it sounds", channel.style],
    ["Language of its videos", language],
  ];
  return (
    <Card role="group" aria-label="Channel">
      <Card.Content className="flex flex-col gap-3">
        <div className="flex flex-wrap items-center gap-2">
          {onPick ? (
            <Select
              items={channels.map((c) => ({ value: c.id, label: c.name }))}
              value={channel.id}
              onValueChange={(v) => {
                setError(null);
                if (v !== null) onPick(String(v), null);
              }}
            >
              <Select.Trigger aria-label="Channel" className="w-56">
                <Select.Value />
              </Select.Trigger>
              <Select.Content>
                {channels.map((c) => (
                  <Select.Item key={c.id} value={c.id}>
                    {c.name}
                  </Select.Item>
                ))}
              </Select.Content>
            </Select>
          ) : (
            <p translate="no" className="font-medium">
              {channel.name}
            </p>
          )}
          {onPick && libraries.length > 0 && (
            <Select
              items={[{ value: "", label: "Videos" }, ...libraries.map((l) => ({ value: l.id, label: l.name }))]}
              value={library ?? ""}
              onValueChange={(v) => v !== null && onPick(channel.id, String(v) || null)}
            >
              <Select.Trigger aria-label="Library" className="w-44">
                <Select.Value />
              </Select.Trigger>
              <Select.Content>
                <Select.Item value="">Videos</Select.Item>
                {libraries.map((l) => (
                  <Select.Item key={l.id} value={l.id}>
                    {l.name}
                  </Select.Item>
                ))}
              </Select.Content>
            </Select>
          )}
          <div className="ml-auto flex gap-1">
            <Button size="sm" variant="ghost" onClick={() => setEditing(channel)}>
              <PencilIcon />
              Edit channel
            </Button>
            {onDeleted && channels.length > 1 && (
              <Button size="icon" variant="ghost" className="size-8" aria-label="Delete channel" onClick={() => setDeleting(true)}>
                <Trash2Icon />
              </Button>
            )}
          </div>
        </div>
        <dl className="grid grid-cols-[auto_1fr] gap-x-4 gap-y-1 text-sm">
          {facts.map(
            ([name, value]) =>
              value && (
                <div key={name} className="contents">
                  <dt className="text-muted-foreground">{name}</dt>
                  <dd translate="no" className="min-w-0 break-words">
                    {value}
                  </dd>
                </div>
              ),
          )}
        </dl>
        {error && <ErrorText>{error}</ErrorText>}
      </Card.Content>
      <ChannelDialog
        editing={editing}
        onClose={() => setEditing(null)}
        onSaved={(saved) => {
          setEditing(null);
          onSaved(saved);
        }}
      />
      <AlertDialog open={deleting} onOpenChange={setDeleting}>
        <AlertDialog.Content tone="destructive">
          <AlertDialog.Title>Delete this channel?</AlertDialog.Title>
          <AlertDialog.Description>
            What you wrote about “{channel.name}” is lost. A channel that has videos is not deleted.
          </AlertDialog.Description>
          <AlertDialog.Footer>
            <AlertDialog.Cancel />
            <AlertDialog.Action onClick={remove}>Delete channel</AlertDialog.Action>
          </AlertDialog.Footer>
        </AlertDialog.Content>
      </AlertDialog>
    </Card>
  );
}
