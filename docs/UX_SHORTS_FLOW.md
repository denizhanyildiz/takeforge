# Shorts flow — app screens (no terminal)

**Product rule (user requirement, 2026-12-11):** a user never opens a terminal to make a video.
Setup, generation, import, assembly and upload text all happen inside the Takeforge window.
Any step that today needs a shell command must become a screen, a button or a background task
with visible progress. See ADR-0006.

> **2026-12-12, ADR-0008:** the steps below stay, but they are no longer separate wizard screens.
> They become tools the chat agent calls and cards shown in the conversation and on the stage of the
> chat-first studio. Read "screen" below as "card / stage panel".

## Bridge to the existing pipeline (M1)
The proven Python pipeline in `~/Documents/shorts` (package `shorts`, CLI `shorts`) is wrapped,
not rewritten, for the first release:

- The media worker (`workers/media`) imports the `shorts` package and exposes its pipeline
  functions as JSON-RPC methods. The UI never shows or runs a CLI command.
- The legacy repo path and its virtual environment are chosen once in **Settings → Pipeline**
  (folder picker); a health check shows green/red per dependency (Python, Kokoro voices, Whisper
  model, FFmpeg with libass).
- Jobs keep the legacy layout (`output/<job>/scenario.json`, `veo_clips/`, `BRIEF.md`, ...) so a
  job can be continued from either side during the transition.
- M3 replaces the bridge with code ported into `workers/media` + `packs/`; the screens stay.

## Screens

| # | Screen | What the user does | Wraps (legacy) |
|---|---|---|---|
| 1 | **Topic** | Types a topic (Turkish or English). Instant duplicate check with the closest produced video shown; blocks near-duplicates with the reason. | `shorts topics`, `produced_topics.json`, `shorts new` |
| 2 | **Scenario** | Picks who writes: local model, own API key, or **manual hand-off** (copy prompt → paste into own Claude/ChatGPT/Gemini chat → paste the JSON back). Edits steps, narration, title/description inline. Schema-validated on paste. | writing rules in `shorts/prompts.py`, `scenario.json` |
| 3 | **Quality report** | Sees one report: cast status, AI-slop findings, Veo realism risks, each with a fix-in-place action. Re-runs automatically after edits. | `shorts check` (`casting.py`, `slop.py`, `realism.py`) |
| 4 | **Cast** | Answers a generated form for every visible entity (person, hands, animal, produce, tool, set). People and animals are never decided silently; objects get a proposed look to approve. Approve → unlocks the next step. | `shorts cast`, `casting.py`, `visual_bible`, `casting_confirmed` |
| 5 | **Narration & brief** | Clicks *Prepare*: progress bar for Kokoro narration; listens to each scene's line; brief is built. | `shorts prepare`, `shorts brief` |
| 6 | **Clip cards** | One card per scene: full Veo prompt with a **Copy** button, target length, filename. Persistent hint: *"Open a NEW Gemini chat for every scene — the same chat extends the previous video."* Optional "Open Gemini/Flow" link button (opens the browser; the app never drives it). | `BRIEF.md`, `veo_brief.json` |
| 7 | **Clip import** | Drags downloaded videos onto the scene cards (or one drop zone that asks which scene). Merged Gemini videos are split at hard cuts automatically; a thumbnail strip confirms the kept segment. Missing scenes are highlighted. | `shorts add-clip` |
| 8 | **Assemble & preview** | Clicks *Assemble*: progress per stage (fit, concat, subtitles, mix, banner, thumbnails); built-in player; frame-accurate review notes. | `shorts assemble` |
| 9 | **Upload text** | Sees title, description, hashtags, both thumbnails; copy buttons; marks the video as published (topic log updated). | `youtube.txt`, thumbnails, topic log |

## Cross-cutting UI rules
- **Long tasks run in the worker** with progress events and a Cancel button; the window stays
  responsive. The heavy-job lock queues them; the queue is visible.
- **Every error is actionable** in plain language ("FFmpeg without libass — click to install the
  supported build"), never a stack trace or a command to type.
- **First-run setup is a wizard:** downloads (Python runtime, voices, Whisper model, FFmpeg) with
  sizes, licences and progress; nothing requires a shell.
- **Jobs list** on the home screen: every job with its current step, resumable at any screen.
- Licence reminder for Veo/Gemini output terms is shown once per project and on the upload screen.
