# React UI built on PanelUI

Status: Accepted (2026-12-12) — supersedes the Svelte 5 choice in ARCHITECTURE §2; refines ADR-0008 §3

## Context
The user wants every Takeforge design to follow one component library, PanelUI
(https://panelui.dev, MIT, github.com/panel-ui/PanelUI). PanelUI ships two collections: `panelui-native`
(React Native / Expo — not usable in a Tauri WebView) and `panelui-web` (React 19 + Tailwind CSS v4 on
shadcn/ui tokens, components built on Base UI). The UI was written in Svelte 5 (about 950 lines), which
cannot host React components, and it was due to be rewritten for the chat-first studio anyway.

## Decision
- The desktop UI (`apps/desktop/src`) is **React 19 + TypeScript + Tailwind CSS v4**, bundled by Vite.
- Components come from **PanelUI web** through the shadcn registry (`@panelui` in `components.json`),
  copied into `src/components/panelui/` so they can be read, reviewed and edited. Use a PanelUI
  component before writing a custom one; colour is always a role (`primary`, `success`, `warning`,
  `info`, `destructive`), never a palette value.
- Theme: shadcn semantic tokens in `src/app.css`; dark by default; primary is the forge ember. Font:
  Geist (OFL, bundled via `@fontsource-variable/geist`).
- The PanelUI web skill is vendored in `.claude/skills/panelui-web/` so agents read each component's
  real props before using it. Every UI change follows it.
- Screens other than the home screen are lazy-loaded (PERFORMANCE.md rule 6).

## Consequences
- Larger UI runtime than Svelte: the first build is ~141 kB gzip JS for the shell (screens split out).
  Accepted for a consistent, accessible component set; measure RSS in the PR that lands the studio.
- PanelUI's chat components exist only in the React Native collection; the conversation UI is
  composed from web parts (Textarea, Card, Badge, Frame) on the same tokens.
- Updating a component means re-adding it with the shadcn CLI and reviewing the diff.
