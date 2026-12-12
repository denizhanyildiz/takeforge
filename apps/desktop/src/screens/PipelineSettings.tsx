/**
 * Settings → Pipeline (advanced): where the legacy shorts pipeline lives and whether everything it
 * needs works. Replaces every "check your setup in the terminal" step (ADR-0006). The health check
 * runs only when the screen opens or the user asks — never on a timer. TF-00014 moves this behind
 * auto-detection so a first-run user never sees a path.
 */
import { useCallback, useEffect, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { CheckCircle2Icon, FolderIcon, RefreshCwIcon, TerminalSquareIcon, XCircleIcon } from "lucide-react";
import { Badge } from "@/components/panelui/badge";
import { Button } from "@/components/panelui/button";
import { Frame } from "@/components/panelui/frame";
import { ErrorText, ScreenHeader } from "@/components/ScreenHeader";
import {
  getPipelineSettings,
  pipelineHealth,
  savePipelineSettings,
  suggestPython,
  type PipelineHealth,
  type PipelineSettings as Settings,
} from "@/lib/ipc";

export function PipelineSettings() {
  const [settings, setSettings] = useState<Settings>({ shortsRoot: null, python: null });
  const [health, setHealth] = useState<PipelineHealth | null>(null);
  const [checking, setChecking] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const runHealth = useCallback(async () => {
    setChecking(true);
    setError(null);
    try {
      setHealth(await pipelineHealth());
    } catch (e) {
      setHealth(null);
      setError(String(e));
    } finally {
      setChecking(false);
    }
  }, []);

  useEffect(() => {
    getPipelineSettings()
      .then((s) => {
        setSettings(s);
        if (s.shortsRoot && s.python) return runHealth();
      })
      .catch((e) => setError(String(e)));
  }, [runHealth]);

  async function save(next: Settings) {
    setSettings(next);
    try {
      await savePipelineSettings(next);
      await runHealth();
    } catch (e) {
      setError(String(e));
    }
  }

  async function chooseFolder() {
    let next: Settings;
    try {
      const dir = await open({ directory: true, title: "Choose the shorts pipeline folder" });
      if (typeof dir !== "string") return;
      next = { shortsRoot: dir, python: (await suggestPython(dir)) ?? settings.python };
    } catch (e) {
      setError(`Could not open the folder picker: ${e}`);
      return;
    }
    await save(next);
  }

  async function choosePython() {
    let file: string | null;
    try {
      file = await open({ directory: false, title: "Choose the pipeline's Python" });
    } catch (e) {
      setError(`Could not open the file picker: ${e}`);
      return;
    }
    if (typeof file !== "string") return;
    await save({ ...settings, python: file });
  }

  return (
    <section className="mx-auto flex max-w-3xl flex-col gap-5">
      <ScreenHeader
        title="Settings"
        subtitle="Advanced: Takeforge uses your existing shorts pipeline until its own media engine lands."
      />

      <Frame>
        <Frame.Header>
          <Frame.Title>Pipeline</Frame.Title>
          <Frame.Action>Advanced</Frame.Action>
        </Frame.Header>
        <Frame.Panel>
          <Frame.Row>
            <Frame.Media className="size-9 rounded-lg bg-muted text-muted-foreground">
              <FolderIcon className="size-4" />
            </Frame.Media>
            <Frame.Content>
              <Frame.Title as="p">Pipeline folder</Frame.Title>
              <Frame.Description className="truncate font-mono">{settings.shortsRoot ?? "Not chosen"}</Frame.Description>
            </Frame.Content>
            <Frame.Actions>
              <Button size="sm" variant="outline" onClick={chooseFolder}>
                Choose…
              </Button>
            </Frame.Actions>
          </Frame.Row>
          <Frame.Row>
            <Frame.Media className="size-9 rounded-lg bg-muted text-muted-foreground">
              <TerminalSquareIcon className="size-4" />
            </Frame.Media>
            <Frame.Content>
              <Frame.Title as="p">Python</Frame.Title>
              <Frame.Description className="truncate font-mono">{settings.python ?? "Not chosen"}</Frame.Description>
            </Frame.Content>
            <Frame.Actions>
              <Button size="sm" variant="outline" onClick={choosePython}>
                Choose…
              </Button>
            </Frame.Actions>
          </Frame.Row>
        </Frame.Panel>
      </Frame>

      <Frame>
        <Frame.Header>
          <Frame.Title>Health check</Frame.Title>
          <Frame.Action>
            <Button
              size="sm"
              variant="ghost"
              onClick={runHealth}
              loading={checking}
              disabled={!settings.shortsRoot || !settings.python}
            >
              <RefreshCwIcon />
              Check again
            </Button>
          </Frame.Action>
        </Frame.Header>
        <Frame.Panel>
          {error && (
            <Frame.Row>
              <Frame.Content className="whitespace-normal">
                <ErrorText>{error}</ErrorText>
              </Frame.Content>
            </Frame.Row>
          )}
          {health?.checks.map((check) => (
            <Frame.Row key={check.name}>
              <Frame.Media className={check.ok ? "text-success" : "text-destructive"}>
                {check.ok ? <CheckCircle2Icon className="size-4" /> : <XCircleIcon className="size-4" />}
              </Frame.Media>
              <Frame.Content className="whitespace-normal">
                <Frame.Title as="p">{check.name}</Frame.Title>
                {!check.ok && <Frame.Description>{check.remedy}</Frame.Description>}
              </Frame.Content>
            </Frame.Row>
          ))}
          {!health && !error && (
            <Frame.Row>
              <Frame.Content>
                <Frame.Description>Choose the folder and Python to run the check.</Frame.Description>
              </Frame.Content>
            </Frame.Row>
          )}
        </Frame.Panel>
      </Frame>
      {health?.ok && (
        <Badge variant="success" dot className="self-start">
          Everything the pipeline needs is ready
        </Badge>
      )}
    </section>
  );
}
