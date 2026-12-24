"""Scenario writing rules and Veo prompt guide for the manager (Claude).

These used to be automated Qwen system prompts. Since Claude now writes the scenario, these
texts are both the rules Claude follows and the guidance embedded in the production brief
(BRIEF.md). The channel's most critical rule is ACCURACY; it is repeated in every block."""

ACCURACY_RULES = """Accuracy rules (most important):
- Describe only the standard, widely used method that actually works in real life.
- Never invent tricks, shortcuts or steps you are not sure about.
- Never exaggerate time or results (no "in 3 seconds", "100% mess-free", "instantly").
- Do not claim it is "mess-free", "no mess", "no-mess", "without mess", "perfect", "foolproof", "easy" or call it a "hack", in titles, narration OR description.
- If a step needs a tool (knife, spoon, bowl...), name it.
- Include a short safety note only if there is a real risk (sharp knife, hot water, etc.)."""

from .slop import banned_phrases_text

VOICE_RULES = """Narration voice (written for a real person, NOT an AI narrator):
- A warm, slightly opinionated home-kitchen host talking to a friend. Confident, down-to-earth.
- Use contractions ("you'll", "it's") and VARY sentence length. Never three identical short
  "Do X. Do Y. Done." lines in a row - that staccato is the #1 AI tell.
- One small concrete sensory detail that a real person would mention (a sound, look, feel,
  smell, or cue like "until it smells nutty") - as long as it adds no new step, tool or claim.
- BANNED robotic openers - never start the hook with these or any close variant: "People/Most
  people/Everyone/Nobody/We all...", any "<someone> think(s)/believe(s)..." construction,
  "Did you know...", "Here's how...", "Ever wondered...", "It's easier than you think",
  "Stop doing X wrong", "In this video". Start with a concrete action, object, number or
  observation. Find a fresh, specific first line every time.
- No more than one "!", no emoji, no em-dash chains, no ALL-CAPS title words, at most 6
  hashtags (3 in the title). Mix short and long sentences; never 3 very short ones in a row.
- BANNED AI-tell phrases (shorts/slop.py SLOP_PHRASES; `shorts prepare` stops on them):
""" + banned_phrases_text()

# Claude scenario.json'u bu şemaya ve bu kurallara göre yazar.
SCENARIO_GUIDE = f"""Write scenario.json for one vertical (9:16) How-to Short.

{ACCURACY_RULES}

{VOICE_RULES}

Shape (valid JSON):
{{"topic": "...", "title": "...", "title_hashtags": ["#shorts", "#..."],
 "description": "...", "hashtags": ["#shorts", "#howto", "#..."],
 "thumbnail_hook": ["WORD", "WORD", "WORD"],
 "verified_steps": {{"method": "...", "steps": ["..."], "tip": "..."}},
 "review_changes": ["what you corrected while fact-checking, or empty"],
 "visual_bible": {{"object": "one fixed description reused in every veo_prompt"}},
 "scenes": [{{"narration": "...", "veo_prompt": "..."}}],
 "outro": {{"narration": "...", "veo_prompt": "..."}}}}

Rules:
- First VERIFY the method (standard, correct steps in order); put it in `verified_steps`.
- Total narration 90-130 words (~35-50 s spoken). Scene 1 = hook (fresh, specific, honest,
  no banned opener). Then one scene per verified step, in order. Last scene = the useful TIP,
  said naturally - NOT a call to action.
- HARD RULE: "like", "subscribe", "follow", "channel" appear ONLY in `outro.narration`, never
  in a scene. `outro.narration` = 8-16 words that warmly thank the viewer and ask them to LIKE
  and SUBSCRIBE, tied to the topic; original wording (don't copy the last scene); no hype.
- `title`: under 60 chars, starts with "How to", plain and honest (no claim words).
- `thumbnail_hook`: 2-3 short UPPERCASE words (ideally the key action verbs), no hype.
- `title_hashtags`: 2-3 incl. #shorts. `hashtags`: 5-6 lowercase incl. #shorts and #howto."""

