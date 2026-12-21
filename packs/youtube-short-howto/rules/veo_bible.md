`visual_bible` (optional but recommended, top level of scenario.json): a map of every object
that appears in 2+ scenes to ONE fixed description, e.g.
{"jar": "a plain clear glass mason jar with a silver screw lid",
  "mug": "a matte black ceramic mug",
  "setting": "a bright modern home kitchen with a white marble countertop, white tiled
              backsplash and soft morning daylight from a window on the left"}.
Reuse those exact words inside each veo_prompt. `setting` (and optional `hands`) are
injected automatically into every scene - do not repeat them in the prompts.
