# Third-party components

Every component must allow commercial use. Add a row in the same PR that introduces it.

| Component | Used for | Licence | Shipped how |
|---|---|---|---|
| Tauri 2 (+ @tauri-apps/api in the UI) | desktop shell | MIT / Apache-2.0 | compiled in |
| http-range (via Tauri `protocol-asset`) | serving local videos to the player | MIT | compiled in |
| tauri-plugin-dialog, @tauri-apps/plugin-dialog | native folder/file pickers | MIT / Apache-2.0 | compiled in |
| tauri-plugin-updater (+ minisign-verify, zip, tar, osakit) | in-app updates from GitHub Releases (TF-00125) | MIT / Apache-2.0 | compiled in |
| tauri-apps/tauri-action (GitHub Action) | building and uploading release installers | MIT / Apache-2.0 | CI only, not shipped |
| React 19, React DOM, Vite | UI | MIT | compiled in |
| Tailwind CSS v4, tw-animate-css, shadcn (CSS), cn, tailwind-variants | UI styling | MIT | compiled in |
| Vitest, happy-dom, @testing-library/react | tests of the screens | MIT | development only, not shipped |
| PanelUI web components (copied source in `src/components/panelui/`) and its agent skill (`.claude/skills/panelui-web/`) | UI components | MIT (© 2026 Khalid Abdi) | compiled in / repo docs |
| Base UI (`@base-ui/react`) | component primitives under PanelUI | MIT | compiled in |
| lucide-react | icons | ISC | compiled in |
| TanStack Charts (`@tanstack/charts`) with its d3 modules (array, brush, color, contour, delaunay, dispatch, drag, ease, force, format, geo, hexbin, hierarchy, interpolate, path, quadtree, sankey, scale, selection, shape, time, time-format, timer, transition, zoom), internmap, delaunator, robust-predicates and tslib | charts of the Dashboard, under PanelUI's bar and Sankey charts | MIT; d3, internmap, delaunator: ISC; d3-ease, d3-hexbin and d3-sankey: BSD-3-Clause; robust-predicates: Unlicense; tslib: 0BSD | compiled in |
| Geist (`@fontsource-variable/geist`) | UI font | OFL-1.1 | compiled in |
| serde, tokio, thiserror, async-trait | Rust core | MIT / Apache-2.0 | compiled in |
| keyring (+ security-framework on macOS, windows-sys on Windows) | API keys in the OS keychain | MIT OR Apache-2.0 | compiled in |
| rusqlite (+ bundled SQLite, libsqlite3-sys) | local database: run records, response cache, token ledger (`takeforge-store`) | MIT (rusqlite, libsqlite3-sys); SQLite: public domain | compiled in |
| toml | `pack.toml`, `project.toml` and the pack data files (`takeforge-core`, `takeforge-packs`) | MIT / Apache-2.0 | compiled in |
| serde_json | JSON for IPC, schemas and pack data (all crates) | MIT / Apache-2.0 | compiled in |
| sha2 | SHA-256 for response-cache keys (`takeforge-core`) | MIT / Apache-2.0 | compiled in |
| fancy-regex (+ bit-set, bit-vec) | Regex with look-around and back-references for the anti-slop lint (`takeforge-packs`), so the legacy patterns port unchanged | MIT (fancy-regex); MIT / Apache-2.0 (bit-set, bit-vec) | compiled in |
| chrono (+ iana-time-zone, num-traits) | Local date and time for a new job's folder name (`takeforge-desktop`) | MIT / Apache-2.0 | compiled in |
| reqwest + hyper + rustls (ring crypto) + webpki-roots | HTTPS client for model providers | MIT / Apache-2.0 (reqwest, hyper, rustls); ring: ISC-style with OpenSSL/MIT parts (attribution); webpki-roots: CDLA-Permissive-2.0 | compiled in |
| getrandom | token of the per-turn tool server | MIT OR Apache-2.0 | compiled in |
| trash | move a deleted video to the OS Trash / Recycle Bin | MIT | compiled in |
| Poppins Bold (`workers/media/engine-template/fonts`, with its OFL.txt; copied into a new Takeforge folder, TF-00098) | subtitles, thumbnails, the outro banner and carousel slides | OFL-1.1 | shipped (compiled into the app, licence file alongside) |
| Example pictures of the visual styles (`apps/desktop/src/assets/looks`): photorealistic, realistic, cinematic, live-action, stylized-realism (TF-00182); semi-realistic, rotoscope and comic-book are worked from them by code (TF-00186) | the style picker | made for Takeforge with Gemini's image model (gemini-nano-banana-3) on the maintainer's own plan; Google claims no ownership of what the model makes; the person is invented | shipped |
| Example pictures cartoon, 2d-animation, caricature (same folder), TF-00186 | the style picker | drawn for Takeforge by Claude on the maintainer's own plan; the person is invented | shipped |
| Example picture 3d-cartoon: a frame of [Big Buck Bunny](https://commons.wikimedia.org/wiki/File:Evil-frank.png), © Blender Foundation, www.bigbuckbunny.org, cropped | the style picker | CC BY 3.0 (credit shown under the pictures) | shipped |
| Example picture 3d-animation: a frame of [Spring](https://commons.wikimedia.org/wiki/File:Blender_Open_Movie_-_Spring_(2019).png), © Blender Foundation, cropped | the style picker | CC BY 4.0 (credit shown under the pictures) | shipped |
| Example picture anime: [Red suit anime girl temple](https://commons.wikimedia.org/wiki/File:Red_suit_anime_girl_temple.png) by jsks, cropped | the style picker | CC0 | shipped |
| Python media libraries used by the pipeline in `workers/media/takeforge_worker/shorts` (TF-00096; installed by Settings → Video engine → Install media tools into Takeforge's own environment, TF-00097): pydantic 2, rich, numpy, soundfile, Pillow, kokoro + misaki, torch | scenario model, console log, audio arrays and WAV files, thumbnails, Kokoro narration and word timing | MIT (pydantic, rich); BSD-3-Clause and permissive parts (numpy, soundfile); MIT-CMU (Pillow); Apache-2.0 (kokoro, misaki); Apache-2.0 with BSD/MIT parts (torch) | not shipped (user's environment) |
| phonemizer-fork + espeakng-loader (espeak-ng), num2words — pulled in by kokoro's `misaki[en]` (TF-00097) | Kokoro's fallback pronunciation for words outside its dictionary; numbers to words | GPL-3.0-or-later (phonemizer-fork, espeak-ng); LGPL-2.1 (num2words) | **not shipped**: installed from PyPI into the user's own environment by Install media tools; must never be bundled into the app (M5 packaging keeps them out or replaces them) |
| Kokoro-82M voice model and voices | TTS | Apache-2.0 | fetched on first use |
| supertonic 1.3.1 (+ onnxruntime, huggingface_hub), TF-00183 | reads videos that are not in English aloud | MIT (supertonic, onnxruntime); Apache-2.0 (huggingface_hub) | not shipped: installed from PyPI by Install media tools |
| Supertonic 3 voice model and voices (huggingface.co/Supertone/supertonic-3, pinned by the package), TF-00183 | the Turkish, Spanish, French and Russian narrator | BigScience Open RAIL-M: free, commercial use and the user's own output allowed; the use restrictions of its Attachment A apply to every user. (e) asks to say that generated content is machine-made, so the upload text ends with that line and the Topic screen names the licence | not shipped: fetched from Hugging Face on first use |
| Montserrat Bold (`workers/media/takeforge_worker/fonts`, with its licence), TF-00183 | subtitles, thumbnails, banner and slides of Russian videos (Poppins has no Cyrillic) | OFL-1.1 | shipped (in the worker's folder, licence file alongside) |
| python-build-standalone CPython 3.12.16 (release 20261215; macOS arm64/x64, Windows x64), TF-00116 | the Python the media environment is made from when the computer has none | PSF-2.0 (CPython); MIT / Apache-2.0 (build scripts, Astral); bundled libraries under permissive licences (OpenSSL Apache-2.0, zlib, libffi MIT, SQLite public domain, Tcl/Tk BSD-style; Windows also GPL-free) | **not shipped**: downloaded from GitHub by Install media tools, SHA-256 checked |
| FFmpeg + libass (the user's own install, checked by the health check) | media assembly | LGPL-2.1 / ISC (GPL if the user's build enables GPL parts) | not shipped (user's install) |
| FFmpeg 8.1 static builds with libass and x264 — macOS: Martin Riedl's builds (ffmpeg.martin-riedl.de, 8.1.2); Windows: BtbN FFmpeg-Builds (win64-gpl 8.1), TF-00118 | media assembly when the computer has no FFmpeg that can burn subtitles | GPL-3.0-or-later as built (x264/x265 enabled); libass ISC | **not shipped**: downloaded by Install media tools into the user's own environment, SHA-256 checked; must never be bundled into the app |
