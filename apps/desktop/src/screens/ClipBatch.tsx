/**
 * Several clips at once (TF-00167): a dialog where every file gets its scene, then one long job
 * that imports them one after the other. File names from video sites say nothing about the scene,
 * so nothing is imported before the user has seen the list.
 *
 * A file that holds several shots is left out and named at the end: its shot has to be picked on
 * its own card. One bad file does not stop the others; Cancel does.
 */
import { useState } from "react";
import { Button } from "@/components/panelui/button";
import { Dialog } from "@/components/panelui/dialog";
import { Select } from "@/components/panelui/select";
import { addClip, CANCELLED, clipSegments, type ClipCard, type ClipImported } from "@/lib/ipc";

export interface BatchItem {
  src: string;
  /** Scene the file is for; 0 leaves it out. */
  scene: number;
}

export interface BatchResult {
  /** Imported, in order. */
  done: ClipImported[];
  /** Files that hold several shots. */
  several: BatchItem[];
  failed: { item: BatchItem; why: string }[];
  cancelled: boolean;
}

export const fileName = (path: string) => path.split(/[\\/]/).pop() ?? path;

/** First guess: a file with a scene's own file name goes there, the rest fill the empty scenes in
 * file-name order. A scene that has a clip is never chosen by itself. */
export function guessScenes(paths: string[], cards: ClipCard[]): BatchItem[] {
  const sorted = [...paths].sort((a, b) => fileName(a).localeCompare(fileName(b), undefined, { numeric: true }));
  const named = (src: string) => cards.find((c) => c.file.toLowerCase() === fileName(src).toLowerCase() && !c.clip);
  const taken = new Set<number>();
  const own = sorted.map((src) => {
    const scene = named(src)?.index ?? 0;
    if (taken.has(scene)) return 0;
    if (scene) taken.add(scene);
    return scene;
  });
  const free = cards.filter((c) => !c.clip && !taken.has(c.index)).map((c) => c.index);
  return sorted.map((src, i) => ({ src, scene: own[i] || (free.shift() ?? 0) }));
}

/** Import the files one by one. `onItem` runs before each one; `stopped` is asked between steps. */
export async function importBatch(
  job: string,
  items: BatchItem[],
  onItem: (item: BatchItem, last: ClipImported | null) => void,
  stopped: () => boolean,
): Promise<BatchResult> {
  const result: BatchResult = { done: [], several: [], failed: [], cancelled: false };
  for (const item of items) {
    onItem(item, result.done[result.done.length - 1] ?? null);
    try {
      const found = stopped() ? null : await clipSegments(job, item.src);
      if (!found || stopped()) return { ...result, cancelled: true };
      if (found.segments.length > 1) result.several.push(item);
      else result.done.push(await addClip(job, item.src, item.scene));
    } catch (e) {
      if (String(e) === CANCELLED) return { ...result, cancelled: true };
      result.failed.push({ item, why: String(e) });
    }
  }
  return result;
}

export function BatchDialog({
  paths,
  cards,
  onClose,
  onStart,
}: {
  paths: string[];
  cards: ClipCard[];
  onClose: () => void;
  onStart: (items: BatchItem[]) => void;
}) {
  const [items, setItems] = useState(() => guessScenes(paths, cards));
  const used = items.filter((i) => i.scene > 0);
  const replaced = used.filter((i) => cards.find((c) => c.index === i.scene)?.clip);
  const options = [
    { value: "0", label: "Do not use" },
    ...cards.map((c) => ({ value: String(c.index), label: `${c.index} · ${c.label}${c.clip ? " (has a clip)" : ""}` })),
  ];
  // A scene takes one file: choosing it here takes it away from the file that had it.
  const choose = (src: string, scene: number) =>
    setItems((all) =>
      all.map((i) => (i.src === src ? { ...i, scene } : scene > 0 && i.scene === scene ? { ...i, scene: 0 } : i)),
    );
  return (
    <Dialog open onOpenChange={(next) => !next && onClose()}>
      <Dialog.Content size="lg">
        <Dialog.Header
          title="Which clip belongs to which scene?"
          description="Takeforge put the files on the empty scenes in the order of their names. Check the list: it cannot see what a clip shows."
        />
        <Dialog.Body>
          <ul className="flex flex-col gap-2">
            {items.map((item) => (
              <li key={item.src} className="flex items-center gap-3">
                <span className="min-w-0 flex-1 truncate text-sm" title={fileName(item.src)}>
                  {fileName(item.src)}
                </span>
                <Select
                  items={options}
                  value={String(item.scene)}
                  onValueChange={(v) => choose(item.src, Number(v))}
                >
                  <Select.Trigger aria-label={`Scene for ${fileName(item.src)}`} className="w-60 shrink-0">
                    <Select.Value />
                  </Select.Trigger>
                  <Select.Content>
                    {options.map((o) => (
                      <Select.Item key={o.value} value={o.value}>
                        {o.label}
                      </Select.Item>
                    ))}
                  </Select.Content>
                </Select>
              </li>
            ))}
          </ul>
          {replaced.length > 0 && (
            <p className="mt-3 text-sm text-muted-foreground">
              The clips now on {replaced.length === 1 ? "scene" : "scenes"} {replaced.map((i) => i.scene).join(", ")}{" "}
              move to the old_clips folder.
            </p>
          )}
        </Dialog.Body>
        <Dialog.Footer>
          <Dialog.Close render={<Button variant="secondary" />}>Cancel</Dialog.Close>
          <Button disabled={used.length === 0} onClick={() => onStart(used)}>
            {used.length === 1 ? "Import 1 clip" : `Import ${used.length} clips`}
          </Button>
        </Dialog.Footer>
      </Dialog.Content>
    </Dialog>
  );
}
