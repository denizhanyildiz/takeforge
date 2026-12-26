# Installing Takeforge

Takeforge is downloaded from GitHub Releases. It has no paid code signing: the Mac app is
ad-hoc signed (TF-00130) and the Windows installer is unsigned, so each system warns once on
first install. Later versions arrive through Settings → Updates without the warning.

## Windows

Run `Takeforge_<version>_x64-setup.exe`. If SmartScreen says "Windows protected your PC", press
**More info**, then **Run anyway**.

## Mac

These are the steps, all in macOS's own windows.

1. Open `Takeforge_<version>_aarch64.dmg` (Apple Silicon) or `_x64.dmg` (Intel) and drag
   **Takeforge** onto **Applications**. On an Intel Mac the app opens and scenarios work, but videos
   cannot be made: PyTorch, which the voice needs, has no current build for Intel Macs.
2. The first time, macOS says it cannot check the app. Open **System Settings → Privacy &
   Security**, scroll to the message about Takeforge and press **Open Anyway**, then **Open**.
3. Takeforge asks for its Documents folder (where `Takeforge/` or an existing engine folder
   lives): press **Allow**. Until you answer, the Library keeps loading.
4. In Takeforge: **Settings → Video engine → Create a Takeforge folder** (or choose an existing
   one), then **Install media tools**. It downloads Python (if the Mac has none), FFmpeg (if none
   can burn subtitles) and the media libraries — about 1 GB, a few minutes.

## Releasing a version (maintainer)

1. Raise `version` in `apps/desktop/src-tauri/tauri.conf.json` and the workspace `Cargo.toml`, merge.
2. Push a tag `v<version>`. `.github/workflows/release.yml` builds macOS (Apple Silicon, Intel)
   and Windows installers and attaches them with signed update bundles and `latest.json` to a
   **draft** release (ADR-0014).
3. Check the draft on GitHub and press **Publish release**. Installed copies then find it under
   **Settings → Updates**.

The updater key lives in the macOS keychain (service `app.takeforge.updater`) and in the
repository's Actions secrets. Never commit it; losing it means users must reinstall by hand.

## Building the .dmg (developers)

Delete `__pycache__` folders under `workers/media/takeforge_worker` first (they would be copied
into the app; harmless, but they bloat it), then
`CI=true npm --prefix apps/desktop run tauri -- build --bundles dmg` writes
`target/release/bundle/dmg/`. `CI=true` skips the Finder window-layout step, which needs Finder
automation permission and otherwise times out. The worker package and the pack are bundled as
app resources (`bundle.resources`, TF-00119); the app falls back to the repository's copies when
run with `tauri dev`.
