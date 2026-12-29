import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { Cast } from "@/screens/Cast";
import type { CastEntity } from "@/lib/ipc";
import { called, core } from "./setup";

const thing = (entity: string, description: string | null, ask_always = false): CastEntity => ({
  entity,
  category: "food",
  description,
  attributes: ["colour"],
  ask_always,
  scenes: ["scene 1"],
});

const open = (more = {}) => {
  const calls = core({
    cast_entities: { ok: false, problems: [], entities: [thing("egg", "a brown egg"), thing("woman", null, true)] },
    cast_words: { egg: "yumurta", woman: "kadın", "a brown egg": "kahverengi bir yumurta" },
    cast_look: (args: Record<string, unknown>) => `EN ${args.text}`,
    save_cast: {},
    ...more,
  });
  const onApproved = vi.fn();
  render(<Cast job="/v/output/a" title="Egg" onBack={() => {}} onApproved={onApproved} />);
  return { calls, onApproved };
};

const box = (name: string) => screen.findByLabelText<HTMLTextAreaElement>(`Look of ${name}`);

test("the cast is shown in the app's language and saved in English", async () => {
  const { calls, onApproved } = open();
  expect((await box("yumurta")).value).toBe("kahverengi bir yumurta");
  fireEvent.change(await box("kadın"), { target: { value: "uzun boylu" } });
  fireEvent.click(screen.getByRole("button", { name: "Approve cast" }));
  await waitFor(() => expect(onApproved).toHaveBeenCalled());
  expect(called(calls, "save_cast")[0]!.answers).toEqual({ egg: "a brown egg", woman: "EN uzun boylu" });
  // The look left as it was costs no call.
  expect(called(calls, "cast_look")).toEqual([{ job: "/v/output/a", thing: "woman", asked: ["colour"], text: "uzun boylu" }]);
});

test("Translate shows the English of one box and brings the user's words back", async () => {
  const { calls } = open();
  const egg = await box("yumurta");
  fireEvent.click(screen.getAllByRole("button", { name: "Translate" })[0]!);
  await waitFor(() => expect(egg.value).toBe("a brown egg"));
  fireEvent.click(screen.getByRole("button", { name: "Show mine" }));
  await waitFor(() => expect(egg.value).toBe("kahverengi bir yumurta"));
  expect(called(calls, "cast_look")).toHaveLength(0);
});

test("words nothing can translate are saved only when the user says so", async () => {
  const { calls, onApproved } = open({
    cast_look: () => {
      throw "No model can answer.";
    },
  });
  fireEvent.change(await box("kadın"), { target: { value: "uzun boylu" } });
  fireEvent.click(screen.getByRole("button", { name: "Approve cast" }));
  const own = await screen.findByRole("button", { name: "Approve with my own words" });
  expect(called(calls, "save_cast")).toHaveLength(0);
  fireEvent.click(own);
  await waitFor(() => expect(onApproved).toHaveBeenCalled());
  expect(called(calls, "save_cast")[0]!.answers).toEqual({ egg: "a brown egg", woman: "uzun boylu" });
});

test("a look translated before the cast's words arrive keeps the user's words and is translated once", async () => {
  let arrive: (words: Record<string, string>) => void = () => {};
  const { calls, onApproved } = open({
    cast_words: () => new Promise<Record<string, string>>((done) => (arrive = done)),
  });
  const egg = await box("egg");
  fireEvent.change(egg, { target: { value: "beyaz" } });
  fireEvent.change(await box("woman"), { target: { value: "" } });
  fireEvent.click(screen.getAllByRole("button", { name: "Translate" })[0]!);
  await waitFor(() => expect(egg.value).toBe("EN beyaz"));
  arrive({ egg: "yumurta", woman: "kadın", "a brown egg": "kahverengi bir yumurta" });
  await box("yumurta");
  fireEvent.click(screen.getByRole("button", { name: "Show mine" }));
  await waitFor(() => expect(egg.value).toBe("beyaz"));
  fireEvent.change(await box("kadın"), { target: { value: "uzun" } });
  fireEvent.click(screen.getByRole("button", { name: "Approve cast" }));
  await waitFor(() => expect(onApproved).toHaveBeenCalled());
  expect(called(calls, "save_cast")[0]!.answers).toEqual({ egg: "EN beyaz", woman: "EN uzun" });
  expect(called(calls, "cast_look")).toHaveLength(2);
});

test("a look put back as it was keeps its own English", async () => {
  const { calls, onApproved } = open();
  const egg = await box("yumurta");
  const text = egg.value;
  fireEvent.change(egg, { target: { value: "beyaz" } });
  fireEvent.click(screen.getAllByRole("button", { name: "Translate" })[0]!);
  await waitFor(() => expect(egg.value).toBe("EN beyaz"));
  fireEvent.change(egg, { target: { value: text } });
  fireEvent.click(screen.getAllByRole("button", { name: "Translate" })[0]!);
  await waitFor(() => expect(egg.value).toBe("a brown egg"));
  fireEvent.click(screen.getByRole("button", { name: "Show mine" }));
  await waitFor(() => expect(egg.value).toBe(text));
  fireEvent.change(await box("kadın"), { target: { value: "uzun" } });
  fireEvent.click(screen.getByRole("button", { name: "Approve cast" }));
  await waitFor(() => expect(onApproved).toHaveBeenCalled());
  expect((called(calls, "save_cast")[0]!.answers as Record<string, string>).egg).toBe("a brown egg");
});
