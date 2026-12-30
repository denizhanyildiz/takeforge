# Every video belongs to a channel

Status: Accepted (2026-12-29)

## Context
Scripts were written for one imagined channel: a home-kitchen how-to host. The same topic has to give
a different video on a channel that explains science than on one that teaches cooking.

## Decision
- A channel has a name, a purpose, an audience, a style and a language. The first one is asked for
  before anything else (`Welcome`); there is always at least one.
- `channels.json` in the engine folder holds them, so they move with the videos. A video names its
  channel in `channel.json` in its folder; one without it belongs to the first channel. No file of a
  video is moved or changed.
- The Library, the rail, topic ideas and the check for repeated topics look at one channel. Two
  channels may make the same topic; the topic log keeps the channel's id.
- The writer, the reviewer and the fact checker get `rules/channel.md` with the channel filled in,
  after the other rules (`Pack::for_channel`). A channel that does not teach tasks gets facts instead
  of steps in `verified_steps`, and #howto is no longer put in by code.
- What the user said about the channel is always in view, with a button to change it: in the Library,
  in New video (where another channel can be chosen) and on the Topic step of a video.
- Voice, hands, place and the models stay settings of the app, the same for every channel.

- A channel can have several libraries (TF-00205). The first always exists and is shown as "Videos";
  the others are listed in `channels.json` and a video names its own in `channel.json`. A video that
  names none, or one that was deleted, is in the first, so deleting a library never loses a video.
  The menu on the left shows every channel with its libraries.

## Consequences
- A changed channel changes the prompts, so cached answers are not reused.
- Purpose, audience and style are translated once and kept in `channels.json` (ADR-0016).
- A channel with videos cannot be deleted; its videos go first.
- `channels.prev.json` holds the channels before the last change. When `channels.json` is damaged the
  library says so, still lists every video, and offers Repair: it brings that copy back, or lets the
  user describe the channels again, and keeps the damaged file. Never without asking, because the
  last change is lost (TF-00211, TF-00212).
- Libraries of pictures and GIFs: ADR-0018.
