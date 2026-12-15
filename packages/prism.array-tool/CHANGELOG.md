# Changelog

## 1.1.0

* **Replaces the built-in Array tool**, which is gone from the Studio (Edit > Array, the Hierarchy
  row menu entry and the viewport toolbar button). Open it with **Tools > Array…**, the palette
  (*Array…*) or **Cmd/Ctrl+Alt+A**; the viewport toolbar has an *Array* button while the extension
  is on.
* Full parity with the former tool: its defaults (3 x 4, spacing 1.2 / -0.9, 8 copies, radius 3,
  start 90, sweep 180), the panel title with the entity's name, **Cancel** and **Apply** (the panel
  and the tool close when either ends), the path's *Click to add / Done* switch and *Clear*, a first
  point when a path starts, guides between the copies, and the same messages for "nothing selected",
  "an entity inside a prefab" and a malformed *Numbered field*.
* A path mode test next to the grid, circle and arc tests: the extension and the reference maths
  give the same scene text and one undo step.

## 1.0.0

* The array tool as an editor extension: grid, circle, arc and path layouts, names, ids, a numbered
  field, a live preview, one undo step.
