Shot spec - every clip pins down ALL of these (who fills it in brackets):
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
13. Sound / text             no speech, no on-screen text, ambient only [code]
