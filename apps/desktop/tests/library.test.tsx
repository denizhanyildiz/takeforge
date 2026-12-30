import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { expect, test } from "vitest";
import App from "@/App";
import type { Channel, JobStep, JobSummary } from "@/lib/ipc";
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
  channel: null,
  library: null,
});

const channel = (id: string, name: string): Channel => ({
  id,
  name,
  purpose: "teaches cooking",
  audience: "",
  style: "",
  language: "en",
  libraries: [],
});

const app = (jobs: JobSummary[], more = {}) =>
  core({
    app_info: { version: "0.0.0" },
    get_pipeline_settings: { shortsRoot: "/v", python: "/v/python" },
    list_jobs: { jobs, hint: null, denied: false },
    channels: [channel("c1", "Kitchen")],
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

test("a title is found without its accents", async () => {
  app([job("20261229-1000_a", "Televizyon Nasıl Üretilir?", "done"), job("20261228-1000_b", "Froth milk", "done")]);
  render(<App />);
  fireEvent.change(await screen.findByLabelText("Search titles"), { target: { value: "nasil uretilir" } });
  await waitFor(() => expect(cards()).toHaveLength(1));
  expect(within(cards()[0]!).getByText("Televizyon Nasıl Üretilir?")).toBeTruthy();
});

test("the menu of a card shows, moves and deletes its video", async () => {
  const calls = app([job("20261229-1000_a", "Peel garlic", "done")], {
    channels: [{ ...channel("c1", "Kitchen"), libraries: [{ id: "l1", name: "Breakfast" }] }],
    job_library: null,
    job_delete_info: { bytes: 2e6, topicLogged: true },
    delete_job: null,
  });
  render(<App />);
  const choose = async (item: string) => {
    fireEvent.click(await screen.findByLabelText("Options for Peel garlic"));
    fireEvent.click(await screen.findByText(item));
  };
  await choose("Move to Breakfast");
  await waitFor(() => expect(called(calls, "job_library")).toEqual([{ job: "/v/output/20261229-1000_a", library: "l1" }]));
  await choose("Delete…");
  fireEvent.click(await screen.findByRole("button", { name: "Delete video" }));
  await waitFor(() => expect(called(calls, "delete_job")).toEqual([{ job: "/v/output/20261229-1000_a", forgetTopic: true }]));
});

test("channels that cannot be read never hide the videos", async () => {
  let damaged = true;
  const calls = app([job("20261229-1000_a", "Peel garlic", "clips")], {
    channels: () => {
      if (damaged) throw "Your channels cannot be read, their file is damaged: x";
      return [];
    },
    channels_repair: () => {
      damaged = false;
    },
  });
  render(<App />);
  const again = await screen.findByRole("button", { name: "Repair the channels" });
  expect(cards()).toHaveLength(1);
  fireEvent.click(again);
  await waitFor(() => expect(screen.queryByRole("button", { name: "Repair the channels" })).toBeNull());
  expect(called(calls, "channels_repair")).toHaveLength(1);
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

test("each channel shows its own videos, the first one also those from before", async () => {
  const jobs = [
    job("20261229-1000_a", "Peel garlic", "clips"),
    { ...job("20261228-1000_b", "Why garlic smells", "done"), channel: "c2" },
  ];
  localStorage.setItem("takeforge.channel", "c2");
  app(jobs, { channels: [channel("c1", "Kitchen"), channel("c2", "Science")] });
  const { unmount } = render(<App />);
  await screen.findByLabelText("Search titles");
  expect(cards()).toHaveLength(1);
  expect(within(cards()[0]!).getByText("Why garlic smells")).toBeTruthy();
  unmount();
  localStorage.setItem("takeforge.channel", "gone");
  render(<App />);
  await screen.findByLabelText("Search titles");
  expect(within(cards()[0]!).getByText("Peel garlic")).toBeTruthy();
});

test("without a channel it is asked for first, and then the library opens", async () => {
  let saved: Channel[] = [];
  const calls = app([job("20261229-1000_a", "Peel garlic", "clips")], {
    channels: () => saved,
    looks: { looks: [["own", "Own"]], chosen: "own", languages: [["en", "English"]], language: "en" },
    channel_save: ({ channel }: { channel: Channel }) => {
      saved = [{ ...channel, id: "c1" }];
      return saved[0];
    },
  });
  render(<App />);
  await screen.findByText("Introduce your channel");
  const save = screen.getByRole<HTMLButtonElement>("button", { name: "Save channel" });
  expect(save.disabled).toBe(true);
  fireEvent.change(screen.getByPlaceholderText(/Kitchen Basics/), { target: { value: "Kitchen" } });
  fireEvent.change(screen.getByPlaceholderText(/Teaches simple cooking/), { target: { value: "teaches cooking" } });
  fireEvent.submit(save.form!);
  await screen.findByLabelText("Search titles");
  expect(cards()).toHaveLength(1);
  expect(called(calls, "channel_save")).toEqual([
    { channel: { id: "", name: "Kitchen", purpose: "teaches cooking", audience: "", style: "", language: "en", libraries: [] } },
  ]);
});

test("the library says what the channel is for, and it can be changed there", async () => {
  let kept = [channel("c1", "Kitchen")];
  const calls = app([], {
    channels: () => kept,
    looks: { looks: [["own", "Own"]], chosen: "own", languages: [["en", "English"]], language: "en" },
    channel_save: ({ channel }: { channel: Channel }) => (kept = [channel])[0],
  });
  render(<App />);
  expect(await screen.findByText("teaches cooking")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Edit channel" }));
  fireEvent.change(await screen.findByDisplayValue("teaches cooking"), { target: { value: "explains food science" } });
  fireEvent.submit(screen.getByRole<HTMLButtonElement>("button", { name: "Save channel" }).form!);
  expect(await screen.findByText("explains food science")).toBeTruthy();
  expect(called(calls, "channel_save")).toEqual([{ channel: { ...channel("c1", "Kitchen"), purpose: "explains food science" } }]);
});

test("the rail lists the channels with their libraries, and a library shows its own videos", async () => {
  const kitchen = { ...channel("c1", "Kitchen"), libraries: [{ id: "l1", name: "Breakfast" }] };
  const jobs = [
    job("20261229-1000_a", "Peel garlic", "clips"),
    { ...job("20261228-1000_b", "Boil an egg", "done"), library: "l1" },
    { ...job("20261227-1000_c", "Why milk foams", "done"), channel: "c2" },
  ];
  app(jobs, { channels: [kitchen, channel("c2", "Science")] });
  render(<App />);
  const rail = within(await screen.findByRole("navigation", { name: "Main" }));
  await screen.findByLabelText("Search titles");
  expect(within(cards()[0]!).getByText("Peel garlic")).toBeTruthy();
  expect(cards()).toHaveLength(1);
  fireEvent.click(await rail.findByRole("button", { name: "Breakfast" }));
  await waitFor(() => expect(within(cards()[0]!).getByText("Boil an egg")).toBeTruthy());
  expect(screen.getByRole("heading", { name: "Breakfast" })).toBeTruthy();
  fireEvent.click(rail.getByRole("button", { name: "Science" }));
  await waitFor(() => expect(within(cards()[0]!).getByText("Why milk foams")).toBeTruthy());
});

test("a new library is saved with its channel and opens", async () => {
  let kept = [channel("c1", "Kitchen")];
  const calls = app([job("20261229-1000_a", "Peel garlic", "clips")], {
    channels: () => kept,
    channel_save: ({ channel }: { channel: Channel }) =>
      (kept = [{ ...channel, libraries: channel.libraries.map((l) => ({ ...l, id: "l1" })) }])[0],
  });
  render(<App />);
  fireEvent.click(await screen.findByRole("button", { name: "New library" }));
  fireEvent.change(await screen.findByPlaceholderText(/Breakfast series/), { target: { value: "Soups" } });
  fireEvent.submit(screen.getByRole<HTMLButtonElement>("button", { name: "Save library" }).form!);
  expect(await screen.findByRole("heading", { name: "Soups" })).toBeTruthy();
  expect(called(calls, "channel_save")).toEqual([
    { channel: { ...channel("c1", "Kitchen"), libraries: [{ id: "", name: "Soups" }] } },
  ]);
});
