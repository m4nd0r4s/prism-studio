# Changelog

## 1.10.0
- Item grade (tier): `Meta.tier` 0..7 (Copper, Iron, Bronze, Silver, Gold, Diamond, Emerald, Platinum), saved with the piece, never stacks. It multiplies the blows (x1.6 per tier), the armour (x1.3, the 75% cap stays) and the integrity (x1.5). `tier_name`, `tier_colour`, `tier_mul`, `TIER_POWER/TIER_DEFENSE/TIER_DURABILITY`. The inspect card names the grade and the three multipliers.
- Action `Raise` ("Raise grade", `RAISE_SECONDS` 4 s): a carried "Grade ember" (`EMBER`) is spent to lift the piece one grade up to Platinum. `ember()`, `can_tier`, `why_not_raise`, `raise_action`, `raise(idx)`; Gobo `tier`, `tier_name`, `tier_colour`, `ember_count`, `why_not_raise`, `raise`. The whetstone no longer counts the tier twice.
- The field `places` (`set_field(uid, "places", ...)`, `field(uid, "places")`): the places a map lists, kept in the save. Until now the key was refused, so no map carried its places.
- `uids_of(item)`: the numbers of every reachable piece with that name (written by another session).

## 1.9.0
- Stamped piles: pieces that differ only in their stamp (maker, place, grade, day, with no measures or factors) share a pile when the stamp is the same, so a gift of three loaves is one pile that says who made it. A piece with measures or factors still never stacks. `Meta::is_stamp()`.
- `add_stamped(item, maker, place, grade, day)` host fn: a unique instance with maker and grade (quest rewards, shop stock). Gobo `inventory::add_stamped`.
- `to_strap(idx, strap)` generalises `to_belt`; `to_back(uid)` host fn.

## 1.8.0
- Sheaths: item data gains `holds` (the longest blade a sheath takes, in metres). `Place::Sheathed(uid)`: a blade (a weapon with `cuts` or `bare`, mostly blade: not an axe or a hammer) lies inside a carried sheath, safe in the pack and the hide, goes where the sheath goes (saved as `I<index of the sheath in the list>`), takes the sheath's reach plus `DRAW` (0.4 s) to draw, and is spared the wet (exposure 0.3). Blades added or put away go into the closest free sheath first. Action `Sheathe`; `sheathe(idx)`, `sheath_of`, `holding`, `free_sheath_for`, `length_of`, `sheathable`; Gobo `sheathe(uid)`, `sheathed(uid)`. A sheath (`holds > 0`) cannot go in the Hands strap: it hangs, the blade in it goes to the hands.
- Smell: a piece flagged `smell` (and any raw part of a body that is going off) smells, more as it spoils; the pack keeps most of it in (0.35; base smell 0.5 + 0.9 x wear, times the square root of the count), the belt and the hands leak it, the open hide and the ground all of it. `scents()`, `scent_near`, `rummage` (a creature that came for it eats what smells off a laid hide nobody stands by); Gobo `scent_near/scent_x/scent_z/scent_strength`, `rummage`.
- Fatigue: `load_share(felt)` (0 up to 12 kg, 1 at 34 kg) for the body to tire by what is carried.

## 1.7.0
- Depends on `prism.materials`. Two bars on every piece that breaks: Integrity (points, breaks at zero) and Edge/Finish (`Piece.edge`, 0 to 1, saved as an optional 8th field). `Inventory::bars`, `wear_by(Cost)`, `wield_wear`, `wield_edge`, `edge_word`.
- The factors of a made piece (`Meta.factors`, setter key `factor` as "work=1.12"; `formula()`, `set_formula()`) are saved with it and shown on the inspect card with the maker, the two bars, the verdict ("best: x; weakest: y") and the properties of its material.
- Wear by use: `wield_wear(integrity, edge)` host fn; armour wears by `wear::worn(blow)`.
- Rust and rot by wet (`Inventory.wet`, from the `Wetness` resource): what lies in the open loses its edge or finish by the corrosion of its material; organic things age by corrosion (`spoil`), no more `wear_minute` in item data. Paper is ruined only by wet.
- Whetstone: a carried item named "Whetstone" adds the actions `Sharpen` (edged) and `Polish` (metal, crystal) to a piece below 97% edge; `whet(idx)` restores the edge and takes a little of the maximum (`GRIND_LOSS`). `regrind` for a smith's service. Gobo: `edge`, `integrity`, `set_edge`, `whet_action`, `has_whetstone`, `whet`, `regrind`, `wield_hardness`, `wield_edged`.
- Removed `ItemDef.wear_minute`.

## 1.6.0
- Gobo module: `set_broken(uid, broken)` marks a piece broken (wear 1) or whole, for a repair.

## 1.5.1
- Menu actions `Unroll` and `Roll` for the hide (a carried hide unrolls, a laid one rolls up, a rolled one on the ground unrolls or is picked up).
- Drops land within `DROP_REACH` (2.4 m) of the hero (`within_reach`), so what is dropped can be picked up again with the game's 3 m pick-up reach.

## 1.5.0
- Books that hold pages: item data gains `pages` (how many pages the piece holds, 0 for none) and `steady` (the steadiness it gives to what is written in it). A page is a name and a text kept in the piece's `Meta` (`page=name|text`, saved with the bag).
- A piece with the tag `offhand` (a grimoire, a lantern) can be equipped: it goes to the left hand (strap `Hands` slot 1 when the right holds a weapon), and a weapon does not take it out of the hand unless the weapon needs two hands.
- Gobo module: `held_book()`, `page_limit(item)`, `steady_of(item)`, `pages_of(uid)`, `page_name(uid, i)`, `page_text(uid, i)`, `page_write(uid, name, text)` (the page number, -1 no room, -2 no pages) and `page_tear(uid, i)`.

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
