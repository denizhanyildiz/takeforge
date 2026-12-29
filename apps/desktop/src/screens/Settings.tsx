/**
 * Settings → Video engine. Takeforge finds the legacy shorts pipeline and its Python on its own
 * (`PipelineSettings::load_or_detect`), so the page leads with one status line; the paths sit
 * behind Details for when detection is wrong (ADR-0006: never a terminal, never a path on first
 * run). The health check runs when the page opens or on request — never on a timer.
 */
import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { AlertTriangleIcon, CheckIcon, RefreshCwIcon, SearchIcon } from "lucide-react";
import { AlertDialog } from "@/components/panelui/alert-dialog";
import { Button } from "@/components/panelui/button";
import { Frame } from "@/components/panelui/frame";
import { Spinner } from "@/components/panelui/spinner";
import { ErrorText } from "@/components/ScreenHeader";
import { Input } from "@/components/panelui/input";
import { Select } from "@/components/panelui/select";
import { Textarea } from "@/components/panelui/textarea";
import { ApiKeys } from "@/screens/ApiKeys";
import { ConnectedModels } from "@/screens/ConnectedModels";
import { MediaTools } from "@/screens/MediaTools";
import { Models } from "@/screens/Models";
import { Style } from "@/screens/Style";
import { APP_LANGUAGES, appLanguage, setAppLanguage, t } from "@/i18n";
import { useHeavyRun } from "@/lib/heavy";
import { deleteTemplate, saveTemplate, savedTemplates } from "@/lib/slash";
import { savedHelper, saveHelper, type Helper } from "@/lib/polish";
import {
  appInfo,
  chatEnabled,
  chatTools,
  getPipelineSettings,
  engineCreate,
  pipelineHealth,
  savePipelineSettings,
  suggestPython,
  type PipelineHealth,
  type PipelineSettings as Paths,
  type UpdateInfo,
  updateCheck,
  updateInstall,
} from "@/lib/ipc";

interface Props {
  /** The page to open first. */
  start?: Page;
  /** Called after the paths change, so the shell can reload the library. */
  onPathsChanged: () => void;
}

/** The language of the app's own texts. Changing it draws the window again: not during a long job,
 *  and asked first, because an answer being written and unsaved text are lost. */
function AppLanguage() {
  const busy = useHeavyRun() !== null;
  const [next, setNext] = useState<string | null>(null);
  const list = useRef<HTMLButtonElement>(null);
  const name = (id: string) => <span translate="no">{APP_LANGUAGES.find(([known]) => known === id)?.[1]}</span>;
  return (
    <div className="mt-auto flex flex-col gap-1 px-2 pt-4">
      <span className="text-xs text-muted-foreground">Language of the app</span>
      <Select
        value={appLanguage()}
        disabled={busy}
        onValueChange={(v) => v !== null && v !== appLanguage() && setNext(String(v))}
      >
        <Select.Trigger ref={list} aria-label="Language of the app">
          <Select.Value>{(id) => name(String(id))}</Select.Value>
        </Select.Trigger>
        <Select.Content>
          {APP_LANGUAGES.map(([id]) => (
            <Select.Item key={id} value={id}>
              {name(id)}
            </Select.Item>
          ))}
        </Select.Content>
      </Select>
      <AlertDialog open={next !== null} onOpenChange={(open) => !open && setNext(null)}>
        <AlertDialog.Content tone="warning" finalFocus={list}>
          <AlertDialog.Title>Change the language now?</AlertDialog.Title>
          <AlertDialog.Description>
            Takeforge draws its window again. An answer or a scenario being written, scenes being drawn, previews you
            did not keep and changes you did not save are lost. Your videos stay as they are.
          </AlertDialog.Description>
          <AlertDialog.Footer>
            <AlertDialog.Cancel />
            <AlertDialog.Action onClick={() => setAppLanguage(next ?? appLanguage())}>Change language</AlertDialog.Action>
          </AlertDialog.Footer>
        </AlertDialog.Content>
      </AlertDialog>
    </div>
  );
}

