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
