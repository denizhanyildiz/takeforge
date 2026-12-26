/**
 * First run (TF-00163): what is still missing before a video can be made, in order, on the
 * Library screen. The shell shows it while there is no engine folder or no Python for the media
 * worker; it goes away by itself when both are there. Everything here is also in Settings.
 */
import { useEffect, useState } from "react";
import { CheckIcon } from "lucide-react";
import { Button } from "@/components/panelui/button";
import { Frame } from "@/components/panelui/frame";
import { ErrorText } from "@/components/ScreenHeader";
import { MediaTools } from "@/screens/MediaTools";
import { engineCreate, mediaEnvStatus, type PipelineSettings } from "@/lib/ipc";

interface Props {
  paths: PipelineSettings;
  /** The folder or the tools changed: read the settings and the jobs again. */
  onChanged: () => Promise<void>;
  onOpenSettings: (page: "engine" | "models") => void;
}

export function Setup({ paths, onChanged, onOpenSettings }: Props) {
  const [supported, setSupported] = useState<boolean | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const folder = paths.shortsRoot;

  useEffect(() => {
    mediaEnvStatus().then(
      (env) => setSupported(env.supported),
      () => setSupported(true), // the card itself shows what went wrong
    );
  }, []);

  const create = async () => {
    setBusy(true);
    setError(null);
    try {
      await engineCreate();
      await onChanged();
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  };

  // An Intel Mac can never finish this list; with its folder made there is nothing left to do.
  if (folder && supported !== true) return null;
  return (
    <section aria-label="Get Takeforge ready" className="flex flex-col gap-4">
      <div>
        <h2 className="text-lg font-semibold">Get Takeforge ready</h2>
        <p className="text-sm text-muted-foreground">Two steps before the first video, and one that saves you work. You can write scenarios while the tools install.</p>
      </div>
      <Frame>
        <Frame.Header>
          <Frame.Title>1 · A folder for your videos</Frame.Title>
        </Frame.Header>
        <Frame.Panel>
          <Frame.Row>
            {folder && (
              <Frame.Media className="size-9 rounded-lg bg-success/15 text-success">
                <CheckIcon className="size-4" />
              </Frame.Media>
            )}
            <Frame.Content className="whitespace-normal">
              <Frame.Title as="p">{folder ? "Ready" : "Takeforge in your Documents folder"}</Frame.Title>
              <Frame.Description className={folder ? "truncate font-mono text-xs" : undefined}>
                {folder ?? "Your videos, music and look settings are kept there."}
              </Frame.Description>
            </Frame.Content>
            {!folder && (
              <Frame.Actions>
                <Button size="sm" variant="ghost" disabled={busy} onClick={() => onOpenSettings("engine")}>
                  Use another folder
                </Button>
                <Button size="sm" loading={busy} disabled={busy} onClick={create}>
                  Create folder
                </Button>
              </Frame.Actions>
            )}
          </Frame.Row>
          {error && (
            <Frame.Row>
              <Frame.Content className="whitespace-normal">
                <ErrorText>{error}</ErrorText>
              </Frame.Content>
            </Frame.Row>
          )}
        </Frame.Panel>
      </Frame>
      <MediaTools title="2 · Media tools" python={paths.python} onInstalled={onChanged} />
      <Frame>
        <Frame.Header>
          <Frame.Title>3 · A model to write for you (optional)</Frame.Title>
        </Frame.Header>
        <Frame.Panel>
          <Frame.Row>
            <Frame.Content className="whitespace-normal">
              <Frame.Description className="in-data-[slot=frame-content]:overflow-visible in-data-[slot=frame-content]:text-clip in-data-[slot=frame-content]:whitespace-normal">
                Connect your own Claude, ChatGPT or Gemini plan, an API key, or a model on this computer. Without one you
                can copy the prompt into any chat and paste the answer back.
              </Frame.Description>
            </Frame.Content>
            <Frame.Actions>
              <Button size="sm" variant="outline" onClick={() => onOpenSettings("models")}>
                Connect a model
              </Button>
            </Frame.Actions>
          </Frame.Row>
        </Frame.Panel>
      </Frame>
    </section>
  );
}
