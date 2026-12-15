# Array tool

Copies of the selected entity (or prefab instance) in a **grid**, around a **circle** or an
**arc**, or along a **path**.

## Use

1. Select an entity (or a prefab instance) in the Hierarchy or the viewport.
2. **Tools > Array…** (or the palette, *Array…*, or **Cmd/Ctrl+Alt+A**). The *Array* panel opens
   and the viewport shows the copies: the entity itself in orange (the first cell), the copies
   in cyan, and a grey line they follow.
3. Choose the layout and set the numbers. *Plane* is the plane the layout is drawn on (XY for
   2D-style games, XZ for the ground).
4. **Apply** makes the copies as **one undo step** (*Edit > Undo*, the History panel). **Cancel**
   closes the panel and changes nothing.

| Layout | Numbers |
|---|---|
| Grid | rows, columns, spacing X and Y (a negative spacing goes the other way) |
| Circle | copies, radius, where the entity is on the circle (*Start*, degrees) |
| Arc | the same, and *Sweep*: how far round it goes |
| Path | copies spaced evenly along a polyline from the entity; **Click to add** puts a point where you click on the ground, **Clear** removes them |

**Names, ids and numbering.** The entity becomes the first cell and the copies follow it as
siblings: `Enemy 1.1`, `Enemy 1.2` … for a grid, `Enemy 3` for the others; ids are `enemy_1_2`.
*Name* sets the shared name (empty: the entity's own, without its trailing number).
*Numbered field* (`Component.field`, for example `Enemy.col`) writes the column, the row or the
index of each copy into that field (an override of a prefab's field, or the field of a plain
entity); *First column* and *First row* shift the numbers.

## Migrating from the built-in tool

Until Studio K5 the Array tool was built into the Studio (*Edit > Array…*, the Hierarchy row menu,
a viewport toolbar button). It is this package now, so install it from the Marketplace and use **Tools > Array…**. Same layouts, names and ids,
same result byte for byte (the tests compare the scene text), same one undo step; the numbers are
sliders now, the panel is a dock tab, and the defaults are the old ones.

## Permissions

None. It edits the open scene through the document manager and nothing else.

## Limits

* The preview and the edit use the entity's own translation: an entity inside a rotated parent
  previews at the wrong place (the copies are right).
* Path clicks land on the ground plane (`y = 0`) and switch the plane to XZ.
