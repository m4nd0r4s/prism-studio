# prism.nameplate

A small plate over a creature: a gem and a tag in a colour of your choice (a grade, a rank, a faction), a level, and a health bar with a pale trail that shows the last blow.

Add `Nameplate { height: 2.2 }` to a prefab (height in metres above the origin), then from a script:

```gobo
use nameplate

nameplate::describe(self.entity, 3, "Copper", Vec3::new(0.85, 0.47, 0.27))   // level, tag, colour
nameplate::health(self.entity, 0.6)                                          // 0 to 1
nameplate::pulse(self.entity)                                                // counts as picked for a few seconds
nameplate::show(self.entity, false)                                          // dead: no plate
nameplate::focus(player_position)                                            // once a frame
```

Also `nameplate::popup(at, "text", colour, size)`: a line that rises from a point and fades (damage numbers, gains).

The plate shows when the health is below full, when it was pulsed, or when it is within `within` metres of the focus (12 by default). It is drawn over the first `Camera3d` and placed by screen fraction, so it follows any window size and any render scale.

The game's default font is used, so a game with a pixel font gets pixel plates.
