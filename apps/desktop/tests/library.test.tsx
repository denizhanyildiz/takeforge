import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { expect, test } from "vitest";
import App from "@/App";
import type { JobStep, JobSummary } from "@/lib/ipc";
import { called, core } from "./setup";

const job = (id: string, title: string, step: JobStep): JobSummary => ({
  id,
  path: `/v/output/${id}`,
  title,
  step,
  clipsDone: 0,
  clipsTotal: 4,
  thumbnail: null,
  video: step === "done" ? `/v/output/${id}/video.mp4` : null,
  published: false,
});

const app = (jobs: JobSummary[], more = {}) =>
  core({
    app_info: { version: "0.0.0" },
    get_pipeline_settings: { shortsRoot: "/v", python: "/v/python" },
    list_jobs: { jobs, hint: null, denied: false },
    ...more,
  });

const cards = () => screen.getAllByRole("listitem").filter((li) => li.className.includes("content-visibility"));

test("the library shows every video and finds one by its title", async () => {
  app([job("20261229-1000_a", "Peel garlic", "clips"), job("20261228-1000_b", "Froth milk", "done")]);
  render(<App />);
  await screen.findByLabelText("Search titles");
  expect(cards()).toHaveLength(2);
  fireEvent.change(screen.getByLabelText("Search titles"), { target: { value: "milk" } });
  await waitFor(() => expect(cards()).toHaveLength(1));
  expect(within(cards()[0]!).getByText("Froth milk")).toBeTruthy();
});

test("without videos the library says how to start", async () => {
  app([]);
  render(<App />);
  expect(await screen.findByText(/No videos yet/)).toBeTruthy();
});

test("a damaged video asks before it is repaired, then the list is read again", async () => {
  const calls = app([job("20261229-1000_a", "Peel garlic", "damaged")], { repair_scenario: true });
  render(<App />);
  await screen.findByLabelText("Search titles");
  fireEvent.click(within(cards()[0]!).getByText("Peel garlic"));
  fireEvent.click(await screen.findByRole("button", { name: "Repair video" }));
  await waitFor(() => expect(called(calls, "repair_scenario")).toEqual([{ job: "/v/output/20261229-1000_a" }]));
  // Shown, and said once more for a screen reader.
  expect(await screen.findAllByText("Video repaired")).not.toHaveLength(0);
  expect(called(calls, "list_jobs").length).toBeGreaterThan(1);
});

test("a repair that failed says why and keeps the question open", async () => {
  app([job("20261229-1000_a", "Peel garlic", "damaged")], {
    repair_scenario: () => {
      throw "Could not keep the damaged file: disk full";
    },
  });
  render(<App />);
  await screen.findByLabelText("Search titles");
  fireEvent.click(within(cards()[0]!).getByText("Peel garlic"));
  fireEvent.click(await screen.findByRole("button", { name: "Repair video" }));
  expect(await screen.findByText(/disk full/)).toBeTruthy();
  expect(screen.getByText("Repair this video?")).toBeTruthy();
});
