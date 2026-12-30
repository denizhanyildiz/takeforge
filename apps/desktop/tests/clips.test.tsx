import { act, render, screen } from "@testing-library/react";
import { expect, test } from "vitest";
import type { ClipCard } from "@/lib/ipc";
import { setMaker } from "@/lib/sceneMaker";
import Clips from "@/screens/Clips";
import { core } from "./setup";

const card: ClipCard = {
  index: 1,
  label: "Hook",
  narration: "It moves heat out.",
  action: "A fridge from behind.",
  prompt: "Generate one clip.",
  target: 8,
  seconds: 7.5,
  file: "01.mp4",
  clip: null,
  modified: null,
};

test("a scene the conversation drew can be seen and kept, whatever video model is chosen", async () => {
  core({ clips: { ready: true, stale: false, cards: [card], done: 0, total: 1 }, video_services: [], gemini_browsers: [] });
  render(<Clips job="/v/1" onChanged={() => {}} onVoice={() => {}} onNext={() => {}} />);
  expect(await screen.findByRole("button", { name: "Make in Gemini" })).toBeTruthy();
  expect(screen.queryByRole("button", { name: "Keep it" })).toBeNull();
  act(() => setMaker("/v/1", card, { by: "Claude", made: { path: "/v/1/scene-01.mp4", at: 1, drawing: "<svg/>" } }));
  expect(await screen.findByRole("button", { name: "Keep it" })).toBeTruthy();
  expect(screen.getByRole("button", { name: "Make in Gemini" })).toBeTruthy();
});
