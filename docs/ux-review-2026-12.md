# UX review of the Studio (2026-12-15)

Method: a release build (15 December, 16:37) was opened on a copy of Volley and driven by hand, plus the screenshots of the scripted checks. Play running, the command palette's own layout, the Game tab when stopped and the debugger while attached were not reviewed in this pass.

## Broken

| # | Screen | Problem | Fix |
|---|---|---|---|
| B1 | Viewport | Fly (RMB + WASD) stops after a click in any text field: the field keeps the focus and `viewport/mod.rs::keys` returns early | A press in the viewport takes the focus. Sent to the F2 session |
| B2 | Welcome | The page did not scroll in a small window (reported by the user) | Sent to the F2 session |
| B3 | Problems | The bottom tab only says "Problems are listed in the right dock's Problems page until the zone is retired" (`dock.rs:912`) | One real Problems panel: errors and warnings from build, scripts, assets and shaders, click to open. Merge the separate Errors tab into it |
| B4 | Settings | Esc did not close it; it covers Properties and other panels; it overflows a narrow window | Own window, see P3 |
| B5 | Assets | A stray `92.000` (probably the thumbnail size field) floats beside the view buttons; the search placeholder runs under the `/` key hint; the New buttons are cut at the right | See P2 |
| B6 | Narrow window | At half a screen, the centre shrinks to a thin column while both side docks keep their width; file tabs stack vertically; bottom tabs draw over Properties | Docks collapse before the centre goes under 480 px; tabs scroll and get an overflow menu; panels clip |
| B7 | Right dock | A fourth tab (History) is cut at the edge and cannot be read | Tab overflow menu |
| B8 | UI editor | In the inspector, rows overlap: Wrap over Justify, Align over Gap, Height over Min width, Padding over Margin | Rows take the height of their content |
| B9 | Material and graph documents | "Show in Materials" / "Show in Nodes" sits in a tall empty block (seen in a narrow window) | One-line bar |
| B10 | Pixel inspector | Prism's debug "Pixel" card opened over the Hierarchy during the test and stayed. The trigger is not known | Off in the Studio unless asked for from the Show menu |
| B11 | Dungeon tool | Its preview stayed over the scene while other panels were in front, with "Preview in the viewport" shown as off | The preview follows the active tool and the toggle |
| B12 | Tour | The text "Help ▸ Take the tour" shows a missing-glyph box | Use an icon or plain text |

## Weak

| Screen | Problem |
|---|---|
| Viewport bar | Two rows, almost full width, with a label on every tool. Camera, shading and overlays wrap under the tools. The Array/Dungeon buttons cover the status text |
| Pack panels (Array, Dungeon, Collision layers) | Choices drawn as a vertical list with a full-width green bar, fields not aligned, monospace titles. The layers matrix is text: `[x]`, `. x .` |
| Assets | Four rows of type chips and one row of New buttons leave little room for thumbnails in the side dock |
| Marketplace | Every tag is shown before the first package; the Installed badge covers text; descriptions are cut |
| Properties | Numbers are cut (`0.00(`, `-6.0(`); raw names (`Quad 0`, `Gem 3`, `DynamicMaterial3d`, `["Enemy"]`); coloured dots with no explanation |
| Settings | It is Prism's inspector page: "Zone width", "Toggle NaN detector", "Open panel: Compute". Nothing about the project or the packs |
| Console | Play is repeated from the top bar; filters that are all on look like six buttons |
| Profiler, REPL, Debugger | Disabled buttons and loose text when no game runs. No button to start one from there |
| Style editor | Controls use the left part, the rest is empty |
| Input editor | All gamepad buttons are listed as loose words; error toasts cover the form |
| Toasts | Bottom left, over the Assets panel |
| Colours | Green marks selection, primary action, active tab and prefab instances; purple marks scrollbars, filters and dots; yellow marks Prism's panels |
| Names | Tabs show `arena.scene.ron` cut as `aren...ene.ron`; several asset kinds share the sliders icon |
| Export | Good base. It repeats the version line twice and lives in a narrow dock |

## Proposal

