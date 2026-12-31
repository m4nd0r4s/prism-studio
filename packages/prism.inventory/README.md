# prism.inventory

Items as data and the rules of a carried bag. No pictures here: a game draws the bag the way it likes (Pavio draws it as real objects on the ground, in `src/inventory3d.rs`).

## An item

One file per item in `assets/data/items/<id>.item.data.ron` (the extension `item.data.ron` is what the loader claims):

```ron
( version: 1, type: "Item", values: (
    id: "bread", name: "Bread", kind: "food", look: "loaf", colour: "#b87a30", accent: "#d8a050",
    shape: "XX", weight: 0.3, thick: 0.08, hands: 1, back: 0, belt: 1, hip: 1,
    stack: 3, flags: ["smell"],
    text: "Eat it to take the edge off hunger.",
) )
```

- `shape` is rows of `X` and `.` separated by `/`; the item can be rotated in quarter turns.
- `hands`, `back`, `belt`, `hip` say how many of that strap's slots the item takes (0 = it does not go there).
- `flags`: `cuts` and `fragile` (not in the hide), `hard` (bulky ones not in the hide), `bare` (not in the pack), `smell`.
- A name that is not found is looked up again without its first word (a state such as "Burnt"), then falls back to an item named `material`.

## The rules (`prism_inventory::rules`)

`Inventory` holds the `defs` and the `pieces`. A piece sits in a `Place`: `Pack`, `Hide`, `Strap(Strap, at)` or `Ground(x, z)`. `can_place` gives the reason when it refuses ("Something is in the way", "It would cut the hide", "Roll the hide up first", ...). `add` stacks, then the pack, then the straps, then the ground. `access_of` is the seconds to reach a piece (hands 0, hip 0.5, belt 0.7, back 1.4, ground 0.6, hide 0.8, pack 2.2 and a little more for each thing). `speed()` follows the weight carried. `tick(dt)` wears things on the ground and on the hide; a worn-out hide spills what is on it.

The save is text: `dump()` / `restore()`. `Name=n;...` lists also load (kits, rewards). `take_changed()` only reports after a save was read, so the boot never overwrites a save with an empty bag.

## Unique pieces, durability, belt

An instance can carry metadata (`Meta`: custom name, maker, when, place, grade, materials as `name@origin`, seal, notes, durability and charges) and then it never stacks. Items with `durability` wear by use and stay in the bag as `broken` at zero. A belt item (`belt_slots`, worn at the waist) gives 1 to 3 quick slots; with no belt there is 1. `Inventory::actions(idx)` is what the right-click menu offers for a piece, `inspect(idx)` the text of the inspect card.

## Two bars, factors, wear and rust

Every piece that breaks has Integrity (points; zero breaks it, only a repair brings it back) and Edge or Finish (0 to 1; dull is not broken, a whetstone restores it, `Sharpen` for edged pieces and `Polish` for metal and glass). `wear_by(Cost)` takes from both (`prism_materials::wear` has the numbers: a blow, a block, a worn armour). A made piece carries the factors of its durability (`Meta.factors`) and the inspect card tells the maker, the bars and the factors. `Inventory.wet` (0 to 1, from the `Wetness` resource of prism.materials) makes the open rust by the corrosion of the material; the pack protects, the ground exposes. A carried item named "Whetstone" turns on the whet actions; `whet` takes `GRIND_LOSS` of the maximum each time.

## Item grade

`Meta.tier` (0 Copper to 7 Platinum) is a second axis next to quality: each tier multiplies blows by 1.6, armour by 1.3 and integrity by 1.5. A carried "Grade ember" is spent by the `Raise` action to lift a piece one tier (4 s). The tier is saved with the piece, so tiered pieces never stack.

## Gobo module `inventory`

`add`, `take`, `count`, `has`, `total`, `weight`, `speed`, `access`, `wear_use`, `kind`, `text`, `ready`, `changed`, `dump`, `restore`, `give_list`, `clear`. See `scripts/host.goboi`.

## Use

Add `"prism.inventory"` to `[packages]`, add the plugin from the package crate, put items under `assets/data/items/`. Folder default: `data/items` (`ItemsFolder` resource to change it).
