# prism.materials

One model of matter for every trade.

## Matter

A material is a data asset `data/materials/<id>.matter.data.ron` (`type: "Matter"`): an id, a name, a category (`metal`, `wood`, `bone`, `leather`, `cloth`, `food`, `body`, `stone`, `crystal`, `paper`, `pigment`) and eight properties from 0 to 10: density, hardness, toughness, elasticity, work window, corrosion, affinity, purity. `Table` (a resource) holds them all; `Table::props(id)` reads one. Items name their material in the item data.

## Durability

`Factors` is the formula of a made piece: type base x material x work x layers x fit x maker's hand x tool. `material_factor` (toughness of the head, the grip of the haft), `work_factor(quality)`, `hand_factor(attribute, rank)` (0.9 to 1.15, the maker's hand is at most +15%), `tool_factor(left, made)`. `integrity()` is the product, `named()` lists the six factors and `verdict()` says "best: x; weakest: y". The `Maker` resource keeps the attribute and rank of whoever makes the piece now (set it from a script with `materials::set_maker`).

## Wear

`wear::blow(weapon_hardness, target_hardness, heavy, edged)`, `block(damage)`, `worn(damage)` give a `Cost { integrity, edge }`: hitting bone or armour costs more, blocking wears integrity. `rust`, `rot` and `spoil` follow the corrosion of the material and the `Wetness` resource (0 to 1: rain, swamp). `edge_power(edge)` is how much a dull edge still cuts (0.75 to 1) and `edge_word(edge)` the word for it.

## Gobo module `materials`

`ready`, `known`, `name`, `category`, `prop`, `line`, `hand`, `set_maker`, `maker_hand`, `set_wet`, `wet`, `integrity`, `edge_power`, `edge_word`. See `scripts/host.goboi`.

## Use

Add the package, put the matter files under `data/materials`, and keep `prism.inventory` (it keeps the two bars of a piece and the whetstone actions) next to it.
