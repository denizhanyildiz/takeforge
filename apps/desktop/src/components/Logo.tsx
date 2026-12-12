/**
 * Takeforge mark: a T with a small play triangle on an ember tile (logo direction A, pending the
 * user's final choice). Colours come from the theme tokens so it follows light and dark mode.
 */
export function LogoMark({ className = "size-6" }: { className?: string }) {
  return (
    <svg viewBox="0 0 64 64" className={className} aria-hidden="true">
      <rect x="4" y="4" width="56" height="56" rx="16" className="fill-primary" />
      <path
        d="M18 22h28M32 22v24"
        className="stroke-primary-foreground"
        strokeWidth="6.4"
        strokeLinecap="round"
        fill="none"
      />
      <path d="M41 37l7 4-7 4z" className="fill-primary-foreground" />
    </svg>
  );
}
