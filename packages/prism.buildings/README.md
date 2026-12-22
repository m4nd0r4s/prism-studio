# prism.buildings

Buildings you can tell apart from above. The camera of a city game sees roofs, and roofs all look alike; this package gives each trade a face that reads from there.

## The book

All of it is one JSON file the game hands to `Book::from_json` (Pavio: `assets/data/buildings.json`). A book with a mistake is refused with what is wrong and where.

- `colours`: names for colours (`"rust": "c8583a"`). A piece may also say `#rrggbb`, `$accent` (the kit's accent), or `$wood` / `$stone` (the shell's tokens).
- `shells`: the climate style of a region (`timber`, `stone`, `mud`, `stilts`, `gothic`): `tokens` (the wood and stone colours), `pieces` and `lamps` every dressed building of that region gets (lantern posts, landings). `regions` maps a region id to a shell and `default_shell` catches the rest.
- `symbols`: small pictures (`grid` of characters, `key` from character to colour) for the signs.
- `kits`: one per kind of building (`smithy`, `bakery`, `tavern`...). A kit has an `accent` (the one colour of the trade), `pieces`, a `sign` (symbol, place, size), `smoke` emitters and `lamps`. `extends` takes another kit and changes it (the hall is a tavern with a blue accent).
- `sites`: open-air yards of trades that have no house (a woodcutter's yard): a `Building` without a mesh, dressed like any other.
- `hours`: when "morning" and "working" are.

A piece is `shape` (`box`, `cylinder`, `cone`, `pyramid`, `dome`, `ball`, `prism`, `disc`), `at` and `size` (numbers or expressions over the building's `w`, `d`, `h`, `top` and `roof(x, z)`, the height of the roof at that point), `rot`, `colour`, `look` (`plain`, `glow`, `mist`), `when` (`always`, `day`, `night`, `morning`, `working`) and `mirror` (also on the other side). The front of a building is +z.

A new kind of building is a new kit in the JSON. There is no code to write.

## What it does

`dress` waits for each house's mesh, reads the roof from it, and bakes the shell and the kit into a few meshes of its own (one per hour-gate), parented to the house. `gates` shows them by the clock, `signs` turns the boards to face the camera (`BuildingEye`), `smoke` and `puffs` make the chimney smoke and the oven steam near the player (`BuildingFocus`), and `lamps` lights the point lights within reach, with a flicker.

The game provides: the `Building` component on each house, the `BuildingBook`, `BuildingRegion`, `BuildingClock` (the hour and how night it is) and `BuildingFocus` resources, a `BuildingEye` on the camera, and a material for the parts (`KitPart` says whether one is solid or not).

## Gobo module `buildings`

`kinds`, `has`, `accent`, `symbol`, `shell_of`, `region`, `dressed`, `parts`, `signs`, `emitters`, `lamps`, `puffs`. See `scripts/host.goboi`.
