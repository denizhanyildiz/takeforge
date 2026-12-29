/**
 * Picks the visual style of a video (TF-00182): one card per style of the pack, each with an
 * example picture. The pictures are bundled (`assets/looks/<id>.webp`); a style
 * without one says so.
 */
import { CheckIcon } from "lucide-react";
import { cn } from "@/lib/utils";

const PICTURES = import.meta.glob<string>("../assets/looks/*.webp", { eager: true, import: "default", query: "?url" });

interface Props {
  /** `[id, name]` in the order to show. */
  looks: [string, string][];
  value: string;
  disabled?: boolean;
  onPick: (id: string) => void;
}

export function LookPicker({ looks, value, disabled, onPick }: Props) {
  return (
    <div className="@container">
      <fieldset disabled={disabled} className="grid grid-cols-3 gap-3 disabled:opacity-60 @lg:grid-cols-4 @2xl:grid-cols-5">
        <legend className="sr-only">Visual style</legend>
        {looks.map(([id, name]) => {
          const picture = PICTURES[`../assets/looks/${id}.webp`];
          return (
            <label
              key={id}
              className={cn(
                "relative flex cursor-pointer flex-col overflow-hidden rounded-lg border transition-colors hover:border-primary/60 has-focus-visible:ring-2 has-focus-visible:ring-ring",
                value === id && "border-primary ring-1 ring-primary",
              )}
            >
              <input type="radio" name="look" className="sr-only" checked={value === id} onChange={() => onPick(id)} />
              {picture ? (
                <img src={picture} alt="" loading="lazy" className="aspect-[3/4] w-full object-cover" />
              ) : (
                <span className="flex aspect-[3/4] w-full items-center justify-center bg-muted p-2 text-center text-xs text-muted-foreground">
                  No example picture yet
                </span>
              )}
              {value === id && (
                <span className="absolute top-1.5 right-1.5 rounded-full bg-primary p-1 text-primary-foreground">
                  <CheckIcon className="size-3" />
                </span>
              )}
              <span className="px-2 py-1.5 text-xs font-medium">{name}</span>
            </label>
          );
        })}
      </fieldset>
      {/* Required by the licence of the two frames (THIRD_PARTY.md). */}
      <p className="mt-2 text-xs text-muted-foreground">
        3D pictures: Big Buck Bunny (CC BY 3.0) and Spring (CC BY 4.0), © Blender Foundation, cropped.
      </p>
    </div>
  );
}
