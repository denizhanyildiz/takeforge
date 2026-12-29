/** Puts the English of what the user wrote into its box, and back. */
import type { ComponentProps } from "react";
import { LanguagesIcon } from "lucide-react";
import { Button } from "@/components/panelui/button";

interface Props extends ComponentProps<typeof Button> {
  /** The box holds the English now. */
  translated: boolean;
}

export function TranslateButton({ translated, ...props }: Props) {
  return (
    <Button type="button" variant="ghost" size="sm" {...props}>
      <LanguagesIcon />
      {translated ? "Show mine" : "Translate"}
    </Button>
  );
}
