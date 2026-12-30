/**
 * "Save a copy…" of a finished video (TF-00168) or picture (TF-00206), offered in the Library, the player and the Video
 * stage. The copy may outlive the place it was started from, so the outcome is said in a toast the
 * app shell shows (`toaster`); one copy at a time.
 */
import { save, type SaveDialogOptions } from "@tauri-apps/plugin-dialog";
import { createToaster } from "@/components/panelui/toast";
import { t } from "@/i18n";
import { copyVideo, pictureCopy, type Picture } from "@/lib/ipc";

/** Shown by the `Toast.Provider` in `App`. */
export const toaster = createToaster();

/** Names Windows keeps for devices, whatever the extension. */
const RESERVED = /^(con|prn|aux|nul|com\d|lpt\d) *(\.|$)/i;

/** The title as a file name: without the characters Windows or macOS refuse, and not too long. */
export function videoFileName(title: string, ending = "mp4", usual = "video"): string {
  const plain = title
    .replace(/[\\/:*?"<>|\u0000-\u001f]+/g, " ")
    .replace(/\s+/g, " ")
    .replace(new RegExp(`\\.${ending}$`, "i"), "");
  // By whole characters, so an emoji is never cut in half.
  const name = Array.from(plain).slice(0, 60).join("").replace(/^[. ]+|[. ]+$/g, "");
  return `${!name || RESERVED.test(name) ? `${usual} ${name}`.trim() : name}.${ending}`;
}

let saving = false;

/** Ask where to put a copy of the video, named after its title, and save it there. */
export const saveVideoCopy = (job: string, title: string) =>
  saveCopy(
    { title: t("Save a copy of the video"), defaultPath: videoFileName(title), filters: [{ name: "Video", extensions: ["mp4"] }] },
    (target) => copyVideo(job, target),
  );

/** The same for a picture or GIF, named after its idea. */
export const savePictureCopy = ({ path, idea, kind }: Picture) => {
  const ending = kind === "gif" ? "gif" : "png";
  return saveCopy(
    {
      title: kind === "gif" ? t("Save a copy of the GIF") : t("Save a copy of the picture"),
      defaultPath: videoFileName(idea, ending, "picture"),
      filters: [{ name: ending.toUpperCase(), extensions: [ending] }],
    },
    (target) => pictureCopy(path, target),
  );
};

async function saveCopy(ask: SaveDialogOptions, copy: (target: string) => Promise<void>) {
  if (saving) return;
  saving = true;
  try {
    const target = await save(ask);
    if (!target) return;
    await copy(target);
    toaster.add({ title: t("Copy saved"), description: target.split(/[\\/]/).pop(), type: "success" });
  } catch (e) {
    // Stays until it is closed: the user has to do something about it.
    toaster.add({ title: t("The copy was not saved"), description: t(String(e)), type: "destructive", timeout: 0, priority: "high" });
  } finally {
    saving = false;
  }
}
