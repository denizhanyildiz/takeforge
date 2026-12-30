/**
 * The screens' tests: the real screens in a simulated window, with the Rust core played by `core()`.
 * They check what a user sees and which command a button calls; the commands have their own tests.
 */
import { cleanup, configure } from "@testing-library/react";
import { clearMocks, mockConvertFileSrc, mockIPC } from "@tauri-apps/api/mocks";
import { afterEach } from "vitest";

// A lazily loaded screen can take a moment on a busy CI machine.
configure({ asyncUtilTimeout: 4000 });

export interface Call {
  cmd: string;
  args: Record<string, unknown>;
}

type Answers = Record<string, unknown | ((args: Record<string, unknown>) => unknown)>;

/** Answer the app's commands from `answers`; a command without one fails, as an unknown one would. */
export function core(answers: Answers): Call[] {
  const calls: Call[] = [];
  mockConvertFileSrc("macos");
  mockIPC(
    (cmd, payload) => {
      const args = (payload ?? {}) as Record<string, unknown>;
      calls.push({ cmd, args });
      if (!(cmd in answers)) throw `no answer for ${cmd}`;
      const answer = answers[cmd];
      return typeof answer === "function" ? answer(args) : answer;
    },
    { shouldMockEvents: true },
  );
  return calls;
}

export const called = (calls: Call[], cmd: string) => calls.filter((c) => c.cmd === cmd).map((c) => c.args);

afterEach(async () => {
  cleanup();
  // What a screen stops when it closes still reaches the core.
  await new Promise((done) => setTimeout(done));
  clearMocks();
  localStorage.clear();
});