/** Saved prompt templates: typed as `/name` in the message box. */
function Templates() {
  const [list, setList] = useState(savedTemplates);
  const [name, setName] = useState("");
  const [text, setText] = useState("");
  const add = () => {
    setList(saveTemplate(name, text));
    setName("");
    setText("");
  };
  return (
    <Frame>
      <Frame.Header>
        <Frame.Title>Prompt templates</Frame.Title>
      </Frame.Header>
      <Frame.Panel>
        <Frame.Row>
          <Frame.Content className="whitespace-normal">
            <Frame.Description>
              Type / in the message box to pick one. You can also select text there, right-click and choose Save as
              template.
            </Frame.Description>
          </Frame.Content>
        </Frame.Row>
        {list.map((t) => (
          <Frame.Row key={t.name}>
            <Frame.Content className="whitespace-normal">
              <Frame.Title as="p">/{t.name}</Frame.Title>
              <Frame.Description className="line-clamp-2">{t.text}</Frame.Description>
            </Frame.Content>
            <Frame.Actions>
              <Button size="sm" variant="outline" onClick={() => setList(deleteTemplate(t.name))}>
                Delete
              </Button>
            </Frame.Actions>
          </Frame.Row>
        ))}
        <Frame.Row>
          <Frame.Content className="flex flex-col gap-2 whitespace-normal">
            <Input aria-label="Template name" placeholder="Name, e.g. title-ideas" value={name} onChange={(e) => setName(e.target.value)} />
            <Textarea aria-label="Template text" placeholder="What it puts in the message box" value={text} onChange={(e) => setText(e.target.value)} />
          </Frame.Content>
          <Frame.Actions>
            <Button size="sm" disabled={!name.trim() || !text.trim()} onClick={add}>
              Add
            </Button>
          </Frame.Actions>
        </Frame.Row>
      </Frame.Panel>
    </Frame>
  );
}

/** Which small model fixes text in the message box: Haiku through Claude Code, or a local model. */
function WritingHelper() {
  const [options, setOptions] = useState<(Helper & { label: string })[] | null>(null);
  const [chosen, setChosen] = useState(savedHelper);

  useEffect(() => {
    let live = true;
    (async () => {
      const info = await appInfo();
      if (!info.personalCli || !(await chatEnabled())) return;
      const tools = await chatTools();
      const list: (Helper & { label: string })[] = [];
      if (tools.some((t) => t.id === "claude" && t.installed && t.signIn !== "signedOut")) {
        list.push({ tool: "claude", model: "haiku", label: "Claude Haiku (your Claude Code)" });
      }
      for (const m of tools.find((t) => t.id === "local")?.models ?? []) {
        list.push({ tool: "local", model: m.value, label: `${m.label} (${m.note || "this computer"})` });
      }
      if (live) setOptions(list);
    })().catch(() => live && setOptions(null));
    return () => {
      live = false;
    };
  }, []);

  if (!options) return null;
  return (
    <Frame>
      <Frame.Header>
        <Frame.Title>Writing helper</Frame.Title>
      </Frame.Header>
      <Frame.Panel>
        <Frame.Row>
          <Frame.Content className="whitespace-normal">
            <Frame.Description>
              Models get everything in English, so this small model translates what you write in another language. It
              also fixes a text you select and right-click in the message box.
            </Frame.Description>
          </Frame.Content>
        </Frame.Row>
        {options.length === 0 && (
          <Frame.Row>
            <Frame.Content className="whitespace-normal">
              <Frame.Description>Connect Claude Code or start a local model server first.</Frame.Description>
            </Frame.Content>
          </Frame.Row>
        )}
        {options.map((o) => {
          const on = o.tool === chosen.tool && o.model === chosen.model;
          return (
            <Frame.Row key={`${o.tool}:${o.model}`}>
              <Frame.Content>
                <Frame.Title as="p">{o.label}</Frame.Title>
              </Frame.Content>
              <Frame.Actions>
                <Button
                  size="sm"
                  variant={on ? "default" : "outline"}
                  onClick={() => {
                    const next = { tool: o.tool, model: o.model };
                    saveHelper(next);
                    setChosen(next);
                  }}
                >
                  {on ? "Chosen" : "Choose"}
                </Button>
              </Frame.Actions>
            </Frame.Row>
          );
        })}
      </Frame.Panel>
    </Frame>
  );
}

