/**
 * Dashboard (TF-00204): the tokens the videos (and pictures, TF-00206) of a channel and its libraries used, by step:
 * totals, a flow from the libraries (or, for a single library, its
 * videos) to the steps, the last 30 days, and a table of every video. The numbers are the core's
 * estimates, so the screen says "approximate". Read again only when the core says they changed.
 */
import { useEffect, useMemo, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { ClockIcon, CoinsIcon, FilmIcon, FlameIcon } from "lucide-react";
import { BarChart } from "@/components/panelui/bar-chart";
import { Button } from "@/components/panelui/button";
import { Frame } from "@/components/panelui/frame";
import { Kpi } from "@/components/panelui/kpi";
import { SankeyChart, type SankeyLink, type SankeyNode } from "@/components/panelui/sankey-chart";
import { Select } from "@/components/panelui/select";
import { Spinner } from "@/components/panelui/spinner";
import { Table } from "@/components/panelui/table";
import { ErrorText, ScreenHeader } from "@/components/ScreenHeader";
import { dateLocale, keepText, t } from "@/i18n";
import { pickLibrary, videosOf } from "@/lib/channel";
import { usageReport, type Channel, type DayPart, type JobSummary } from "@/lib/ipc";
import { lastDays, STEPS, useOf } from "@/lib/report";

const ALL = "all";
/** The first library of a channel, which has no id of its own. */
const FIRST = "first";
const DAYS = 30;
/** Videos listed before "Show all". */
const LISTED = 25;
/** Names per side of the flow; the smallest of the rest are drawn as one. */
const FLOW_MAX = 8;
const NAME_MAX = 26;

const exact = (n: number) => n.toLocaleString(dateLocale());
const short = (n: number) => n.toLocaleString(dateLocale(), { notation: "compact", maximumFractionDigits: 1 });
const percent = (part: number, whole: number) =>
  (whole > 0 ? part / whole : 0).toLocaleString(dateLocale(), { style: "percent", maximumFractionDigits: 0 });
const cut = (name: string) => (name.length > NAME_MAX ? `${name.slice(0, NAME_MAX - 1).trimEnd()}…` : name);
const dayName = (day: unknown) =>
  new Date(`${String(day)}T00:00`).toLocaleDateString(dateLocale(), { day: "numeric", month: "short" });

function time(ms: number): string {
  const minutes = Math.round(ms / 60_000);
  if (minutes < 1) return `${Math.round(ms / 1000)} s`;
  return minutes < 60 ? `${minutes} min` : `${Math.floor(minutes / 60)} h ${minutes % 60} min`;
}

/** A video, picture or GIF. */
type Item = Pick<JobSummary, "id" | "path" | "title" | "channel" | "library">;

interface Props {
  jobs: Item[];
  /** Why the videos cannot be listed; without the list the tokens belong to nobody. */
  problem: string | null;
  /** The list is still being read. */
  loading: boolean;
  /** Empty when they cannot be read: then all videos count as one library. */
  channels: Channel[];
  /** The open channel: the report starts with it. */
  channel: Channel | undefined;
  onOpenJob: (job: Item) => void;
}

/** A library with what is in it. */
interface Shelf {
  id: string;
  name: string;
  jobs: Item[];
}

export function Dashboard({ jobs, problem, loading, channels, channel, onOpenJob }: Props) {
  const [ledger, setLedger] = useState<DayPart[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [channelId, setChannelId] = useState<string | null>(null);
  const [libraryId, setLibraryId] = useState(ALL);
  const [all, setAll] = useState(false);

  useEffect(() => {
    let live = true;
    const read = () =>
      void usageReport().then(
        (parts) => {
          if (!live) return;
          setLedger(parts);
          setError(null);
        },
        (e) => live && setError(String(e)),
      );
    read();
    const stop = listen("usage-changed", read);
    return () => {
      live = false;
      void stop.then((off) => off(), () => undefined);
    };
  }, []);

  const picked = channelId === null ? channel : channels.find((c) => c.id === channelId);
  const report = useMemo(() => {
    const byJob = new Map<string, DayPart[]>();
    for (const part of ledger ?? []) byJob.set(part.job, [...(byJob.get(part.job) ?? []), part]);

    const shelves: Shelf[] =
      channels.length === 0
        ? [{ id: ALL, name: t("Library"), jobs }]
        : (picked ? [picked] : channels).flatMap((c) => {
            const own = videosOf(jobs, channels, c);
            return [null, ...c.libraries].map((l) => ({
              id: `${c.id}/${l?.id ?? FIRST}`,
              name: [...(picked ? [] : [c.name]), l?.name ?? t("Videos")].join(" · "),
              jobs: own.filter((j) => (pickLibrary(c, j.library)?.id ?? null) === (l?.id ?? null)),
            }));
          });
    // Put together from names that are the user's or translated already.
    keepText(...shelves.map((s) => s.name));
    const shown = picked && libraryId !== ALL ? shelves.filter((s) => s.id === `${picked.id}/${libraryId}`) : shelves;

    const videos = shown
      .flatMap((shelf) => shelf.jobs.map((job) => ({ job, shelf, use: useOf(byJob.get(job.id) ?? []) })))
      .sort((a, b) => b.use.tokens - a.use.tokens);
    const parts = shown.flatMap((s) => s.jobs.flatMap((j) => byJob.get(j.id) ?? []));
    const listed = new Set(jobs.map((j) => j.id));
    return {
      shown,
      videos: videos.filter((v) => v.use.calls > 0),
      count: videos.length,
      total: useOf(parts),
      days: lastDays(parts, DAYS),
      elsewhere: useOf((ledger ?? []).filter((p) => !listed.has(p.job))).tokens,
    };
  }, [ledger, jobs, channels, picked, libraryId]);

  const { shown, videos, total, days } = report;
  const used = STEPS.filter((s) => (total.steps[s.kind]?.tokens ?? 0) > 0);
  const stepTokens = (kind: string) => total.steps[kind]?.tokens ?? 0;
  const top = [...used].sort((a, b) => stepTokens(b.kind) - stepTokens(a.kind))[0];
  const dayTotals = days.map((row) => STEPS.reduce((sum, s) => sum + Number(row[s.kind]), 0));
  const names = Object.fromEntries(STEPS.map((s) => [s.kind, t(s.label)]));

  // One library alone would only say what the list of steps says: then the videos are the start.
  const byLibrary = new Set(videos.map((v) => v.shelf)).size > 1;

  const flow = useMemo(() => {
    const sources =
      byLibrary
        ? shown.map((s) => ({ id: s.id, name: s.name, use: useOfAll(videos.filter((v) => v.shelf === s)) }))
        : videos.map((v) => ({ id: v.job.id, name: v.job.title || v.job.id, use: v.use.steps }));
    const links: SankeyLink[] = sources.flatMap((s) =>
      STEPS.flatMap(({ kind }) => {
        const value = s.use[kind]?.tokens ?? 0;
        return value > 0 ? [{ source: `from:${s.id}`, target: `to:${kind}`, value }] : [];
      }),
    );
    const nodes: SankeyNode[] = [
      ...sources.map((s) => ({ id: `from:${s.id}`, label: cut(s.name), color: "var(--muted-foreground)" })),
      ...STEPS.map((s) => ({ id: `to:${s.kind}`, label: t(s.label), color: `var(--${s.color})` })),
    ].filter((n) => links.some((l) => l.source === n.id || l.target === n.id));
    return { nodes, links, names: new Map(nodes.map((n) => [n.id, n.label])) };
  }, [byLibrary, shown, videos]);

  const channelItems = [
    { value: ALL, label: "All channels" },
    ...channels.map((c) => ({ value: c.id, label: c.name })),
  ];
  const libraryItems = [
    { value: ALL, label: "All libraries" },
    { value: FIRST, label: "Videos" },
    ...(picked?.libraries ?? []).map((l) => ({ value: l.id, label: l.name })),
  ];

  return (
    <div className="min-h-0 flex-1 overflow-y-auto px-8 py-6">
      <section className="mx-auto flex max-w-6xl flex-col">
        <ScreenHeader
          title="Dashboard"
          subtitle="Where the tokens of your videos and pictures went, step by step. The numbers are approximate."
          action={
            channels.length > 0 && (
              <div className="flex flex-wrap gap-2">
                <Select
                  items={channelItems}
                  value={picked?.id ?? ALL}
                  onValueChange={(id) => {
                    setChannelId(id ?? ALL);
                    setLibraryId(ALL);
                  }}
                >
                  <Select.Trigger className="w-56" aria-label="Channel">
                    <Select.Value />
                  </Select.Trigger>
                  <Select.Content>
                    {channelItems.map((c) => (
                      <Select.Item key={c.value} value={c.value}>
                        {c.label}
                      </Select.Item>
                    ))}
                  </Select.Content>
                </Select>
                {picked && picked.libraries.length > 0 && (
                  <Select items={libraryItems} value={libraryId} onValueChange={(id) => setLibraryId(id ?? ALL)}>
                    <Select.Trigger className="w-56" aria-label="Library">
                      <Select.Value />
                    </Select.Trigger>
                    <Select.Content>
                      {libraryItems.map((l) => (
                        <Select.Item key={l.value} value={l.value}>
                          {l.label}
                        </Select.Item>
                      ))}
                    </Select.Content>
                  </Select>
                )}
              </div>
            )
          }
        />

        {(problem ?? error) && <ErrorText>{problem ?? error}</ErrorText>}
        {problem ? null : !ledger || loading ? (
          !error && <Spinner className="mx-auto my-16 size-5 text-muted-foreground" />
        ) : total.tokens === 0 ? (
          <p className="rounded-2xl border border-dashed p-6 text-muted-foreground">
            No tokens used here yet. They show as soon as an AI works on something here.
          </p>
        ) : (
          <div className="flex flex-col gap-5">
            <div className="grid gap-4 sm:grid-cols-2 xl:grid-cols-4">
              <Kpi surface>
                <Kpi.Header>
                  <Kpi.Icon>
                    <CoinsIcon />
                  </Kpi.Icon>
                  <Kpi.Title>Tokens used</Kpi.Title>
                </Kpi.Header>
                <Kpi.Content>
                  <Kpi.Value title={exact(total.tokens)}>{short(total.tokens)}</Kpi.Value>
                </Kpi.Content>
                <Kpi.Footer>{`Calls to an AI: ${exact(total.calls)}`}</Kpi.Footer>
              </Kpi>
              <Kpi surface>
                <Kpi.Header>
                  <Kpi.Icon>
                    <FilmIcon />
                  </Kpi.Icon>
                  <Kpi.Title>Average per item</Kpi.Title>
                </Kpi.Header>
                <Kpi.Content>
                  <Kpi.Value>{short(Math.round(total.tokens / videos.length))}</Kpi.Value>
                </Kpi.Content>
                <Kpi.Footer>{`${videos.length} of ${report.count} items used tokens`}</Kpi.Footer>
              </Kpi>
              {top && (
                <Kpi surface>
                  <Kpi.Header>
                    <Kpi.Icon>
                      <FlameIcon />
                    </Kpi.Icon>
                    <Kpi.Title>Most used step</Kpi.Title>
                  </Kpi.Header>
                  <Kpi.Content>
                    <Kpi.Value>{top.label}</Kpi.Value>
                  </Kpi.Content>
                  <Kpi.Footer>{`${percent(stepTokens(top.kind), total.tokens)} of all tokens`}</Kpi.Footer>
                </Kpi>
              )}
              <Kpi surface>
                <Kpi.Header>
                  <Kpi.Icon>
                    <ClockIcon />
                  </Kpi.Icon>
                  <Kpi.Title>Time the AI worked</Kpi.Title>
                </Kpi.Header>
                <Kpi.Content>
                  <Kpi.Value>{total.ms > 0 ? time(total.ms) : "–"}</Kpi.Value>
                </Kpi.Content>
                <Kpi.Footer>Measured from version 0.1.10 on</Kpi.Footer>
              </Kpi>
            </div>

            <Frame variant="band">
              <Frame.Header>
                <Frame.Title>{byLibrary ? "From the libraries to the steps" : "From the items to the steps"}</Frame.Title>
                <Frame.Action>All time</Frame.Action>
              </Frame.Header>
              <Frame.Panel className="p-5">
                <SankeyChart
                  nodes={flow.nodes}
                  links={flow.links}
                  height={Math.min(420, Math.max(220, flow.nodes.length * 34))}
                  collapse={{ maxPerColumn: FLOW_MAX, label: t("Others") }}
                  label={t("Tokens by step")}
                  labelForLink={(link) => `${flow.names.get(link.source)} → ${flow.names.get(link.target)}, ${exact(link.value)}`}
                >
                  <SankeyChart.Links gradient />
                  <SankeyChart.Nodes />
                  <SankeyChart.Labels showValue formatValue={short} />
                  <SankeyChart.Tooltip formatValue={exact} />
                </SankeyChart>
              </Frame.Panel>
            </Frame>

            <div className="grid gap-5 lg:grid-cols-[3fr_2fr]">
              <Frame variant="band">
                <Frame.Header>
                  <Frame.Title>Tokens per day</Frame.Title>
                  <Frame.Action>Last 30 days</Frame.Action>
                </Frame.Header>
                <Frame.Panel className="flex-1 justify-center p-5">
                  {dayTotals.some((n) => n > 0) ? (
                    <BarChart data={days} xDataKey="day" stacked stackGap={2} aspectRatio={1.5} label={t("Tokens per day")} labelForDatum={(row) =>
                      [dayName(row.day), ...used.filter((s) => Number(row[s.kind]) > 0).map((s) => `${names[s.kind]}: ${exact(Number(row[s.kind]))}`)].join(", ")
                    }>
                      <BarChart.Grid />
                      {used.map((s) => (
                        <BarChart.Bar key={s.kind} dataKey={s.kind} color={s.color} />
                      ))}
                      <BarChart.YAxis format={short} />
                      <BarChart.XAxis ticks={6} format={(row) => dayName(row.day)} />
                      <BarChart.Tooltip labels={names} formatValue={exact} formatX={(row) => dayName(row.day)} />
                    </BarChart>
                  ) : (
                    <p className="text-sm text-muted-foreground">No tokens used in the last 30 days.</p>
                  )}
                </Frame.Panel>
              </Frame>

              <Frame>
                <Frame.Header>
                  <Frame.Title>Tokens by step</Frame.Title>
                  <Frame.Action>All time</Frame.Action>
                </Frame.Header>
                <Frame.Panel>
                  {used.map((s) => {
                    const sum = total.steps[s.kind]!;
                    return (
                      <Frame.Row key={s.kind}>
                        <Frame.Media>
                          <Swatch color={s.color} />
                        </Frame.Media>
                        <Frame.Content>
                          <Frame.Title as="p">{s.label}</Frame.Title>
                          <Frame.Description>
                            {sum.ms > 0 ? `${exact(sum.calls)} calls · ${time(sum.ms)}` : `${exact(sum.calls)} calls`}
                          </Frame.Description>
                        </Frame.Content>
                        <Frame.Actions className="flex-col items-end gap-0 text-sm tabular-nums">
                          <span>{exact(sum.tokens)}</span>
                          <span className="text-xs text-muted-foreground">{percent(sum.tokens, total.tokens)}</span>
                        </Frame.Actions>
                      </Frame.Row>
                    );
                  })}
                </Frame.Panel>
              </Frame>
            </div>

            <Frame variant="band">
              <Frame.Header>
                <Frame.Title>Tokens per item</Frame.Title>
                <Frame.Action>Most tokens first</Frame.Action>
              </Frame.Header>
              <Frame.Panel>
                <Table framed density="compact">
                  <Table.Header>
                    <Table.Row>
                      <Table.Head>Name</Table.Head>
                      <Table.Head align="end">Total</Table.Head>
                      {used.map((s) => (
                        <Table.Head key={s.kind} align="end">
                          {s.label}
                        </Table.Head>
                      ))}
                    </Table.Row>
                  </Table.Header>
                  <Table.Body>
                    {videos.slice(0, all ? undefined : LISTED).map(({ job, shelf, use }) => (
                      <Table.Row key={job.id}>
                        <Table.Cell className="max-w-72">
                          <button
                            type="button"
                            className="block max-w-full truncate rounded-sm text-left font-medium outline-none hover:underline focus-visible:ring-2 focus-visible:ring-ring"
                            onClick={() => onOpenJob(job)}
                          >
                            {job.title || job.id}
                          </button>
                          {shown.length > 1 && <span className="block truncate text-xs text-muted-foreground">{shelf.name}</span>}
                        </Table.Cell>
                        <Table.Cell align="end" className="font-medium">
                          {exact(use.tokens)}
                        </Table.Cell>
                        {used.map((s) => {
                          const tokens = use.steps[s.kind]?.tokens ?? 0;
                          // The more of its video a step used, the stronger its colour behind the number.
                          const share = use.tokens > 0 ? Math.round((tokens / use.tokens) * 45) : 0;
                          return (
                            <Table.Cell
                              key={s.kind}
                              align="end"
                              className={tokens > 0 ? undefined : "text-muted-foreground"}
                              style={{ backgroundColor: `color-mix(in oklab, var(--${s.color}) ${share}%, transparent)` }}
                            >
                              {tokens > 0 ? exact(tokens) : "–"}
                            </Table.Cell>
                          );
                        })}
                      </Table.Row>
                    ))}
                  </Table.Body>
                </Table>
                {videos.length > LISTED && (
                  <Button variant="ghost" className="m-2 self-center" onClick={() => setAll(!all)}>
                    {all ? "Show fewer" : `Show all ${videos.length}`}
                  </Button>
                )}
              </Frame.Panel>
            </Frame>
          </div>
        )}
        {ledger && !problem && !loading && (
          <div className="mt-5 flex flex-col gap-1 text-xs text-muted-foreground">
            <p>
              Claude, Codex and Antigravity do not tell their counts, so they are estimated from the length of the text. Chat,
              drawings, ideas and text fixes count from version 0.1.10 on. Voice and Video are made on this computer and use no
              tokens.
            </p>
            {!picked && report.elsewhere > 0 && (
              <p>{`Another ${exact(report.elsewhere)} tokens went to videos and pictures that are not in the list and to work that led to none.`}</p>
            )}
          </div>
        )}
      </section>
    </div>
  );
}

/** The steps of several videos together. */
const useOfAll = (videos: { use: ReturnType<typeof useOf> }[]) =>
  useOf(
    videos.flatMap((v) => Object.entries(v.use.steps).map(([kind, sum]) => ({ job: "", day: "", kind, ...sum }))),
  ).steps;

const Swatch = ({ color }: { color: string }) => (
  <span aria-hidden="true" className="block size-2.5 rounded-sm" style={{ backgroundColor: `var(--${color})` }} />
);
