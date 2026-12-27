/**
 * Settings → Connected models (TF-00071, ADR-0012). One overview of every way a model can be
 * reached: the user's own CLI subscriptions (with the usage bars each tool prints for itself),
 * API keys, local servers and the manual hand-off.
 *
 * Nothing here runs on a timer: the page looks when it opens and when Refresh is pressed. Only
 * what the tools say is shown (signed in or not, models, usage meters); plan names and
 * credentials are never read.
 */
import { dateLocale } from "@/i18n";
import { useCallback, useEffect, useRef, useState } from "react";
import { RefreshCwIcon } from "lucide-react";
import { Badge } from "@/components/panelui/badge";
import { Button } from "@/components/panelui/button";
import { Frame } from "@/components/panelui/frame";
import { ErrorText } from "@/components/ScreenHeader";
import {
  appInfo,
  chatCancelSetup,
  chatEnabled,
  chatInstall,
  chatSetEnabled,
  chatSignIn,
  chatTools,
  chatUsage,
  keyStatus,
  type CliTool,
  type KeyStatus,
  type ToolStatus,
  type UsageMeter,
} from "@/lib/ipc";

/** Descriptions in a row are single-line by default; these ones are sentences and must wrap. */
const WRAP =
  "in-data-[slot=frame-content]:overflow-visible in-data-[slot=frame-content]:text-clip in-data-[slot=frame-content]:whitespace-normal";

type Tone = "success" | "warning" | "secondary";

interface Row {
  id: string;
  name: string;
  detail: string;
  status: string;
  tone: Tone;
  models: string[];
  action?: { label: string; run: () => void };
  /** Set for the CLI tools: where the usage bars come from. */
  tool?: CliTool;
}

interface UsageState {
  loading: boolean;
  meters: UsageMeter[] | null;
  error: string | null;
}

const KEY_NAMES: Record<KeyStatus["provider"], string> = {
  anthropic: "Anthropic",
  openai: "OpenAI",
  gemini: "Google Gemini",
};

const CLI_NAMES: Record<string, string> = {
  claude: "Claude Code",
  codex: "Codex",
  antigravity: "Gemini (Antigravity)",
};

/** Reset times come as a date text or an ISO time; show ISO ones in the user's locale. */
function resetText(resets: string): string {
  if (/^\d{4}-\d{2}-\d{2}T/.test(resets)) {
    const when = new Date(resets);
    if (!Number.isNaN(when.getTime())) return when.toLocaleString(dateLocale(), { dateStyle: "medium", timeStyle: "short" });
  }
  return resets;
}

function Meter({ meter }: { meter: UsageMeter }) {
  const used = Math.min(100, Math.max(0, meter.percentUsed));
  const tone = used >= 85 ? "bg-destructive" : used >= 60 ? "bg-warning" : "bg-success";
  return (
    <div className="flex max-w-md flex-col gap-1">
      <div className="flex justify-between gap-3 text-xs">
        <span>{meter.label}</span>
        <span className="font-medium">{used}% used</span>
      </div>
      <div
        role="progressbar"
        aria-label={meter.label}
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={used}
        className="h-2 overflow-hidden rounded-full bg-muted"
      >
        <div className={`h-full rounded-full ${tone}`} style={{ width: `${used}%` }} />
      </div>
      {meter.resets && <span className="text-xs text-muted-foreground">Resets {resetText(meter.resets)}</span>}
    </div>
  );
}

function UsageBlock({ tool, usage }: { tool: CliTool; usage: UsageState | undefined }) {
  if (tool === "codex") {
    return <p className="text-xs text-muted-foreground">Codex has no usage readout Takeforge can use yet.</p>;
  }
  if (!usage) return null;
  if (usage.loading) return <p className="text-xs text-muted-foreground">Reading usage…</p>;
  if (usage.error) return <p className="text-xs text-muted-foreground">{usage.error}</p>;
  if (!usage.meters?.length) return <p className="text-xs text-muted-foreground">The tool reported no usage figures.</p>;
  return (
    <div className="mt-1 flex flex-col gap-2">
      {usage.meters.map((m) => (
        <Meter key={m.label} meter={m} />
      ))}
    </div>
  );
}

interface Props {
  /** Opens Settings → API keys. */
  onOpenKeys: () => void;
}

