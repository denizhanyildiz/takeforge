Shape (valid JSON):
{"topic": "...", "title": "...", "title_hashtags": ["#shorts", "#..."],
 "description": "...", "hashtags": ["#shorts", "#howto", "#..."],
 "thumbnail_hook": ["WORD", "WORD", "WORD"],
 "verified_steps": {"method": "...", "steps": ["..."], "tip": "..."},
 "review_changes": ["what you corrected while fact-checking, or empty"],
 "visual_bible": {"object": "one fixed description reused in every veo_prompt"},
 "scenes": [{"narration": "...", "veo_prompt": "..."}],
 "outro": {"narration": "...", "veo_prompt": "..."}}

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
- `title_hashtags`: 2-3 incl. #shorts. `hashtags`: 5-6 lowercase incl. #shorts and #howto.
