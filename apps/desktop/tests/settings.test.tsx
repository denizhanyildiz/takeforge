import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { expect, test } from "vitest";
import { Settings } from "@/screens/Settings";
import { core } from "./setup";

/** The headings of the settings on screen. */
const shown = () =>
  [...document.querySelectorAll<HTMLElement>("[data-slot=frame]")]
    .filter((f) => !f.closest("[hidden], .hidden"))
    .map((f) => f.querySelector("[data-slot=frame-title]")?.textContent);

const search = (value: string) => fireEvent.change(screen.getByLabelText("Search settings"), { target: { value } });

test("a search shows the matching settings of every page, and clearing it the page again", async () => {
  core({ app_info: { version: "1.2.3" }, get_pipeline_settings: { shortsRoot: null, python: null } });
  render(<Settings onPathsChanged={() => {}} />);
  await screen.findByRole("heading", { name: "Video engine" });
  const before = shown();
  search("NEWER versión");
  await waitFor(() => expect(shown()).toEqual(["Takeforge 1.2.3"]));
  search("template");
  await waitFor(() => expect(shown()).toContain("Prompt templates"));
  expect(shown()).not.toContain("Takeforge 1.2.3");
  search("qqqq");
  expect(await screen.findByText("No setting matches.")).toBeTruthy();
  search("");
  await waitFor(() => expect(shown()).toEqual(before));
});

test("the page used while searching stays open with what was typed there", async () => {
  core({ app_info: { version: "1.2.3" }, get_pipeline_settings: { shortsRoot: null, python: null } });
  render(<Settings onPathsChanged={() => {}} />);
  search("template");
  const name = await screen.findByLabelText<HTMLInputElement>("Template name");
  name.focus();
  fireEvent.change(name, { target: { value: "ideas" } });
  search("");
  await waitFor(() => expect(shown()).not.toContain("Status"));
  expect(shown()).toContain("Prompt templates");
  expect(screen.getByLabelText<HTMLInputElement>("Template name").value).toBe("ideas");
});

test("changes on two pages made while searching both stay", async () => {
  core({ app_info: { version: "1.2.3" }, get_pipeline_settings: { shortsRoot: null, python: null }, update_check: null });
  render(<Settings onPathsChanged={() => {}} />);
  search("e");
  fireEvent.change(await screen.findByLabelText("Template name"), { target: { value: "ideas" } });
  // A click that moves no focus, as in WebKit.
  fireEvent.click(await screen.findByRole("button", { name: "Check for updates" }));
  await screen.findByText("You have the newest version.");
  search("");
  await waitFor(() => expect(shown().length).toBeGreaterThan(0));
  expect(screen.getByText("You have the newest version.").closest(".hidden")).toBeNull();
  search("template");
  expect(screen.getByLabelText<HTMLInputElement>("Template name").value).toBe("ideas");
});

test("the media tools are not called missing before they were looked for", async () => {
  let found = (_: unknown) => {};
  core({
    app_info: { version: "1.2.3" },
    get_pipeline_settings: { shortsRoot: "/v", python: "/own/python" },
    media_env_status: () => new Promise((done) => (found = done)),
  });
  render(<Settings onPathsChanged={() => {}} />);
  expect(await screen.findByText("Media tools")).toBeTruthy();
  expect(screen.queryByText("Not installed")).toBeNull();
  found({ python: "/own/python", base: null, canDownload: true, supported: true });
  expect(await screen.findByText("Takeforge's own media tools are in use")).toBeTruthy();
});
