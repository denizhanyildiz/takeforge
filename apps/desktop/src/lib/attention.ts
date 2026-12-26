/**
 * Tells the user that long work ended while they were in another app: the Dock icon bounces once
 * (macOS) or the taskbar button flashes (Windows). Nothing happens when the window is in front.
 */
import { getCurrentWindow, UserAttentionType } from "@tauri-apps/api/window";

/** Shorter work than this needs no signal: the user is still there. */
const LONG_MS = 10_000;

/** Call when work that began at `startedAt` (`Date.now()`) has ended. */
export function workEnded(startedAt: number) {
  if (Date.now() - startedAt < LONG_MS || document.hasFocus()) return;
  try {
    getCurrentWindow()
      .requestUserAttention(UserAttentionType.Informational)
      .catch(() => {});
  } catch {
    // Not in the Tauri window (browser preview).
  }
}
