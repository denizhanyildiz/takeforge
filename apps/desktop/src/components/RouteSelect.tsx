/**
 * Picks the model for one role (writer, reviewer, fact checker): used by Settings → Models and,
 * for the writer, next to "Write the scenario". A saved model that cannot be used now stays on the
 * list, so opening a screen never changes a choice.
 */
import { useMemo } from "react";
import { Select } from "@/components/panelui/select";
import type { RouteChoice, RouteOption } from "@/lib/ipc";

const NONE = "none|";
export const routeKey = (r: RouteChoice) => `${r.provider}|${r.model}`;
const fromKey = (k: string): RouteChoice => {
  const i = k.indexOf("|");
  return { provider: k.slice(0, i), model: k.slice(i + 1) };
};

function itemsFor(options: RouteOption[], current: RouteChoice | null, withNone: boolean) {
  const items = options.map((o) => ({
    value: routeKey(o),
    label: o.label,
    disabled: !o.available,
    note: o.note,
  }));
  if (current && !items.some((i) => i.value === routeKey(current))) {
    items.unshift({
      value: routeKey(current),
      label: `${current.provider}${current.model ? ` · ${current.model}` : ""} (not available now)`,
      disabled: false,
      note: null,
    });
  }
  return withNone ? [{ value: NONE, label: "None · skip the review", disabled: false, note: null }, ...items] : items;
}

interface Props {
  label: string;
  value: RouteChoice | null;
  options: RouteOption[];
  /** Offers "None", for a role that can be left out. */
  withNone?: boolean;
  disabled?: boolean;
  className?: string;
  onPick: (r: RouteChoice | null) => void;
}

export function RouteSelect({ label, value, options, withNone, disabled, className, onPick }: Props) {
  const items = useMemo(() => itemsFor(options, value, !!withNone), [options, value, withNone]);
  return (
    <Select
      items={items.map((i) => ({ value: i.value, label: i.label }))}
      value={value ? routeKey(value) : NONE}
      disabled={disabled}
      // The select reports null by itself when its list changes under it; nobody picked that.
      onValueChange={(v) => v !== null && onPick(v === NONE ? null : fromKey(String(v)))}
    >
      <Select.Trigger aria-label={label} className={className}>
        <Select.Value />
      </Select.Trigger>
      <Select.Content>
        {items.map((i) => (
          <Select.Item key={i.value} value={i.value} disabled={i.disabled} description={i.note ?? undefined}>
            {i.label}
          </Select.Item>
        ))}
      </Select.Content>
    </Select>
  );
}
