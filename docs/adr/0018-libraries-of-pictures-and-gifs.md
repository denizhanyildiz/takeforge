# Libraries of pictures and GIFs

Status: Accepted (2026-12-31)

## Context
A channel also posts pictures and short loops. The way of a video (script, checks, cast, voice,
clips) does not fit them, and a library held videos only (ADR-0017).

## Decision
- A library is for videos, pictures or GIFs. The kind is chosen when it is made and stays. In
  `channels.json` one without `kind` is for videos, so files from before stay as they are.
- A picture has three steps: Idea, Drawing, Save. A GIF has Idea, Animation, Save.
- The user's own CLI draws it as one SVG (`rules/picture.md`), the way it draws a scene: no picture
  service, no key, no new cost. The window checks the drawing, paints it without running anything the
  model wrote, and the core keeps a PNG; the worker turns the frames of a GIF into one that loops.
- Each is a folder in `pictures/` in the engine folder, next to the videos' `output/`, never inside
  it: nothing that works on videos meets one. Its name has seconds in its time, so the token ledger,
  which knows videos and pictures by folder name, cannot mix them up.
- Every drawing is kept as a numbered version. The chosen one is shown, saved and changed.
- A library that has pictures cannot be deleted, unlike one of videos, whose videos have a first
  library to go to. A channel with pictures cannot be deleted either.
- The Dashboard counts them with the videos of their channel.

## Consequences
- The pictures are drawings, not photos. A photo needs a model that makes images, which is paid or
  runs on the user's computer (see TF-00093).
- A picture needs no media tools; a GIF needs FFmpeg from them.
- The conversation does not work on pictures, and they are not checked for repeated ideas.
- An older version of the app shows these libraries as empty ones for videos, and forgets their kind
  when it saves the channel.