/** The Connected models page. */
export function ConnectedModels({ onOpenKeys }: Props) {
  const [loaded, setLoaded] = useState(false);
  const [refreshing, setRefreshing] = useState(false);
  const [cliBuild, setCliBuild] = useState(false);
  const [routeOn, setRouteOn] = useState(false);
  const [tools, setTools] = useState<ToolStatus[]>([]);
  const [keys, setKeys] = useState<KeyStatus[]>([]);
  const [usage, setUsage] = useState<Partial<Record<CliTool, UsageState>>>({});
  const [error, setError] = useState<string | null>(null);
  const [setup, setSetup] = useState<{ tool: CliTool; what: "install" | "sign-in" } | null>(null);
  const [setupError, setSetupError] = useState<string | null>(null);
  // A Refresh that is superseded must not write its older answers over the newer ones.
  const generation = useRef(0);

  const refresh = useCallback(async () => {
    const mine = ++generation.current;
    setRefreshing(true);
    setError(null);
    try {
      const info = await appInfo();
      const on = info.personalCli && (await chatEnabled());
      const [keyList, toolList] = await Promise.all([keyStatus(), on ? chatTools() : Promise.resolve([] as ToolStatus[])]);
      if (mine !== generation.current) return;
      setCliBuild(info.personalCli);
      setRouteOn(on);
      setKeys(keyList);
      setTools(toolList);
      setLoaded(true);
      // Usage is read after the list shows, tool by tool, so a slow tool does not hold the page.
      const readable = toolList.filter((t) => t.id !== "local" && t.id !== "codex" && t.installed && t.signIn === "signedIn");
      setUsage(Object.fromEntries(readable.map((t) => [t.id, { loading: true, meters: null, error: null }])));
      await Promise.all(
        readable.map(async (t) => {
          let next: UsageState;
          try {
            next = { loading: false, meters: await chatUsage(t.id), error: null };
          } catch (e) {
            next = { loading: false, meters: null, error: String(e) };
          }
          if (mine === generation.current) setUsage((u) => ({ ...u, [t.id]: next }));
        }),
      );
    } catch (e) {
      if (mine === generation.current) {
        setError(String(e));
        setLoaded(true);
      }
    } finally {
      if (mine === generation.current) setRefreshing(false);
    }
  }, []);

  useEffect(() => {
    void refresh();
  }, [refresh]);

  const runSetup = (tool: CliTool, what: "install" | "sign-in") => {
    setSetupError(null);
    setSetup({ tool, what });
    (what === "install" ? chatInstall(tool) : chatSignIn(tool))
      .catch((e) => setSetupError(String(e)))
      .finally(() => {
        setSetup(null);
        void refresh();
      });
  };

  const subscriptionRows: Row[] = tools
    .filter((t) => t.id !== "local")
    .map((t) => {
      const base = { id: t.id, name: CLI_NAMES[t.id] ?? t.id, models: t.models.map((m) => m.label), tool: t.id };
      if (!t.installed) {
        return {
          ...base,
          detail: t.canInstall
            ? "Not installed. Takeforge runs the provider's official installer."
            : "Not installed. Install it from the provider's website, then press Refresh.",
          status: "Not installed",
          tone: "secondary" as const,
          action: t.canInstall ? { label: "Install", run: () => runSetup(t.id, "install") } : undefined,
        };
      }
      if (t.signIn === "signedOut") {
        return {
          ...base,
          detail: "Installed, but you are signed out.",
          status: "Signed out",
          tone: "warning" as const,
          action: { label: "Sign in", run: () => runSetup(t.id, "sign-in") },
        };
      }
      if (t.signIn === "signedIn") {
        return { ...base, detail: "Signed in.", status: "Signed in", tone: "success" as const };
      }
      return {
        ...base,
        detail: "Installed. It did not say whether it is signed in.",
        status: "Unknown",
        tone: "secondary" as const,
        action: { label: "Sign in", run: () => runSetup(t.id, "sign-in") },
      };
    });

  const local = tools.find((t) => t.id === "local");
  const localRows: Row[] = ["Ollama", "LM Studio"].map((name) => {
    const running = local?.servers.includes(name) ?? false;
    return {
      id: name,
      name,
      detail: running ? "Running on this computer. Nothing you write leaves it." : "Not running. Start it with a model loaded, then press Refresh.",
      status: running ? "Running" : "Not running",
      tone: running ? ("success" as const) : ("secondary" as const),
      models: local?.models.filter((m) => m.note === name).map((m) => m.label) ?? [],
    };
  });

  const keyRows: Row[] = keys.map((k) => ({
    id: k.provider,
    name: KEY_NAMES[k.provider],
    detail: k.saved ? "Key saved in your keychain." : "No key yet.",
    status: k.saved ? "Key saved" : "No key",
    tone: k.saved ? ("success" as const) : ("secondary" as const),
    models: [],
    action: k.saved ? undefined : { label: "Add key", run: onOpenKeys },
  }));

  const manualRow: Row = {
    id: "manual",
    name: "Manual hand-off",
    detail: "Works with any chat subscription, with no setup.",
    status: "Always ready",
    tone: "success",
    models: [],
  };

  const all = [...(routeOn ? subscriptionRows : []), ...keyRows, ...localRows, manualRow];
  const ready = all.filter((r) => r.tone === "success").length;
  const modelCount = all.reduce((n, r) => n + r.models.length, 0);
  const attention = all.filter((r) => r.tone === "warning").length;

  const groups: { title: string; about: string; rows: Row[]; extra?: React.ReactNode }[] = [];
  if (cliBuild) {
    groups.push({
      title: "Your own subscriptions",
      about:
        "Programs you installed and signed in to yourself. Takeforge starts them for you and never sees their credentials.",
      rows: subscriptionRows,
      extra: !routeOn && (
        <Frame.Row>
          <Frame.Content className="whitespace-normal">
            <Frame.Title as="p">Switched off</Frame.Title>
            <Frame.Description className={WRAP}>Turn on "Use my own plan" to see Claude Code, Codex and Gemini here.</Frame.Description>
          </Frame.Content>
          <Frame.Actions>
            <Button
              size="sm"
              onClick={() =>
                chatSetEnabled(true)
                  .then(refresh)
                  .catch((e) => setError(String(e)))
              }
            >
              Switch on
            </Button>
          </Frame.Actions>
        </Frame.Row>
      ),
    });
  }
  groups.push(
    { title: "API keys", about: "Pay-per-use keys kept in your keychain. Manage them under API keys.", rows: keyRows },
    {
      title: "On this computer",
      about: "Free and private. Found by looking at the usual local ports when you press Refresh.",
      rows: localRows,
    },
    {
      title: "Copy and paste",
      about: "Always available. Takeforge builds the prompt, you paste it into any chat and paste the answer back.",
      rows: [manualRow],
    },
  );

  return (
    <section className="flex flex-col gap-5">
      <div className="flex flex-wrap items-start gap-3">
        <div className="flex min-w-64 flex-1 flex-col gap-1">
          <h1 className="text-2xl font-semibold tracking-tight">Connected models</h1>
          <p className="text-sm text-muted-foreground">
            Every way Takeforge can reach an AI model right now. Nothing here is checked in the background: press Refresh
            to look again.
          </p>
        </div>
        <Button variant="outline" onClick={() => void refresh()} loading={refreshing}>
          <RefreshCwIcon />
          Refresh
        </Button>
      </div>

      {error && <ErrorText>{error}</ErrorText>}
      {setupError && <ErrorText>{setupError}</ErrorText>}

      {loaded && (
        <div className="grid grid-cols-3 gap-3">
          {[
            { n: ready, label: "routes ready" },
            { n: modelCount, label: "models you can pick" },
            { n: attention, label: "need attention" },
          ].map((tile) => (
            <div key={tile.label} className="rounded-xl border bg-card px-4 py-3">
              <div className="text-2xl font-semibold">{tile.n}</div>
              <div className="text-xs text-muted-foreground">{tile.label}</div>
            </div>
          ))}
        </div>
      )}

      {loaded &&
        groups.map((g) => (
          <Frame key={g.title}>
            <Frame.Header>
              <Frame.Title>{g.title}</Frame.Title>
            </Frame.Header>
            <Frame.Panel>
              <Frame.Row>
                <Frame.Content className="whitespace-normal">
                  <Frame.Description className={WRAP}>{g.about}</Frame.Description>
                </Frame.Content>
              </Frame.Row>
              {g.extra}
              {g.rows.map((r) => {
                const busy = setup?.tool === r.tool && r.tool !== undefined;
                return (
                  <Frame.Row key={r.id}>
                    <Frame.Content className="flex flex-col gap-1 whitespace-normal">
                      <Frame.Title as="p">{r.name}</Frame.Title>
                      <Frame.Description className={WRAP}>
                        {busy
                          ? setup?.what === "install"
                            ? "Installing…"
                            : "Finish signing in on the page that opened in your browser…"
                          : r.detail}
                      </Frame.Description>
                      {r.models.length > 0 && (
                        <div className="mt-1 flex flex-wrap gap-1.5">
                          {r.models.map((m) => (
                            <span key={m} className="rounded-md bg-muted px-2 py-0.5 text-xs">
                              {m}
                            </span>
                          ))}
                        </div>
                      )}
                      {r.tool && r.status === "Signed in" && <UsageBlock tool={r.tool} usage={usage[r.tool]} />}
                      {r.tool === "codex" && r.status !== "Signed in" && r.status !== "Not installed" && (
                        <p className="text-xs text-muted-foreground">Usage appears here after you sign in, if Codex can report it.</p>
                      )}
                    </Frame.Content>
                    <Frame.Actions>
                      <Badge variant={r.tone}>{r.status}</Badge>
                      {busy ? (
                        <Button size="sm" variant="outline" onClick={() => void chatCancelSetup()}>
                          Cancel
                        </Button>
                      ) : (
                        r.action && (
                          <Button size="sm" variant="outline" disabled={setup !== null} onClick={r.action.run}>
                            {r.action.label}
                          </Button>
                        )
                      )}
                    </Frame.Actions>
                  </Frame.Row>
                );
              })}
            </Frame.Panel>
          </Frame>
        ))}

      <p className="rounded-lg bg-info/10 px-4 py-3 text-sm text-foreground">
        <b>Where these numbers come from.</b> Takeforge asks your own Claude Code or Gemini to print its usage and keeps
        only the bars and reset times you see here. It never reads your credentials or plan name, and it looks only when
        you open this page or press Refresh. Spending on API keys and local models will appear on the usage screen later.
      </p>
    </section>
  );
}
