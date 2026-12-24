/**
 * Settings → MCP servers (TF-00103, M4). The user's own MCP servers: paste a config, test a server
 * (it starts, lists its tools and stops), and set Ask / Allow / Deny for the server and each tool.
 *
 * Values of a server's `env` (API keys, tokens) go to the system keychain on paste and are never
 * shown again; only their names are listed. Nothing starts on its own: only Test starts a server.
 */
import { useEffect, useState } from "react";
import { CheckIcon } from "lucide-react";
import { Badge } from "@/components/panelui/badge";
import { Button } from "@/components/panelui/button";
import { Frame } from "@/components/panelui/frame";
import { Textarea } from "@/components/panelui/textarea";
import { ErrorText } from "@/components/ScreenHeader";
import {
  mcpImport,
  mcpList,
  mcpRemove,
  mcpSetPermission,
  mcpTest,
  type McpDecision,
  type McpTool,
  type McpView,
} from "@/lib/ipc";

const WRAP =
  "in-data-[slot=frame-content]:overflow-visible in-data-[slot=frame-content]:text-clip in-data-[slot=frame-content]:whitespace-normal";

const EXAMPLE = `{
  "mcpServers": {
    "files": { "command": "npx", "args": ["-y", "@modelcontextprotocol/server-filesystem", "/Users/me/Videos"] }
  }
}`;

/** Ask / Allow / Deny as three buttons (a radio group). */
function DecisionPicker({
  value,
  label,
  onChange,
}: {
  value: McpDecision;
  label: string;
  onChange: (d: McpDecision) => void;
}) {
  return (
    <div role="radiogroup" aria-label={label} className="flex gap-1">
      {(["ask", "allow", "deny"] as const).map((d) => (
        <Button
          key={d}
          size="sm"
          role="radio"
          aria-checked={value === d}
          variant={value === d ? "secondary" : "ghost"}
          onClick={() => onChange(d)}
        >
          {value === d && <CheckIcon />}
          {d === "ask" ? "Ask" : d === "allow" ? "Allow" : "Deny"}
        </Button>
      ))}
    </div>
  );
}

export function McpServers() {
  const [view, setView] = useState<McpView | null>(null);
  const [paste, setPaste] = useState("");
  const [adding, setAdding] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [tools, setTools] = useState<Record<string, McpTool[]>>({});
  const [testing, setTesting] = useState<string | null>(null);
  const [testError, setTestError] = useState<Record<string, string>>({});

  useEffect(() => {
    mcpList().then(setView, (e) => setError(String(e)));
  }, []);

  const run = (p: Promise<McpView>) => {
    setError(null);
    return p.then(setView, (e) => setError(String(e)));
  };

  const add = () => {
    setAdding(true);
    void run(mcpImport(paste).then((v) => (setPaste(""), v))).finally(() => setAdding(false));
  };

  const test = (name: string) => {
    setTesting(name);
    setTestError(({ [name]: _, ...rest }) => rest);
    mcpTest(name)
      .then((t) => setTools((all) => ({ ...all, [name]: t })))
      .catch((e) => setTestError((all) => ({ ...all, [name]: String(e) })))
      .finally(() => setTesting(null));
  };

  return (
    <>
      <h1 className="text-2xl font-semibold tracking-tight">MCP servers</h1>
      <p className="text-sm text-muted-foreground">
        MCP servers give models tools: search, files, a stock-footage library and more. Add the servers you use;
        Takeforge starts one only when it is needed and stops it again. Every tool asks you first unless you allow it.
      </p>

      {view?.servers.map((s) => (
        <Frame key={s.name}>
          <Frame.Header>
            <Frame.Title>{s.name}</Frame.Title>
            <Frame.Action>
              <Button size="sm" variant="ghost" onClick={() => void run(mcpRemove(s.name))}>
                Remove
              </Button>
            </Frame.Action>
          </Frame.Header>
          <Frame.Panel>
            <Frame.Row>
              <Frame.Content className="whitespace-normal">
                <Frame.Title as="p">
                  {s.kind === "local" ? "On this computer" : "On the internet"}{" "}
                  {s.disabled && <Badge variant="secondary">Off</Badge>}
                </Frame.Title>
                <Frame.Description className={`${WRAP} font-mono text-xs`}>{s.target}</Frame.Description>
                {s.secrets.length > 0 && (
                  <Frame.Description className={WRAP}>
                    In the keychain: {s.secrets.join(", ")}
                  </Frame.Description>
                )}
              </Frame.Content>
              <Frame.Actions>
                <Button size="sm" variant="outline" loading={testing === s.name} disabled={testing !== null} onClick={() => test(s.name)}>
                  Test
                </Button>
              </Frame.Actions>
            </Frame.Row>
            <Frame.Row>
              <Frame.Content>
                <Frame.Title as="p">Every tool of this server</Frame.Title>
              </Frame.Content>
              <Frame.Actions>
                <DecisionPicker
                  label={`Rule for ${s.name}`}
                  value={s.decision}
                  onChange={(d) => void run(mcpSetPermission(s.name, null, d))}
                />
              </Frame.Actions>
            </Frame.Row>
            {testError[s.name] && (
              <Frame.Row>
                <Frame.Content className="whitespace-normal">
                  <ErrorText>{testError[s.name]}</ErrorText>
                </Frame.Content>
              </Frame.Row>
            )}
            {tools[s.name]?.length === 0 && (
              <Frame.Row>
                <Frame.Content>
                  <Frame.Description>It started, but offers no tools.</Frame.Description>
                </Frame.Content>
              </Frame.Row>
            )}
            {tools[s.name]?.map((t) => (
              <Frame.Row key={t.name}>
                <Frame.Content className="whitespace-normal">
                  <Frame.Title as="p" className="font-mono text-xs">
                    {t.name}
                  </Frame.Title>
                  {t.description && <Frame.Description className={WRAP}>{t.description}</Frame.Description>}
                </Frame.Content>
                <Frame.Actions>
                  <DecisionPicker
                    label={`Rule for ${t.name}`}
                    value={view.tools[`${s.name}__${t.name}`] ?? s.decision}
                    onChange={(d) => void run(mcpSetPermission(s.name, t.name, d))}
                  />
                </Frame.Actions>
              </Frame.Row>
            ))}
          </Frame.Panel>
        </Frame>
      ))}

      <Frame>
        <Frame.Header>
          <Frame.Title>Add servers</Frame.Title>
        </Frame.Header>
        <Frame.Panel>
          <Frame.Row>
            <Frame.Content className="space-y-2 whitespace-normal">
              <Frame.Description className={WRAP}>
                Paste the config from Claude Desktop, Cursor or the server's page (the part with "mcpServers"). Keys in
                "env" go to the keychain.
              </Frame.Description>
              <Textarea
                aria-label="MCP config"
                className="font-mono text-xs"
                minRows={4}
                maxRows={14}
                placeholder={EXAMPLE}
                value={paste}
                onChange={(e) => setPaste(e.target.value)}
              />
              <Button size="sm" onClick={add} loading={adding} disabled={adding || !paste.trim()}>
                Add
              </Button>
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
      </Frame>
    </>
  );
}
