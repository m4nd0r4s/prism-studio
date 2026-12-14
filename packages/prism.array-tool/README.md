# Array tool

Copies of the selected entity (or prefab instance) in a **grid**, around a **circle** or an
**arc**, or along a **path**. Open it with **Tools > Array…** or the palette (*Array…*), set the
numbers in the panel, see the copies in the viewport, press **Apply**: one undo step.

This is the Studio's I9 array tool written as an editor extension (`docs/extensions.md`): the same
layout maths, the same names (`Enemy 2.3`), ids (`enemy_1_2`) and numbered field (`Enemy.col`), and
a test that holds the two to the same result. The built-in tool stays in the Studio as the
fallback; the extension is the one to extend.

Differences from the built-in tool: clicks that add path points land on the ground plane (`y = 0`)
and are used with the XZ plane; the panel is a dock tab rather than a floating card.

Permissions: none. It edits the open scene through the document manager and nothing else.
