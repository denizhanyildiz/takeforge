/**
 * Settings → Video engine. Takeforge finds the legacy shorts pipeline and its Python on its own
 * (`PipelineSettings::load_or_detect`), so the page leads with one status line; the paths sit
 * behind Details for when detection is wrong (ADR-0006: never a terminal, never a path on first
 * run). The health check runs when the page opens or on request — never on a timer.
 */
import { useCallback, useEffect, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { AlertTriangleIcon, CheckIcon, RefreshCwIcon } from "lucide-react";
import { Button } from "@/components/panelui/button";
import { Frame } from "@/components/panelui/frame";
import { Spinner } from "@/components/panelui/spinner";
import { ErrorText } from "@/components/ScreenHeader";
import {
  getPipelineSettings,
  pipelineHealth,
  savePipelineSettings,
  suggestPython,
  type PipelineHealth,
  type PipelineSettings as Paths,
} from "@/lib/ipc";

interface Props {
  /** Called after the paths change, so the shell can reload the library. */
  onPathsChanged: () => void;
}

export function Settings({ onPathsChanged }: Props) {
  const [paths, setPaths] = useState<Paths | null>(null);
  const [health, setHealth] = useState<PipelineHealth | null>(null);
  const [checking, setChecking] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [details, setDetails] = useState(false);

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
    let live = true;
    getPipelineSettings()
      .then((s) => {
        if (!live) return;
        setPaths(s);
        if (s.shortsRoot && s.python) return runHealth();
        setDetails(true);
      })
      .catch((e) => live && setError(String(e)));
    return () => {
      live = false;
    };
  }, [runHealth]);

  async function save(next: Paths) {
    setPaths(next);
    try {
      await savePipelineSettings(next);
      onPathsChanged();
      if (next.shortsRoot && next.python) await runHealth();
    } catch (e) {
      setError(String(e));
    }
  }

  async function chooseFolder() {
    try {
      const dir = await open({ directory: true, title: "Choose the video engine folder" });
      if (typeof dir !== "string") return;
      await save({ shortsRoot: dir, python: (await suggestPython(dir)) ?? paths?.python ?? null });
    } catch (e) {
      setError(`Could not open the folder picker: ${e}`);
    }
  }

  async function choosePython() {
    try {
      const file = await open({ directory: false, title: "Choose the engine's Python" });
      if (typeof file !== "string") return;
      await save({ shortsRoot: paths?.shortsRoot ?? null, python: file });
    } catch (e) {
      setError(`Could not open the file picker: ${e}`);
    }
  }

  const missing = paths !== null && (!paths.shortsRoot || !paths.python);
  const failed = health?.checks.filter((c) => !c.ok) ?? [];

  let status;
  if (!paths || checking) {
    status = { icon: <Spinner className="size-4" />, tone: "bg-muted", title: "Checking…", text: "Looking at the video engine." };
  } else if (missing) {
    status = {
      icon: <AlertTriangleIcon className="size-4" />,
      tone: "bg-warning/15 text-warning",
      title: "Not found",
      text: "Takeforge could not find the video engine. Choose its folder below.",
    };
  } else if (health?.ok) {
    status = {
      icon: <CheckIcon className="size-4" />,
      tone: "bg-success/15 text-success",
      title: "Ready",
      text: `Voices, fonts and music in place${health.voices.length ? ` · ${health.voices.length} voices` : ""}`,
    };
  } else {
    status = {
      icon: <AlertTriangleIcon className="size-4" />,
      tone: "bg-destructive/15 text-destructive",
      title: "Needs attention",
      text: error ? "The check could not run." : `${failed.length} thing${failed.length === 1 ? "" : "s"} to fix below.`,
    };
  }

  return (
    <div className="min-h-0 flex-1 overflow-y-auto px-8 py-6">
      <section className="mx-auto flex max-w-3xl flex-col gap-5">
        <h1 className="text-2xl font-semibold tracking-tight">Settings</h1>
        <Frame>
          <Frame.Header>
            <Frame.Title>Video engine</Frame.Title>
            <Frame.Action>
              <Button size="sm" variant="ghost" onClick={runHealth} loading={checking} disabled={missing || !paths}>
                <RefreshCwIcon />
                Check again
              </Button>
            </Frame.Action>
          </Frame.Header>
          <Frame.Panel>
            <Frame.Row>
              <Frame.Media className={`size-9 rounded-lg ${status.tone}`}>{status.icon}</Frame.Media>
              <Frame.Content className="whitespace-normal">
                <Frame.Title as="p">{status.title}</Frame.Title>
                <Frame.Description>{status.text}</Frame.Description>
              </Frame.Content>
              <Frame.Actions>
                <Button size="sm" variant="ghost" onClick={() => setDetails((d) => !d)} aria-expanded={details}>
                  {details ? "Hide details" : "Details"}
                </Button>
              </Frame.Actions>
            </Frame.Row>
            {error && (
              <Frame.Row>
                <Frame.Content className="whitespace-normal">
                  <ErrorText>{error}</ErrorText>
                </Frame.Content>
              </Frame.Row>
            )}
            {failed.map((check) => (
              <Frame.Row key={check.name}>
                <Frame.Content className="whitespace-normal">
                  <Frame.Title as="p">{check.name}</Frame.Title>
                  <Frame.Description>{check.remedy}</Frame.Description>
                </Frame.Content>
              </Frame.Row>
            ))}
            {details && (
              <>
                <Frame.Row>
                  <Frame.Content>
                    <Frame.Title as="p">Engine folder</Frame.Title>
                    <Frame.Description className="truncate font-mono text-xs">
                      {paths?.shortsRoot ?? "Not chosen"}
                    </Frame.Description>
                  </Frame.Content>
                  <Frame.Actions>
                    <Button size="sm" variant="outline" onClick={chooseFolder}>
                      Change…
                    </Button>
                  </Frame.Actions>
                </Frame.Row>
                <Frame.Row>
                  <Frame.Content>
                    <Frame.Title as="p">Python</Frame.Title>
                    <Frame.Description className="truncate font-mono text-xs">
                      {paths?.python ?? "Not chosen"}
                    </Frame.Description>
                  </Frame.Content>
                  <Frame.Actions>
                    <Button size="sm" variant="outline" onClick={choosePython}>
                      Change…
                    </Button>
                  </Frame.Actions>
                </Frame.Row>
              </>
            )}
          </Frame.Panel>
        </Frame>
      </section>
    </div>
  );
}
