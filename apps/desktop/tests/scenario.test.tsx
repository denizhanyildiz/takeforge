import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { expect, test } from "vitest";
import { Scenario } from "@/screens/Scenario";
import { called, core } from "./setup";

const SCENARIO = { title: "How to peel garlic", scenes: [{ narration: "Crush it first." }], verified_steps: { steps: [] } };
const written = { job: "/v/a", scenario: SCENARIO, slop: [], realism: [], topic_warning: null, tokens: 1200, edits: [] };

const show = (answers = {}) => {
  const calls = core({
    saved_scenario: { scenario: null, slop: [], realism: [], edits: [] },
    scenario_prompt: { job: "/v/a", topic: "t", prompt: "the writing prompt" },
    models_get: () => {
      throw "not needed here";
    },
    write_unfinished: false,
    write_scenario: written,
    ...answers,
  });
  render(<Scenario job="/v/a" title="Peel garlic" onBack={() => {}} onSaved={() => {}} onNext={() => {}} />);
  return calls;
};

test("a new video is written from the start", async () => {
  const calls = show();
  fireEvent.click(await screen.findByRole("button", { name: "Write the scenario" }));
  expect(await screen.findByText("Crush it first.")).toBeTruthy();
  expect(called(calls, "write_scenario")).toEqual([{ job: "/v/a", resume: false }]);
  expect(screen.queryByRole("button", { name: "Continue writing" })).toBeNull();
});

test("an unfinished write can go on or start over", async () => {
  const calls = show({ write_unfinished: true });
  fireEvent.click(await screen.findByRole("button", { name: "Continue writing" }));
  await waitFor(() => expect(called(calls, "write_scenario")).toEqual([{ job: "/v/a", resume: true }]));
  fireEvent.click(await screen.findByRole("button", { name: "Start over" }));
  await waitFor(() => expect(called(calls, "write_scenario")).toHaveLength(2));
  expect(called(calls, "write_scenario")[1]).toEqual({ job: "/v/a", resume: false });
});

test("when it is not known whether a write can go on, a new one is offered", async () => {
  show({
    write_unfinished: () => {
      throw "Could not open the run history.";
    },
  });
  await screen.findByRole("button", { name: "Write the scenario" });
  await new Promise((done) => setTimeout(done, 50));
  expect(screen.queryByRole("button", { name: "Continue writing" })).toBeNull();
});

test("a write that failed says why, and the button works again", async () => {
  show({
    write_scenario: () => {
      throw "Ollama is not running. Start it, then try again.";
    },
  });
  const button = await screen.findByRole("button", { name: "Write the scenario" });
  fireEvent.click(button);
  expect(await screen.findByText(/Ollama is not running/)).toBeTruthy();
  expect(button.hasAttribute("disabled")).toBe(false);
});