/** Check the release feed for a newer signed build and install it (TF-00125). */
function Updates() {
  const [version, setVersion] = useState<string | null>(null);
  const [found, setFound] = useState<UpdateInfo | null | undefined>(undefined);
  const [busy, setBusy] = useState<"check" | "install" | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    appInfo()
      .then((i) => setVersion(i.version))
      .catch(() => setVersion(null));
  }, []);

  async function run(what: "check" | "install") {
    setBusy(what);
    setError(null);
    try {
      if (what === "check") setFound(await updateCheck());
      else await updateInstall();
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(null);
    }
  }

  let text = "Look for a newer version of Takeforge.";
  if (found === null) text = "You have the newest version.";
  if (found) text = `Version ${found.version} is available. Takeforge restarts after installing it.`;

  return (
    <Frame>
      <Frame.Header>
        <Frame.Title>Takeforge {version ?? ""}</Frame.Title>
      </Frame.Header>
      <Frame.Panel>
        <Frame.Row>
          <Frame.Content className="whitespace-normal">
            <Frame.Description>{text}</Frame.Description>
            {found?.notes && <p className="mt-2 whitespace-pre-wrap text-sm">{found.notes}</p>}
          </Frame.Content>
          <Frame.Actions>
            {found ? (
              <Button size="sm" disabled={busy !== null} onClick={() => run("install")}>
                {busy === "install" ? <Spinner className="size-4" /> : null}
                {busy === "install" ? "Installing…" : "Install and restart"}
              </Button>
            ) : (
              <Button size="sm" variant="outline" disabled={busy !== null} onClick={() => run("check")}>
                {busy === "check" ? <Spinner className="size-4" /> : <RefreshCwIcon className="size-4" />}
                Check for updates
              </Button>
            )}
          </Frame.Actions>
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
  );
}

export type Page = "engine" | "style" | "roles" | "models" | "keys" | "templates" | "updates";

const PAGES: { id: Page; label: string }[] = [
  { id: "engine", label: "Video engine" },
  { id: "style", label: "Look & sound" },
  { id: "roles", label: "Models" },
  { id: "models", label: "Connected models" },
  { id: "keys", label: "API keys" },
  { id: "templates", label: "Prompt templates" },
  { id: "updates", label: "Updates" },
];

/** For comparing: small letters without accents, so "gorunus" finds "Görünüş". */
const plain = (text: string) =>
  text.toLocaleLowerCase(appLanguage()).normalize("NFD").replace(/\p{M}/gu, "").replaceAll("ı", "i");

/**
 * Leaves only the settings that have every word of `query` on screen. It reads the drawn text, so it
 * searches in the app's language and knows every setting without a list to keep up to date. Pages
 * fill in while they load, so it looks again on each change. Returns whether nothing matches.
 */
function useFilter(query: string) {
  const box = useRef<HTMLElement>(null);
  const [none, setNone] = useState(false);
  const words = plain(query).split(/\s+/).filter(Boolean).join(" ");
  useLayoutEffect(() => {
    const root = box.current;
    if (!root || !words) return setNone(false);
    const has = (text: string | null) => words.split(" ").every((w) => plain(text ?? "").includes(w));
    const apply = () => {
      let any = false;
      for (const page of root.querySelectorAll<HTMLElement>("[data-page]")) {
        const whole = has(page.dataset.page ?? "");
        let shown = false;
        for (const frame of page.querySelectorAll<HTMLElement>("[data-slot=frame]")) {
          const match = whole || has(frame.textContent);
          frame.hidden = !match;
          shown ||= match;
        }
        page.hidden = !shown;
        any ||= shown;
      }
      setNone(!any);
    };
    apply();
    const watch = new MutationObserver(apply);
    watch.observe(root, { childList: true, subtree: true, characterData: true });
    return () => {
      watch.disconnect();
      root.querySelectorAll<HTMLElement>("[data-page], [data-slot=frame]").forEach((el) => (el.hidden = false));
    };
  }, [words]);
  return { box, none, searching: words !== "" };
}

