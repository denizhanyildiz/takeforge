import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { expect, test } from "vitest";
import { Dashboard } from "@/screens/Dashboard";
import type { Channel, DayPart, JobSummary } from "@/lib/ipc";
import { lastDays, useOf } from "@/lib/report";
import { core } from "./setup";

const job = (id: string, title: string, channel: string | null, library: string | null): JobSummary => ({
  id,
  path: `/v/output/${id}`,
  title,
  step: "done",
  clipsDone: 0,
  clipsTotal: 0,
  thumbnail: null,
  video: null,
  published: false,
  channel,
  library,
});
const channel = (id: string, name: string, libraries: Channel["libraries"]): Channel => ({
  id, name, purpose: "p", audience: "", style: "", language: "en", libraries,
});
const part = (job: string, kind: string, tokens: number, day = "2026-12-30"): DayPart => ({ job, day, kind, tokens, calls: 1, ms: 0 });

const channels = [channel("c1", "Kitchen", [{ id: "l1", name: "Tips" }]), channel("c2", "Science", [])];
const jobs = [job("a", "Peel garlic", "c1", null), job("b", "Froth milk", "c1", "l1"), job("c", "Boil an egg", "c2", null)];
const ledger = [
  part("a", "writing", 1000), part("a", "drawing", 3000), part("a", "writing", 500, "2026-12-29"),
  part("b", "writing", 700), part("c", "chat", 90), part("gone", "writing", 11), part("", "ideas", 5),
];

const row = (title: string) => within(screen.getByRole("button", { name: title }).closest("tr")!).getAllByRole("cell").map((c) => c.textContent);
const pick = async (list: string, option: string) => {
  fireEvent.click(screen.getByLabelText(list));
  const item = await screen.findByRole("option", { name: option });
  fireEvent.pointerDown(item);
  fireEvent.mouseMove(item);
  fireEvent.click(item);
};

test("each video of the channel shows its tokens per step, and one can be opened", async () => {
  core({ usage_report: ledger });
  const opened: string[] = [];
  render(<Dashboard jobs={jobs} problem={null} loading={false} channels={channels} channel={channels[0]} onOpenJob={(j) => opened.push(j.id)} />);
  await screen.findByText("Tokens per item");
  // Video and library, Total, Scenario, Clips.
  expect(row("Peel garlic")).toEqual(["Peel garlicVideos", "4,500", "1,500", "3,000"]);
  expect(row("Froth milk")).toEqual(["Froth milkTips", "700", "700", "–"]);
  expect(screen.queryByRole("button", { name: "Boil an egg" })).toBeNull();
  expect(screen.getByText("2 of 2 items used tokens")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Peel garlic" }));
  expect(opened).toEqual(["a"]);
});

test("the report follows the chosen library and channel", async () => {
  core({ usage_report: ledger });
  render(<Dashboard jobs={jobs} problem={null} loading={false} channels={channels} channel={channels[0]} onOpenJob={() => {}} />);
  await screen.findByText("Tokens per item");
  await pick("Library", "Tips");
  await waitFor(() => expect(screen.queryByRole("button", { name: "Peel garlic" })).toBeNull());
  expect(row("Froth milk")).toEqual(["Froth milk", "700", "700"]);
  await pick("Channel", "All channels");
  await screen.findByRole("button", { name: "Boil an egg" });
  expect(screen.getByText("Kitchen · Tips", { selector: "td span" })).toBeTruthy();
  expect(screen.getByText("Another 16 tokens went to videos and pictures that are not in the list and to work that led to none.")).toBeTruthy();
});

test("without any use the report says so", async () => {
  core({ usage_report: [] });
  render(<Dashboard jobs={jobs} problem={null} loading={false} channels={channels} channel={channels[0]} onOpenJob={() => {}} />);
  expect(await screen.findByText(/No tokens used here yet/)).toBeTruthy();
});

test("the days run up to today, also over the end of a year", () => {
  const rows = lastDays([part("a", "chat", 4, "2026-12-31"), part("a", "chat", 9, "2026-11-01")], 3, new Date(2027, 0, 1));
  expect(rows.map((r) => [r.day, r.chat])).toEqual([["2026-12-30", 0], ["2026-12-31", 4], ["2027-01-01", 0]]);
});

test("without the list of videos the report says why, and blames no deleted videos", async () => {
  core({ usage_report: ledger });
  const hint = "Choose your pipeline folder in Settings.";
  render(<Dashboard jobs={[]} problem={hint} loading={false} channels={[]} channel={undefined} onOpenJob={() => {}} />);
  expect(await screen.findByText(hint)).toBeTruthy();
  expect(screen.queryByText(/not in the list/)).toBeNull();
  expect(screen.queryByText(/No tokens used here yet/)).toBeNull();
});

test("work of an unknown kind counts as Other, so the steps add up", () => {
  const use = useOf([part("a", "writing", 10), part("a", "mystery", 5)]);
  expect([use.tokens, use.steps.writing?.tokens, use.steps.other?.tokens]).toEqual([15, 10, 5]);
  expect(lastDays([part("a", "mystery", 5)], 1, new Date(2026, 11, 30))[0]?.other).toBe(5);
});
