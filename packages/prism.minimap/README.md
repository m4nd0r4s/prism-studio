# Minimap

A round map in pixel art that turns with the camera. It is drawn on the CPU, so it needs no shader.

1. In a UI document, give a panel the component `Minimap` (`texels`: the size of the drawing, `reach`: metres to the rim) and a size that is a multiple of `texels`.
2. In a prefab, give whatever should show the component `MapPin` (`look`: `Person`, `Foe` or `Place`).
3. In Rust, fill the resources: `MapPicture` once (the ground from above, `rectangle` paints houses), `MapView` every frame (who is in the middle, the turn of the camera). `MapDots` (a crowd) and `MapGuide.route` (the way through the streets) are optional.

From Gobo:

```gobo
minimap::goal(place)            // far away, the mark waits on the rim and points there
minimap::distance()             // metres left, along the route when there is one
minimap::clear_goal()
minimap::reach(200.0)           // a wider map
minimap::show_pin(self.entity, false)
```

## Places that are learned

A map can learn the places of a world as the player gets to know them. Add them once (a game does it in Rust, `MapPlaces::add`, or a script):

```gobo
minimap::place_add("smithy.3", "Smithy", "smithy", door, 14.0)   // id, name on hover, kind (also the icon), where, metres that count as a visit
minimap::place_hear("smithy.3")      // somebody told of it: faded on the map until it is visited
minimap::place_visit("smithy.3")     // walking up to a place does this by itself
minimap::place_nearest("bakery", hero)   // the id of the closest bakery
save::set_string("places", minimap::places_save())   // what is known, as text; `places_load` brings it back, before or after `place_add`
minimap::places_version()            // goes up when something was learned: save then
```

Kinds with an icon of their own: `smithy`, `bakery`, `tavern`, `market`, `archive`, `temple`, `healing`, `guard`, `master`; any other word draws a flag.
A `Minimap` with `hover: true` (a big map) finds the place under the pointer: `minimap::hover_name()`, `hover_state()` and `hover_at()` (where its icon is on the screen, for a tooltip). `minimap::pointer_at(x, y)` stands in for the mouse (-0.5 to 0.5 across the map) in tests.

## A map that starts blank

```gobo
minimap::fog(true)              // the ground shows only where the player sees, has seen, or a sheet draws it; the rest is paper
minimap::eye(25.0)              // metres the player sees round them
save::set_string("known", minimap::known_save())    // squares of 8 m, as text (a few KB); `known_load` brings it back, before the ground exists too
minimap::known_version()        // goes up when a square is learned: save then
minimap::fix_area("smithy.0", at, 60.0, shift)      // a sheet in the bag draws 60 m round a place, `shift` metres off where it lies; `fix_drop`, `fix_clear`
minimap::ground_at(point)       // 0 paper, 1 seen, 2 drawn by a sheet
```

What was seen never fades. Seen ground always shows true; a sheet fills only what is still paper.
