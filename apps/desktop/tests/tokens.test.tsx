import { emit } from "@tauri-apps/api/event";
import { fireEvent, render, screen } from "@testing-library/react";
import { expect, test } from "vitest";
import { TokensUsed } from "@/components/TokensUsed";
import { core } from "./setup";

test("a video's tokens are shown, explained by kind of work, and follow the core", async () => {
  let parts = [{ kind: "writing", tokens: 900, calls: 2, ms: 65_000 }];
  core({ usage_video: () => parts });
  render(<TokensUsed job="/v/a" />);
  expect(await screen.findByText("900 tokens (approximate)")).toBeTruthy();
  parts = [...parts, { kind: "chat", tokens: 50, calls: 1, ms: 0 }];
  await emit("usage-changed", {});
  fireEvent.click(await screen.findByText("950 tokens (approximate)"));
  expect(await screen.findByText("Writing the scenario")).toBeTruthy();
  expect(screen.getByText("2 calls · 1 min 5 s")).toBeTruthy();
  expect(screen.getByText("Chat")).toBeTruthy();
});