export function Settings({ start = "engine", onPathsChanged }: Props) {
  const [page, setPage] = useState<Page>(start);
  const [paths, setPaths] = useState<Paths | null>(null);
  const [health, setHealth] = useState<PipelineHealth | null>(null);
  const [checking, setChecking] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [details, setDetails] = useState(false);
  const [query, setQuery] = useState("");
  const { box, none, searching } = useFilter(query);
  /** Every page stays in place after a search, with what was changed there, until another is chosen. */
  const [all, setAll] = useState(false);
  if (searching && !all) setAll(true);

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
      const dir = await open({ directory: true, title: t("Choose the video engine folder") });
      if (typeof dir !== "string") return;
      await save({ shortsRoot: dir, python: (await suggestPython(dir)) ?? paths?.python ?? null });
    } catch (e) {
      setError(`Could not open the folder picker: ${e}`);
    }
  }

  async function createFolder() {
    setError(null);
    try {
      await engineCreate();
      const next = await getPipelineSettings();
      setPaths(next);
      onPathsChanged();
      if (next.shortsRoot && next.python) await runHealth();
    } catch (e) {
      setError(String(e));
    }
  }

  async function choosePython() {
    try {
      const file = await open({ directory: false, title: t("Choose the engine's Python") });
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
      text: paths?.shortsRoot
        ? "See Media tools below, or choose the engine's Python in Details."
        : "No engine folder yet. Create a Takeforge folder, or choose an existing one below.",
    };
  } else if (health?.ok) {
    status = {
      icon: <CheckIcon className="size-4" />,
      tone: "bg-success/15 text-success",
      title: "Ready",
      text: `Settings and fonts in place${health.voices.length ? ` · ${health.voices.length} local voices` : " · voices are fetched on first use"}`,
    };
  } else {
    status = {
      icon: <AlertTriangleIcon className="size-4" />,
      tone: "bg-destructive/15 text-destructive",
      title: "Needs attention",
      text: error ? "The check could not run." : `${failed.length} thing${failed.length === 1 ? "" : "s"} to fix below.`,
    };
  }

  /** Go to a page, leaving the search. */
  const show = (id: Page) => {
    setQuery("");
    setAll(false);
    setPage(id);
  };

  const contents: Record<Page, () => React.ReactNode> = {
    engine: () => (
      <>
        <h1 className="text-2xl font-semibold tracking-tight">Video engine</h1>
        <Frame>
          <Frame.Header>
            <Frame.Title>Status</Frame.Title>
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
                {!searching && (
                  <Button size="sm" variant="ghost" onClick={() => setDetails((d) => !d)} aria-expanded={details}>
                    {details ? "Hide details" : "Details"}
                  </Button>
                )}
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
            {(details || searching) && (
              <>
                <Frame.Row>
                  <Frame.Content>
                    <Frame.Title as="p">Engine folder</Frame.Title>
                    <Frame.Description className="truncate font-mono text-xs">
                      {paths?.shortsRoot ?? "Not chosen"}
                    </Frame.Description>
                  </Frame.Content>
                  <Frame.Actions>
                    {!paths?.shortsRoot && (
                      <Button size="sm" onClick={createFolder}>
                        Create a Takeforge folder
                      </Button>
                    )}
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
        <MediaTools
          python={paths?.python ?? null}
          onInstalled={async () => {
            setPaths(await getPipelineSettings());
            onPathsChanged();
            await runHealth();
          }}
        />
      </>
    ),
    style: () => (
      <>
        <h1 className="text-2xl font-semibold tracking-tight">Look & sound</h1>
        <Style />
      </>
    ),
    roles: () => <Models onOpenKeys={() => show("keys")} />,
    models: () => <ConnectedModels onOpenKeys={() => show("keys")} />,
    keys: () => (
      <>
        <h1 className="text-2xl font-semibold tracking-tight">API keys</h1>
        <ApiKeys />
      </>
    ),
    templates: () => (
      <>
        <h1 className="text-2xl font-semibold tracking-tight">Prompt templates</h1>
        <WritingHelper />
        <Templates />
      </>
    ),
    updates: () => (
      <>
        <h1 className="text-2xl font-semibold tracking-tight">Updates</h1>
        <Updates />
      </>
    ),
  };

  return (
    <div className="flex min-h-0 flex-1">
      <nav aria-label="Settings" className="flex w-52 shrink-0 flex-col gap-1 border-r px-3 py-6">
        <p className="mb-3 px-2 text-sm font-semibold">Settings</p>
        <Input.Group className="mb-2">
          <Input.Addon>
            <SearchIcon />
          </Input.Addon>
          <Input
            type="search"
            placeholder="Search settings"
            aria-label="Search settings"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
          />
        </Input.Group>
        {PAGES.map((p) => (
          <button
            key={p.id}
            type="button"
            aria-current={!searching && page === p.id ? "page" : undefined}
            onClick={() => show(p.id)}
            className={`rounded-lg px-2 py-2 text-left text-sm outline-none focus-visible:ring-2 focus-visible:ring-ring ${
              !searching && page === p.id ? "bg-accent font-semibold text-accent-foreground" : "text-muted-foreground hover:bg-accent/60"
            }`}
          >
            {p.label}
          </button>
        ))}
        <AppLanguage />
      </nav>
      <div className="min-h-0 flex-1 overflow-y-auto px-8 py-6">
      <section ref={box} className="mx-auto flex max-w-3xl flex-col gap-5">
        {none && <p role="status" className="text-muted-foreground">No setting matches.</p>}
        {PAGES.filter((p) => all || page === p.id).map((p) => (
          // The page used last while searching is the open one when the search is cleared.
          <div
            key={p.id}
            data-page={t(p.label)}
            className={searching || page === p.id ? "flex flex-col gap-5" : "hidden"}
            onFocusCapture={() => setPage(p.id)}
            onClickCapture={() => setPage(p.id)}
          >
            {contents[p.id]()}
          </div>
        ))}
      </section>
      </div>
    </div>
  );
}
