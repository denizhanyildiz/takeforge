Physical realism rules (video models break physics when a prompt is vague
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
   the model must invent motion for ("slide the foam", "fold in", "tuck", "work it").
