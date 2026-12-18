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
nameplate::status(self.entity, "ui/ico/poison.png", left / total, colour)    // an icon after the grade, ring = time left (1 to 0)
nameplate::clear_statuses(self.entity)                                       // at once (it fell)
```

Also `nameplate::popup(at, "text", colour, size)`: a line that rises from a point and fades (damage numbers, gains).

Status icons (`status`) are pictures of 12 by 12 pixels from the game's assets, drawn after the grade (second line of the plate) in a ring that empties as the time runs out and blinks in the last quarter. Ask again every frame (or at least every 0.3 s) while the status lasts: icons keep their order and one not asked for any more goes away by itself. A plate with icons always shows.

The plate shows when the health is below full, when it was pulsed, or when it is within `within` metres of the focus (12 by default). It is drawn over the first `Camera3d` and placed by screen fraction, so it follows any window size and any render scale.

The game's default font is used, so a game with a pixel font gets pixel plates.

## Layout

Three lines of one width (at least 84 px, the width of the bar): the name and level; the grade (gem and word) with the status icons after it; the bar. Lines stand at the left edge; insert `NameplateStyle { centered: true }` to centre them. The plate's bottom middle stands at the entity's anchor.
