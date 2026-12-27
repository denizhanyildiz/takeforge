/**
 * "Save a copy…" of a finished video (TF-00168), offered in the Library, the player and the Video
 * stage. The copy may outlive the place it was started from, so the outcome is said in a toast the
 * app shell shows (`toaster`); one copy at a time.
 */
import { save } from "@tauri-apps/plugin-dialog";
import { createToaster } from "@/components/panelui/toast";
import { t } from "@/i18n";
import { copyVideo } from "@/lib/ipc";

/** Shown by the `Toast.Provider` in `App`. */
export const toaster = createToaster();

/** Names Windows keeps for devices, whatever the extension. */
const RESERVED = /^(con|prn|aux|nul|com\d|lpt\d) *(\.|$)/i;

/** The title as a file name: without the characters Windows or macOS refuse, and not too long. */
export function videoFileName(title: string): string {
  const plain = title.replace(/[\\/:*?"<>|\u0000-\u001f]+/g, " ").replace(/\s+/g, " ").replace(/\.mp4$/i, "");
  // By whole characters, so an emoji is never cut in half.
  const name = Array.from(plain).slice(0, 60).join("").replace(/^[. ]+|[. ]+$/g, "");
  return `${!name || RESERVED.test(name) ? `video ${name}`.trim() : name}.mp4`;
}

let saving = false;

/** Ask where to put a copy of the video, named after its title, and save it there. */
export async function saveVideoCopy(job: string, title: string) {
  if (saving) return;
  saving = true;
  try {
    const target = await save({
      title: t("Save a copy of the video"),
      defaultPath: videoFileName(title),
      filters: [{ name: "Video", extensions: ["mp4"] }],
    });
    if (!target) return;
    await copyVideo(job, target);
    toaster.add({ title: t("Copy saved"), description: target.split(/[\\/]/).pop(), type: "success" });
  } catch (e) {
    // Stays until it is closed: the user has to do something about it.
    toaster.add({ title: t("The copy was not saved"), description: t(String(e)), type: "destructive", timeout: 0, priority: "high" });
  } finally {
    saving = false;
  }
}
