# Models are written to in English

Status: Accepted (2026-12-29)

## Context
Users write in the app's five languages. The rules in the pack are English, and models follow them
better, and video models only work well, when the rest of the prompt is English too.

## Decision
- Text a user types for a model is translated to English by the small model chosen in Settings →
  Writing helper (default Claude Haiku through the user's own Claude Code), in one place:
  `english.rs`. Text that is English already is recognised without a call.
- In the conversation the Translate button shows the English first; otherwise the message is
  translated when it is sent. The English is what the transcript keeps, with the user's words.
- When the small model cannot answer, the conversation's own model and then the writer translate. When
  none can, the message or the run stops with the reason; nothing untranslated is sent.
- The cast screen (TF-00207) shows names and looks in the app's language, translated once and kept in
  `cast-words.json`. A look left as it was keeps its English; a typed one is always translated, and
  its grammar corrected, before it is saved. A Translate button at each box shows the English first.
- Exceptions, where no model of ours reads the text: the prompt to copy into another chat app, and
  looks typed by hand. There the user's words can stay when nothing can translate; on the cast screen
  the user says so with a button. The same goes for the presenter's hands and place in Settings, and
  for an answer to a question of the conversation's model.
- Answers and topic ideas come in the app's language. The language of a video does not change: its
  script is written, and sent for checks, in that language.

## Consequences
- A message in another language takes some seconds and a few tokens more; the ledger counts them as
  "Translation".
- The topic is translated once per video and kept in `english.json` beside its `scenario.json`.