**P1. Viewport bar: one row, icons, two groups**
- Left: Select, Move, Rotate, Scale, then the tool of a pack when there is one, then World/Local and a Snap magnet. Labels and keys in tooltips.
- Snap steps open from the magnet (right click or arrow).
- Right: shading and **Show**. Show lists grid, icons, cameras, lights, and each pack's layers (Colliders, Sensors). `G` hides everything.
- Projection moves to a small axis gizmo in the corner, with Frame on `F`.
- Navigation help shows while RMB is held and the first few times, then goes away.
- Below 600 px, the right group folds into one menu.

**P2. Layout and assets**
- Default: Hierarchy left, Scene/Game centre, Properties right, Assets at the bottom as the open tab, full width.
- Assets: one row with New ▾, the path, search, Type ▾ and the thumbnail slider.
- Game, when stopped, shows the scene's camera with a "Preview" label.

**P3. Settings window**
- Tree with search; Editor and Project kept apart; one generated page per pack.
- Each option has a description, a modified mark, reset, and undo.
- Prism's debug options move to a Developer page.

**P4. Packs use Studio widgets**
- A pack declares fields; the Studio draws them: segmented control up to four choices, dropdown above that, aligned labels, steps and units.
- A real checkbox matrix widget.
- Tool options in Properties, with Apply and Cancel at the bottom.
- Marketplace as a wide document tab: categories at the left, cards, and a detail page.

**P5. One visual system**
- Green: primary action and active state. Selection: a neutral blue-grey. Prefab instance: an icon and a blue name. Grey scrollbars. Yellow only for warnings. The Prism panels take the Studio theme; what the Studio cannot restyle becomes a Prism ask.
- One row height, one label column, numbers without useless zeros.
- Friendly names for fields and files; the full name in the tooltip. One icon per asset kind.
- Empty states say what to do and have the button to do it.
- Toasts at the bottom right, above the status bar; "Project opened" is dropped.

## Sessions

1. **UX1**: B3, B5-B7, B10-B12, P1, P2.
2. **UX2**: P5 and the field widgets, B8, B9, Properties, Console, Profiler, editors.
3. **UX3**: B4, P3, P4, Marketplace, conversion of Array, Dungeon, Tile map and Rapier.

Each session takes pictures of every screen at 1728x985 and at 864x985 and looks at them. The scripted check also asserts that no text or panel overlaps or leaves its container.

## UX1a status (2026-12-15)

Done: P1 (the viewport bar, the axis gizmo, Show, the packs' tools), B10 (the Pixel card is off unless Show > Developer asks for it; the cause is Prism's click handler firing on any click that hits no widget, so the Studio keeps `PixelCardState.open` shut) and B11 (the Dungeon toggles read `on:`, the renderer now also reads `value:`; a tool's preview goes with its panel). Pictures in `docs/img/ux1a/`; scenario `vpbar`. B3, B5-B7 and B12 are UX1b.

## UX1b status (2026-12-15)

Done: **B5** (one Assets row: New, path, search, Type, view switch and thumbnail slider; no stray number, placeholder shortens when the field is narrow), **B6** (side docks shrink, then fold away before the centre goes under 480 px and come back when there is room, without touching the saved sizes or the open state; file tabs are one row; panels clip), **B7** (tabs that do not fit go into a `...` menu in every dock and in the document tabs, the active tab is always shown), **B12** (the tour text read `Help ▸ Take the tour`, a glyph the font lacks; it reads `Help > Take the tour`) and **P2** (the default layout: Assets across the bottom as the open tab, Console and the rest behind it; Reset layout and the Default preset give it, a saved layout is kept; the old default is the preset *Assets left*). Leftovers of UX1a: the viewport's right-side menus end at the button's right edge; the snap magnet has a red and a white pole. The status bar's `Lit` is Prism's debug channel picker (Lit, Base colour, Normal... F5), not the viewport's shading, so it stays. Pictures in `docs/img/ux1b/`; scenario `layout2` (520 checks). B3 (Problems) and the Game tab's camera preview are not done (UX1c).
