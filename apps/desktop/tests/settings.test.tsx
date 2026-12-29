import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { expect, test } from "vitest";
import { Settings } from "@/screens/Settings";
import { core } from "./setup";

/** The headings of the settings on screen. */
const shown = () =>
  [...document.querySelectorAll<HTMLElement>("[data-slot=frame]")]
    .filter((f) => !f.closest("[hidden]"))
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
  await waitFor(() => expect(screen.queryByRole("heading", { name: "Video engine" })).toBeNull());
  expect(screen.getByLabelText<HTMLInputElement>("Template name").value).toBe("ideas");
});
