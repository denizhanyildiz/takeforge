# Public releases with the CLI route, updated from GitHub Releases

Status: Accepted (2026-12-24) — decided by the user; amends ADR-0008 (CLI route in personal builds only)

## Context
The repository became public on 2026-12-24. That gives the updater a free public host
(GitHub Releases) and free CI runners on macOS and Windows. ADR-0008 kept the CLI route
(`personal-cli` feature) out of any build given to other people. The user wants the public builds
to have it too.

## Decision
- Public builds are built with default features, so they include the CLI route. The CLI route's
  rules stay unchanged: Takeforge starts the user's own unmodified, signed-in CLI and never
  touches its credentials (ARCHITECTURE §4). `--no-default-features` still builds a version without it.
- Pushing a tag `vX.Y.Z` runs `.github/workflows/release.yml`. It builds macOS (Apple Silicon,
  Intel) and Windows installers and attaches them with signed update bundles and `latest.json`
  to a **draft** release. The maintainer publishes the draft by hand.
- The app checks `releases/latest/download/latest.json` (Settings → Updates) and installs an update
  only if its minisign signature matches the public key in `tauri.conf.json` (`tauri-plugin-updater`).
- The private updater key and its password are kept in the maintainer's macOS keychain (service
  `app.takeforge.updater`) and in the repository's Actions secrets (`TAURI_SIGNING_PRIVATE_KEY`,
  `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`). They are never stored in Git.

## Consequences
- Losing the private key means installed copies can no longer update. A new key requires a manual
  reinstall, so the keychain copy is the backup.
- Without Apple/Windows code signing (paid) the first install still shows the OS warning
  (docs/INSTALL.md). Later updates go through the updater and do not repeat it.
- Local builds produce no update bundles; only the release workflow turns them on.
