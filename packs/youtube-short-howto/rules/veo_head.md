veo_prompt (what Gemini/Veo will generate for this scene):
- Two or three short English sentences, max ~60 words: the CONCRETE subject and the exact
  physical ACTION of this step as real-looking motion. The LAST sentence is always the end
  state: "The clip ends with ...".
  Good: "one hand tilts a plain clear glass mason jar of white milk over a black ceramic mug
  of coffee on a marble counter. A thin stream of milk pours from the jar's open mouth into
  the mug. The clip ends with the jar upright on the counter beside the mug."
  Bad: "milk poured into coffee, a spoon holding back the foam then sliding it on top"
  (two tools at once, abstract verb, no hands counted, spoon ends up inside the glass).
- Always name the main subject explicitly every scene (never "it"), with its real look.
- Keep the composition clean - only the described subject. 9:16 vertical friendly framing.
- NO spoken words and NO on-screen text/letters/labels (narration comes from Kokoro; captions
  are burned in later). Ambient/natural sound only.
- Nothing that is not in the verified step; no brand names; faces are never the focus.
- The channel style (settings.json visual_style) and the physics guard (settings.json
  veo_physics) are appended automatically, and every prompt is prefixed with a header saying
  it is ONE separate clip, scene N of M, a single continuous shot of the target length
  (brief.clip_header) - do not repeat them.
- Known failure modes are guarded automatically: `shorts/realism.py` RISK_GUARDS appends a
  mitigation sentence to each scene whose prompt triggers it (hands -> one person only,
  knife -> exactly one knife, bubbles -> a few tiny ones...). New failure seen in a clip ->
  add a RISK_GUARDS entry so every future prompt is protected.
