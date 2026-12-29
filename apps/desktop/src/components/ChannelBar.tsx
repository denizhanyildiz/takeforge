/**
 * The channel that is open and what the user said about it (TF-00203), with buttons to change it.
 * The Library and New video also choose another channel, add one or delete one here; a video that
 * exists shows its own channel, which stays the same.
 */
import { useState } from "react";
import { PencilIcon, PlusIcon, Trash2Icon } from "lucide-react";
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
  onPick?: (id: string) => void;
  onDeleted?: () => void;
}

export function ChannelBar({ channel, onSaved, channels = [], onPick, onDeleted }: Props) {
  const [editing, setEditing] = useState<Channel | "new" | null>(null);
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
                if (v !== null) onPick(String(v));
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
          <div className="ml-auto flex gap-1">
            <Button size="sm" variant="ghost" onClick={() => setEditing(channel)}>
              <PencilIcon />
              Edit channel
            </Button>
            {onPick && (
              <Button size="sm" variant="ghost" onClick={() => setEditing("new")}>
                <PlusIcon />
                New channel
              </Button>
            )}
            {onPick && channels.length > 1 && (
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