# Each scene's `veo_prompt` is written by this guide -> handed to Veo in BRIEF.md.
# It is deliberately explicit and checklist-shaped so that ANY scenario writer (Claude today,
# a local LLM later) produces prompts that video models render without impossible physics.
# `script.lint_veo_prompt` machine-checks the most common violations.
REALISM_RULES = """Physical realism rules (video models break physics when a prompt is vague
or overloaded - e.g. a spoon passing through a glass jar wall, a third hand, a lid melting):
1. ONE simple action per clip. A clip is 6-8 s: one verb, at most one short follow-up
   ("then") with the SAME object. Never "X while Y" with two moving tools/objects at once.
   If a real step has two simultaneous actions, show only the simplest true part of it.
2. Spell out the spatial setup: what is where, which hand holds what, where contact happens
   ("one hand tilts the jar over the mug; the jar's rim is just above the mug").
3. Count hands explicitly: "one hand", "two hands", or no hands at all. Never plain "hands".
   Never give the clip more held objects than it has hands.
4. Tools and utensils never pass through containers: a spoon/knife touches only open
   surfaces (the top of the liquid, the rim, inside an OPEN mouth). Say it explicitly
   ("the spoon dips in through the open top of the mug").
5. Liquids: name the source, the stream and the destination. They leave a container only
   through its open mouth, fall downward, and land inside the target. Keep fill levels sane.
6. Use the SAME words for a recurring object in every scene (copy them from `visual_bible`),
   so the jar/mug/tool does not change shape, colour or size between clips.
7. Props with print attract garbled AI text: say "plain unlabeled" for cartons, bottles,
   jars, boxes and packaging. No brands.
8. Slow, steady motion and a calm camera (static or slow push-in). No fast whips, no
   morphing/transforming, nothing appearing or disappearing, no time-lapse unless needed.
9. Describe the END state of the clip (what is visible when it stops), so the model knows
   where the action finishes.
10. ONE person only. When hands appear, state what EACH hand does ("one hand holds the
   knife, the other hand steadies the tomato") or that the other hand stays out of frame.
   An undescribed free hand makes the model invent a second person / a second tool.
   Who the hands belong to is fixed channel-wide (settings.json hands_description: a young woman's
   hands, cream knit sleeves) and appended automatically - write just "one hand"/"two hands".
11. Subtle real effects (bubbles, steam, smoke, sizzle, rising, melting) get exaggerated:
   ask for "a few tiny bubbles", "faint steam", "slowly", or don't make them the subject.
12. Concrete physical verbs only (pour, tilt, screw, shake, spoon, cut). Avoid abstract ones
   the model must invent motion for ("slide the foam", "fold in", "tuck", "work it")."""

# Everything a video model needs to be told. Whatever a prompt leaves open, the model invents -
# and it invents differently in every clip (a man's hand in one scene, a woman's in the next;
# a marble counter, then wood). For a product, nothing may be left to chance: each field is
# either written by the scenario author or filled by the code from a fixed default.
SHOT_SPEC = """Shot spec - every clip pins down ALL of these (who fills it in brackets):
 1. Length + standalone      "ONE separate clip, scene N of M, exactly X s, no cuts" [code: clip_header]
 2. Who                      whose hands, skin, nails, sleeves, jewellery  [code: hands_description /
                             visual_bible.hands]
 3. Where                    the room, counter/table material, backdrop, light direction and
                             time of day  [visual_bible.setting, else code: set_description]
 4. What                     every object with its fixed look and COUNT ("one", "three")
                             [writer, from visual_bible]
 5. Start state              what is already in frame and how full/cut/closed it is [writer]
 6. Action                   ONE physical action, which hand does what [writer]
 7. End state                what the frame shows when the clip stops [writer]
 8. Camera                   shot size, angle, height, movement ("close-up, 45 degrees above
                             the counter, static")  [writer, else code: default_camera]
 9. Framing                  key action centred, nothing important cut off [code]
10. Known failure modes      [code: realism.RISK_GUARDS]
11. Look                     photoreal style, colour, depth of field [code: visual_style]
12. Physics invariants       [code: veo_physics]
13. Sound / text             no speech, no on-screen text, ambient only [code]"""

VEO_PROMPT_GUIDE = f"""veo_prompt (what Gemini/Veo will generate for this scene):
- Two or three short English sentences, max ~60 words: the CONCRETE subject and the exact
  physical ACTION of this step as real-looking motion, plus the end state.
  Good: "one hand tilts a plain clear glass mason jar of white milk over a black ceramic mug
  of coffee on a marble counter. A thin stream of milk pours from the jar's open mouth into
  the mug. The jar ends upright on the counter beside the mug."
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

{REALISM_RULES}

{SHOT_SPEC}

`visual_bible` (optional but recommended, top level of scenario.json): a map of every object
that appears in 2+ scenes to ONE fixed description, e.g.
{{"jar": "a plain clear glass mason jar with a silver screw lid",
  "mug": "a matte black ceramic mug",
  "setting": "a bright modern home kitchen with a white marble countertop, white tiled
              backsplash and soft morning daylight from a window on the left"}}.
Reuse those exact words inside each veo_prompt. `setting` (and optional `hands`) are
injected automatically into every scene - do not repeat them in the prompts."""
