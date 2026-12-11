# Performance rules (hard requirements)

Takeforge must never hold memory or CPU it is not using. Every PR is reviewed against this list.

## Budgets
| State | Budget |
|---|---|
| Idle app (window open, no job) | < 100 MB RSS total, ~0 % CPU |
| Text-only recipe run (cloud model) | < 150 MB RSS for the app; no child processes |
| Media step | app + one Python worker; worker exits ≤ 60 s after its last request |
| Installer | < 20 MB (runtime pieces are fetched on first use) |

## Rules
1. **Nothing heavy is resident by default.** Python worker, MCP servers, local LLM models and
   FFmpeg start on demand and stop on an idle timeout. No warm pools.
2. **One heavy job at a time.** `core::scheduler::HeavyJobLock` serialises LLM inference, STT, TTS,
   and video work; before a media step, ask a local LLM runtime to unload its model.
3. **Stream, don't buffer.** Media goes file-to-file through FFmpeg; never load whole videos or
   audio into memory. LLM output is streamed to the UI.
4. **Bounded everything.** Channels, caches and logs have explicit caps (size and/or TTL).
   No unbounded `Vec`/`HashMap` growth keyed by user input.
5. **No polling.** Use events (Tauri events, process exit, file-system notifications).
6. **UI:** no heavy component libraries, virtualise long lists, lazy-load routes, no hidden
   offscreen windows.
7. **Measure.** A perf regression in RSS or startup time is a bug. Record numbers in PRs that touch
   hot paths.
