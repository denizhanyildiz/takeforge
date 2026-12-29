import { emit } from "@tauri-apps/api/event";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { expect, test } from "vitest";
import { Conversation } from "@/components/Conversation";
import { called, core } from "./setup";

const claude = {
  id: "claude",
  installed: true,
  signIn: "signedIn",
  canInstall: true,
  models: [{ value: "sonnet", label: "Sonnet", note: "" }],
  servers: [],
};

Element.prototype.scrollIntoView ??= () => {};

type Sent = { message: { id: string; text: string; original: string | null } };

/** The conversation of a new video, with `more` answers of the core. */
async function open(job: string, more = {}) {
  const calls = core({
    app_info: { version: "0.0.0", personalCli: true },
    chat_enabled: true,
    chat_tools: [claude],
    chat_list: [],
    scenario_prompt: { prompt: "rules" },
    chat_send: ({ message }: Sent) => ({
      id: message.id,
      job,
      title: "t",
      updated: 1,
      messages: [
        { role: "user", text: message.text, original: message.original ?? undefined, tool: "claude", model: "sonnet", error: null, stopped: false },
        { role: "assistant", text: "Tamam.", tool: "claude", model: "sonnet", error: null, stopped: false },
      ],
    }),
    ...more,
  });
  render(<Conversation job={job} title="Eggs" />);
  const box = await screen.findByPlaceholderText(/Write to/);
  return { calls, box };
}

// First: the conversation listens to the core once per run of the app, and each test has its own core.
test("a message translated by the core on its way shows in English", async () => {
  let finish = () => {};
  const { box } = await open("/v/2", {
    chat_send: ({ message }: Sent) =>
      new Promise((_, no) => {
        finish = () => no("stopped");
        void emit("chat-translated", { id: message.id, text: "Make it blue.", original: "Mavi yap." });
      }),
  });
  fireEvent.change(box, { target: { value: "Mavi yap." } });
  fireEvent.click(screen.getByRole("button", { name: "Send" }));
  expect(await screen.findByText("Make it blue.")).toBeTruthy();
  finish();
});

test("Translate puts English in the box, gives the own words back, and both are sent", async () => {
  const { calls, box } = await open("/v/1", { chat_translate: "Shorten scene 2." });
  fireEvent.change(box, { target: { value: "2. sahneyi kısalt" } });
  fireEvent.click(screen.getByRole("button", { name: "Translate" }));
  await waitFor(() => expect((box as HTMLTextAreaElement).value).toBe("Shorten scene 2."));
  fireEvent.click(screen.getByRole("button", { name: "Show mine" }));
  expect((box as HTMLTextAreaElement).value).toBe("2. sahneyi kısalt");
  fireEvent.click(screen.getByRole("button", { name: "Translate" }));
  await waitFor(() => expect((box as HTMLTextAreaElement).value).toBe("Shorten scene 2."));
  fireEvent.click(screen.getByRole("button", { name: "Send" }));
  expect(await screen.findByText("Tamam.")).toBeTruthy();
  const { message } = (called(calls, "chat_send") as unknown as Sent[])[0]!;
  expect([message.text, message.original]).toEqual(["Shorten scene 2.", "2. sahneyi kısalt"]);
  fireEvent.click(screen.getByRole("button", { name: "Show what I wrote" }));
  expect(screen.getByText("2. sahneyi kısalt")).toBeTruthy();
});

test("a message that did not get through is kept and can be sent again", async () => {
  let fail = true;
  const { calls, box } = await open("/v/3", {
    chat_send: ({ message }: Sent) => {
      if (fail) throw "Your text could not be translated to English: no answer.";
      return { id: message.id, job: "/v/3", title: "t", updated: 1, messages: [] };
    },
  });
  fireEvent.change(box, { target: { value: "Mavi yap." } });
  fireEvent.click(screen.getByRole("button", { name: "Send" }));
  expect(await screen.findByText(/could not be translated/)).toBeTruthy();
  expect(screen.getByText("Mavi yap.")).toBeTruthy();
  fail = false;
  fireEvent.click(screen.getByRole("button", { name: "Send again" }));
  await waitFor(() => expect(called(calls, "chat_send")).toHaveLength(2));
  await waitFor(() => expect(screen.queryByText(/could not be translated/)).toBeNull());
});
