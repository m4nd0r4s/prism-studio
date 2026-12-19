# prism.forge

A smith's workshop in 3D for `prism.smithing`. Nothing is drawn by the package: it makes the shapes and says where they stand, and the game puts them on its own stage in its own look.

- `shape`: meshes as plain data (`Parts`) in the city's vertex kinds (plain, brick, tile, wood, light), so a game's material gives them the look of its world.
- `tools`: the room, the hearth with its bed of coals, the flame cards (static quads with the flame's uv and seed/height/width in the vertex colour, for a game's flame shader), the bellows, the anvil with its horn, the tub and its water, the grindstone, the tongs, the hammer (flat, cross-peen, straight-peen), the punch, the chalk outline of the piece to reach and a lantern. Centimetres.
- `workpiece`: the bar as a mesh that follows every slice and strip of the sim (so the bar thins, spreads, bends, gets an eye) and glows with its heat.
- `hand`: the player's hand at four stations (1 fire, 2 anvil, 3 tub, 4 stone). Pointer and keys in, the `Forge` of `prism.smithing` worked, `Event`s out (a blow, a dip, grinding) and `Poses` (where the bar, tongs, hammer and punch are). `auto` is a smith for hands-free runs.
- the Gobo module `forge`: the few words of the screen (`station`, `station_name`, `heat`, `grade`, `measure_name`, `measure`, `state`, `hint`, `said`, `confirm`, `confirm_detail`, `charge`).

A game spawns the meshes on a stage whose root is scaled so that one unit is one centimetre, turns the pointer into a point on `Hand::plane()` (a ray against that plane), calls `Hand::step` and moves the things to `Hand::poses`. Sparks and shakes come from the `Event`s.

Needs: `prism.smithing`.

- the aim ring: `Hand::ring()` gives where the hammer lands on the anvil (or the contact point at the stone, the dip point at the tub), its radius, its kind (flat, edge, horn, punch, contact, dip), the swing charge and whether it is on the bar; `tools::aim_quad()` is the unit quad a game paints it on.
