/**
 * Shared header for full screens: an optional back link, the screen title, a line under it and a
 * trailing action. Keeps every screen's top in one rhythm.
 */
import type { ReactNode } from "react";
import { ArrowLeftIcon } from "lucide-react";
import { Button } from "@/components/panelui/button";

interface Props {
  title: string;
  subtitle?: ReactNode;
  back?: { label: string; onClick: () => void };
  action?: ReactNode;
}

export function ScreenHeader({ title, subtitle, back, action }: Props) {
  return (
    <header className="mb-6 flex flex-col gap-3">
      {back && (
        <Button variant="ghost" size="sm" className="-ml-2 self-start" onClick={back.onClick}>
          <ArrowLeftIcon />
          {back.label}
        </Button>
      )}
      <div className="flex flex-wrap items-end justify-between gap-4">
        <div className="flex min-w-0 flex-col gap-1">
          <h1 className="text-2xl font-semibold tracking-tight">{title}</h1>
          {subtitle && <p className="text-muted-foreground">{subtitle}</p>}
        </div>
        {action}
      </div>
    </header>
  );
}

/** A plain-language error line; the core's messages are written to be shown as-is. */
export function ErrorText({ children }: { children: ReactNode }) {
  return (
    <p role="alert" className="whitespace-pre-wrap text-sm text-destructive">
      {children}
    </p>
  );
}
