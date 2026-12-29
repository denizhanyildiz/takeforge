/**
 * How many tokens the open video has used, above its steps (TF-00200). Pressing it shows the work
 * they went to. The numbers are approximate: the signed-in tools do not tell theirs, so the core
 * estimates them from the length of the text. Read again only when the core says they changed.
 */
import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { CoinsIcon } from "lucide-react";
import { Button } from "@/components/panelui/button";
import { Dialog } from "@/components/panelui/dialog";
import { dateLocale } from "@/i18n";
import { usageVideo, type PartUse } from "@/lib/ipc";

const KINDS: Record<string, string> = {
  writing: "Writing the scenario",
  checking: "Checking the scenario",
  drawing: "Drawing clips",
  chat: "Chat",
  translation: "Translation",
  ideas: "Topic ideas",
  text_fix: "Text fixes",
};

const count = (n: number) => n.toLocaleString(dateLocale());

function time(ms: number): string {
  const seconds = Math.round(ms / 1000);
  return seconds < 60 ? `${seconds} s` : `${Math.floor(seconds / 60)} min ${seconds % 60} s`;
}

export function TokensUsed({ job }: { job: string }) {
  const [parts, setParts] = useState<PartUse[]>([]);
  useEffect(() => {
    let live = true;
    // Without the numbers the row says 0; the video itself is not affected.
    const read = () => void usageVideo(job).then((p) => live && setParts(p), () => undefined);
    read();
    const stop = listen("usage-changed", read);
    return () => {
      live = false;
      void stop.then((off) => off(), () => undefined);
    };
  }, [job]);
  const total = parts.reduce((sum, p) => sum + p.tokens, 0);

  return (
    <div className="flex h-9 shrink-0 items-center border-b px-6">
      <Dialog>
        <Dialog.Trigger
          render={<Button size="sm" variant="ghost" className="-ml-3 text-muted-foreground" aria-label="Tokens used by this video" />}
        >
          <CoinsIcon />
          <span className="tabular-nums">{`${count(total)} tokens (approximate)`}</span>
        </Dialog.Trigger>
        <Dialog.Content>
          <Dialog.Header>
            <Dialog.Title>Tokens used by this video</Dialog.Title>
            <Dialog.Description>
              Approximate: Claude, Codex and Antigravity do not tell their counts, so they are estimated from the length of
              the text. Chat, drawings, ideas and text fixes count from version 0.1.10 on.
            </Dialog.Description>
          </Dialog.Header>
          <Dialog.Body>
            {parts.length === 0 ? (
              <p className="text-sm text-muted-foreground">Nothing used yet.</p>
            ) : (
              <ul className="flex flex-col divide-y">
                {parts.map((p) => (
                  <li key={p.kind} className="flex items-baseline gap-3 py-2.5 text-sm">
                    <span className="min-w-0 flex-1">
                      {KINDS[p.kind] ?? p.kind}
                      <span className="block text-xs text-muted-foreground">
                        {p.ms > 0 ? `${count(p.calls)} calls · ${time(p.ms)}` : `${count(p.calls)} calls`}
                      </span>
                    </span>
                    <span className="tabular-nums">{count(p.tokens)}</span>
                  </li>
                ))}
                <li className="flex justify-between py-2.5 text-sm font-medium">
                  <span>Total</span>
                  <span className="tabular-nums">{count(total)}</span>
                </li>
              </ul>
            )}
          </Dialog.Body>
        </Dialog.Content>
      </Dialog>
    </div>
  );
}
