import { fireEvent, render, screen } from "@testing-library/react";
import { expect, test } from "vitest";
import { Topic } from "@/screens/Topic";
import { core } from "./setup";

test("an idea that is used lands in the topic box, which gets the focus", async () => {
  core({ topic_ideas: [{ topic: "How to boil rice", why: "Often burnt." }], check_topic: { blocked: false, matches: [] } });
  const channel = { id: "c1", name: "Kitchen", purpose: "p", audience: "", style: "", language: "en", libraries: [] };
  render(<Topic channel={channel} channelBar={null} onCreated={() => {}} onCancel={() => {}} />);
  fireEvent.click(screen.getByRole("button", { name: "Suggest topics" }));
  fireEvent.click(await screen.findByRole("button", { name: /Use/ }));
  const box = screen.getByLabelText<HTMLInputElement>("Topic");
  expect(box.value).toBe("How to boil rice");
  expect(document.activeElement).toBe(box);
});
