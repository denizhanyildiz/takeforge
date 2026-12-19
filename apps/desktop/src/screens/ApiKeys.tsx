/**
 * Settings → API keys. A key goes into the system keychain through Rust and is never read back:
 * this screen only knows whether one is saved (`keyStatus`), so there is nothing to show, copy or
 * leak. Replacing keeps the old key until the new one is saved. The prototype's Test button is
 * shown disabled until the connection layer exists.
 */
import { useEffect, useState } from "react";
import { Badge } from "@/components/panelui/badge";
import { Button } from "@/components/panelui/button";
import { Frame } from "@/components/panelui/frame";
import { Input } from "@/components/panelui/input";
import { ErrorText } from "@/components/ScreenHeader";
import { keyRemove, keySet, keyStatus, type KeyStatus } from "@/lib/ipc";

/** Descriptions in a row are single-line by default; these ones are sentences and must wrap. */
const WRAP =
  "in-data-[slot=frame-content]:overflow-visible in-data-[slot=frame-content]:text-clip in-data-[slot=frame-content]:whitespace-normal";

type Provider = KeyStatus["provider"];

const PROVIDERS: { id: Provider; name: string; about: string; note?: string }[] = [
  { id: "anthropic", name: "Anthropic", about: "Claude models. Prompt caching keeps repeat steps cheap." },
  { id: "openai", name: "OpenAI", about: "GPT models, and any OpenAI-compatible service." },
  {
    id: "gemini",
    name: "Google Gemini",
    about: "Gemini models from an AI Studio key.",
    note: "Google may use what you send on the free tier to improve its products. Keys from a paid project are not used that way.",
  },
];

function KeyRow({
  provider,
  saved,
  onChanged,
}: {
  provider: (typeof PROVIDERS)[number];
  saved: boolean;
  onChanged: () => Promise<void>;
}) {
  const [draft, setDraft] = useState("");
  const [replacing, setReplacing] = useState(false);
  const [confirming, setConfirming] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const showInput = !saved || replacing;

  async function run(action: () => Promise<void>) {
    setBusy(true);
    setError(null);
    try {
      await action();
      await onChanged();
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }

  const save = () =>
    run(async () => {
      await keySet(provider.id, draft);
      setDraft("");
      setReplacing(false);
    });

  return (
    <Frame.Panel>
      <Frame.Row>
        <Frame.Content className="whitespace-normal">
          <Frame.Title as="p">{provider.name}</Frame.Title>
          <Frame.Description className={WRAP}>{provider.about}</Frame.Description>
        </Frame.Content>
        <Frame.Actions>
          {saved ? <Badge variant="success">Saved in keychain</Badge> : <Badge variant="secondary">No key</Badge>}
        </Frame.Actions>
      </Frame.Row>
      {showInput && (
        <Frame.Row>
          <Frame.Content className="whitespace-normal">
            <Input
              type="password"
              autoComplete="off"
              spellCheck={false}
              aria-label={`${provider.name} API key`}
              placeholder="Paste your API key"
              value={draft}
              onChange={(e) => setDraft(e.target.value)}
              onKeyDown={(e) => e.key === "Enter" && draft.trim() && !busy && save()}
            />
          </Frame.Content>
          <Frame.Actions>
            <Button size="sm" disabled={!draft.trim()} loading={busy} onClick={save}>
              Save key
            </Button>
            {replacing && (
              <Button
                size="sm"
                variant="outline"
                onClick={() => {
                  setReplacing(false);
                  setDraft("");
                }}
              >
                Cancel
              </Button>
            )}
          </Frame.Actions>
        </Frame.Row>
      )}
      {saved && !replacing && !confirming && (
        <Frame.Row>
          <Frame.Content className="whitespace-normal">
            <Frame.Description className={WRAP}>Test is coming soon.</Frame.Description>
          </Frame.Content>
          <Frame.Actions>
            <Button size="sm" variant="outline" disabled>
              Test
            </Button>
            <Button size="sm" variant="outline" onClick={() => setReplacing(true)}>
              Replace
            </Button>
            <Button size="sm" variant="outline" onClick={() => setConfirming(true)}>
              Remove
            </Button>
          </Frame.Actions>
        </Frame.Row>
      )}
      {confirming && (
        <Frame.Row role="alert">
          <Frame.Content className="whitespace-normal">
            <Frame.Description className={WRAP}>
              Remove the {provider.name} key from the keychain? Steps that use {provider.name} will ask for a key again.
            </Frame.Description>
          </Frame.Content>
          <Frame.Actions>
            <Button size="sm" variant="outline" onClick={() => setConfirming(false)}>
              Keep it
            </Button>
            <Button
              size="sm"
              variant="destructive"
              loading={busy}
              onClick={() =>
                run(async () => {
                  await keyRemove(provider.id);
                  setConfirming(false);
                })
              }
            >
              Remove key
            </Button>
          </Frame.Actions>
        </Frame.Row>
      )}
      {provider.note && (
        <Frame.Row>
          <Frame.Content className="whitespace-normal">
            <Frame.Description className={WRAP}>{provider.note}</Frame.Description>
          </Frame.Content>
        </Frame.Row>
      )}
      {error && (
        <Frame.Row>
          <Frame.Content className="whitespace-normal">
            <ErrorText>{error}</ErrorText>
          </Frame.Content>
        </Frame.Row>
      )}
    </Frame.Panel>
  );
}

/** The API keys section of Settings. */
export function ApiKeys() {
  const [status, setStatus] = useState<KeyStatus[] | null>(null);
  const [error, setError] = useState<string | null>(null);

  const load = async () => {
    try {
      setStatus(await keyStatus());
      setError(null);
    } catch (e) {
      setError(String(e));
    }
  };

  useEffect(() => {
    void load();
  }, []);

  return (
    <Frame>
      <Frame.Header>
        <Frame.Title>Providers</Frame.Title>
      </Frame.Header>
      <Frame.Panel>
        <Frame.Row>
          <Frame.Content className="whitespace-normal">
            <Frame.Description className={WRAP}>
              Keys let Takeforge write scenarios with a cloud model. They are kept in your computer's keychain, sent only
              to the provider they belong to, and never shown again after saving. You can skip this and use a local
              model or the Copy / Paste route.
            </Frame.Description>
          </Frame.Content>
        </Frame.Row>
        {error && (
          <Frame.Row>
            <Frame.Content className="whitespace-normal">
              <ErrorText>{error}</ErrorText>
            </Frame.Content>
          </Frame.Row>
        )}
      </Frame.Panel>
      {status &&
        PROVIDERS.map((p) => (
          <KeyRow key={p.id} provider={p} saved={status.find((s) => s.provider === p.id)?.saved ?? false} onChanged={load} />
        ))}
    </Frame>
  );
}
