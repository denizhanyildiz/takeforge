import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import App from "@/App";
import type { Channel, LibraryName, Picture } from "@/lib/ipc";
import { jobDate } from "@/lib/jobs";
import { videoFileName } from "@/lib/saveCopy";
import { called, core } from "./setup";

// The simulated window has no canvas.
vi.mock("@/lib/drawScene", async (real) => ({
  ...(await real<typeof import("@/lib/drawScene")>()),
  readDrawing: (reply: string) => reply,
  paintStill: async () => new Blob(["png"]),
}));

const channel = (libraries: LibraryName[]): Channel => ({
  id: "c1",
  name: "Kitchen",
  purpose: "teaches cooking",
  audience: "",
  style: "",
  language: "en",
  libraries,
});
const cards: LibraryName = { id: "p", name: "Cards", kind: "picture" };
const picture = (more: Partial<Picture> = {}): Picture => ({
  id: "20261231-020000_a-cat",
  path: "/v/pictures/20261231-020000_a-cat",
  idea: "A cat on a roof",
  kind: "picture",
  shape: "portrait",
  seconds: 3,
  channel: "c1",
  library: "p",
  versions: [],
  ...more,
});
const app = (libraries: LibraryName[], pictures: Picture[], more = {}) =>
  core({
    app_info: { version: "0.0.0" },
    get_pipeline_settings: { shortsRoot: "/v", python: "/v/python" },
    list_jobs: { jobs: [], hint: null, denied: false },
    channels: [channel(libraries)],
    pictures,
    models_get: {
      options: [
        { provider: "anthropic", model: "opus", label: "Claude by key", available: true, note: null },
        { provider: "cli:claude", model: "opus", label: "Opus on your plan", available: true, note: null },
      ],
    },
    claude_scene_working: null,
    ...more,
  });

test("a new library can be for GIFs", async () => {
  const calls = app([], [], {
    channel_save: ({ channel: c }: Record<string, unknown>) => ({
      ...(c as Channel),
      libraries: [{ ...(c as Channel).libraries[0]!, id: "g" }],
    }),
  });
  render(<App />);
  fireEvent.click(await screen.findByText("New library"));
  fireEvent.change(await screen.findByLabelText(/Library name/), { target: { value: "Loops" } });
  fireEvent.click(screen.getByRole("radio", { name: "GIFs" }));
  fireEvent.click(screen.getByRole("button", { name: "Save library" }));
  await waitFor(() =>
    expect((called(calls, "channel_save")[0]?.channel as Channel).libraries).toEqual([{ id: "", name: "Loops", kind: "gif" }]),
  );
});

test("a picture goes from its idea to the drawing, with a CLI of the user's", async () => {
  const calls = app([cards], [], {
    picture_idea: picture(),
    picture_draw: () => {
      throw "Sign in to Claude first.";
    },
  });
  render(<App />);
  fireEvent.click(await screen.findByText("Cards"));
  fireEvent.click(await screen.findByRole("button", { name: "New picture" }));
  fireEvent.change(await screen.findByLabelText(/What should the picture show/), { target: { value: "A cat on a roof" } });
  fireEvent.click(screen.getByRole("radio", { name: "Square" }));
  fireEvent.click(screen.getByRole("button", { name: "Next: drawing" }));
  await waitFor(() =>
    expect(called(calls, "picture_idea")).toEqual([
      { wish: { path: null, idea: "A cat on a roof", shape: "square", seconds: 3, channel: "c1", library: "p" } },
    ]),
  );
  const draw = await screen.findByRole("button", { name: "Draw the picture" });
  await waitFor(() => expect(draw).toHaveProperty("disabled", false));
  fireEvent.click(draw);
  expect(await screen.findByText("Sign in to Claude first.")).toBeTruthy();
  expect(called(calls, "picture_draw")).toEqual([{ path: picture().path, cli: "claude", model: "opus", change: "" }]);
});

test("a finished picture shows the chosen version, and another can be chosen", async () => {
  const files = ["v001.png", "v002.png"].map((f) => `${picture().path}/${f}`);
  const done = picture({ versions: files, chosen: "v001.png" });
  const calls = app([cards], [done], { picture_choose: { ...done, chosen: "v002.png" } });
  render(<App />);
  fireEvent.click(await screen.findByText("Cards"));
  fireEvent.click(await screen.findByRole("button", { name: /^A cat on a roof/ }));
  expect((await screen.findByAltText("A cat on a roof")).getAttribute("src")).toContain("v001.png");
  fireEvent.click(screen.getByRole("button", { name: "Change it" }));
  fireEvent.click(await screen.findByRole("radio", { name: "Version 2" }));
  await waitFor(() => expect(screen.getByAltText("A cat on a roof").getAttribute("src")).toContain("v002.png"));
  expect(called(calls, "picture_choose")).toEqual([{ path: done.path, version: "v002.png" }]);
});

test("a copy is named after the idea", () => {
  expect(videoFileName('Tea: "Good morning"', "png", "picture")).toBe("Tea Good morning.png");
  expect(videoFileName("???", "gif", "picture")).toBe("picture.gif");
});

test("the date is read from the folder of a video and of a picture", () => {
  expect(jobDate("20261231-020059_a-cat")).toBe(jobDate("20261231-0200_a-cat"));
  expect(jobDate("20261231-0200_a-cat")).not.toBe("");
});

test("a drawing that ends while the next idea is typed does not take that idea", async () => {
  let answer = (_: string) => {};
  const calls = app([cards], [picture()], {
    picture_draw: () => new Promise<string>((done) => (answer = done)),
    picture_keep: picture({ versions: [`${picture().path}/v001.png`] }),
    picture_idea: ({ wish }: Record<string, unknown>) => picture({ path: "/v/pictures/new", ...(wish as Partial<Picture>) }),
  });
  render(<App />);
  fireEvent.click(await screen.findByText("Cards"));
  fireEvent.click(await screen.findByRole("button", { name: /^Idea ?A cat on a roof/ }));
  const draw = await screen.findByRole("button", { name: "Draw the picture" });
  await waitFor(() => expect(draw).toHaveProperty("disabled", false));
  fireEvent.click(draw);
  fireEvent.click(screen.getAllByText("Cards")[0]!);
  fireEvent.click(await screen.findByRole("button", { name: "New picture" }));
  fireEvent.change(await screen.findByLabelText(/What should the picture show/), { target: { value: "A red bicycle" } });
  answer("<svg/>");
  await waitFor(() => expect(called(calls, "picture_keep")).toHaveLength(1));
  await waitFor(() => expect(called(calls, "claude_scene_working")).toHaveLength(2));
  fireEvent.click(screen.getByRole("button", { name: "Next: drawing" }));
  await waitFor(() => expect(called(calls, "picture_idea")).toHaveLength(1));
  expect(called(calls, "picture_idea")[0]).toMatchObject({ wish: { path: null, idea: "A red bicycle" } });
});
