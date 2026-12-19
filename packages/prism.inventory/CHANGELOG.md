# Changelog

## 1.4.0
- Gobo module: `uid_on(place)` (the first piece worn or hung on a place, 0 when none) and `material_of(uid)` (the material of the blade, or of the first part, or of the kind). An engraved seal kept in `seal` as "what it says|capacity|text" shows as "Engraved: ..." and "Stored light N of M" on the inspect card (the light is `charges`).

## 1.3.0
- A made piece can carry `parts` (the material of each part: "blade=iron") and `measures` (what was measured on it: "length=0.95", "weight=1.35"). `Meta::set("part"|"measure", ...)`, `Meta::part(name)`, `Meta::measure(name)`, saved with the bag, shown on the inspect card. A measured `weight` is what the piece weighs.
- Gobo module: `measure(uid, name)`, `wielded()` (the weapon in the hands, broken or not); `field` also reads `parts`, `measure:<name>` and `part:<name>`.
- `equip` of a weapon puts the weapon already in the hands away first (onto the belt, else into the pack): weapons can be swapped.

## 1.2.0
- The generic item model: item data gains `tags`, `material`, `durability` (points, 0 = does not wear by use), `belt_slots` (1 to 3, for a belt item), `defense` (the share of a blow a worn piece keeps off) and `charges`.
- Unique instances: a piece can carry `Meta` (custom name, maker, when, where, quality grade, materials with their origin, engraved seal, history notes, durability and charges). A piece with metadata never stacks. It is saved with the bag (`name|count|rot|place|wear|meta|broken`; older saves still read).
- Durability: a worn-out piece that wears out by use is `broken` and stays (repair is for a trade), `wield_hit` and `armour_hit` wear the weapon in the hands and the armour worn, `defense()` sums what is worn.
- The right-click menu: `Action` (Eat, Drink, Use, Read, Equip, Unequip, Belt, Drop, PickUp, Inspect) and `Inventory::actions(idx)` by kind, `inspect(idx)` for the lines of the card.
- Belt quick slots: `Worn::Waist` holds a belt; the belt strap has 1 slot with none and the belt's `belt_slots` with one; the belt cannot come off while those slots hold things.
- Gobo module: `add_unique`, `lay`, `set_field`, `field`, `uid_of`, `shown`, `name_of`, `consume`, `access_uid`, `has_tag`, `belt_slots`, `belt_item`, `belt_label`, `belt_uid`, `equip`, `unequip`, `to_belt`, `wield_hit`, `wield_broken`, `armour_cut`, `armour_hit`, `ground_near`, `pick_up_near`, `pick_up_why`, `place_of`, `set_wear`, `stacks`, `loaded`.
- `inventory::speed_felt(felt)`: the walking pace with the load seen by a back that feels it `felt` times (below 1 for a strong back); `speed()` is `speed_felt(1.0)`.
- `inventory::wear(item)`: how worn the most worn piece of an item is (0 as new, 1 about to break), for what shows its wear in use (a scroll).

## 1.1.0
- Worn things: `Worn` places on the body (head, chest, arms, legs), one thing in each, `wear` and `gear` in the item data, access times, saved with the bag.

## 1.0.0
- Items as data assets (`*.item.data.ron`), the `Inventory` resource and its rules (shaped grids, strap slots, stacks, weight, wear, access times, the rolled hide), the `inventory` Gobo module and the plugin that loads the items folder and keeps the save text.
