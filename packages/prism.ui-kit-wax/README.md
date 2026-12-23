# Wax UI kit

Menus that are wax, paper and ink under a flame. The chosen line is a strip of paper with a flame beside it; a slider is a candle with the flame at its tip; a switch is a red wax seal. It is the kit of Pavio's title, pause and settings screens, and it works for any game whose menus should feel hand-made.

Everything is driven by the focus of `bevy_gobo_ui`, so the same menus move by mouse, keyboard and gamepad. The game declares a `menu` input context with `menu_up`, `menu_down`, `menu_left`, `menu_right`, `menu_confirm`, `menu_hold` (and optionally an analog `menu_stick`), and switches it on with the screen.

* **`ui/wax.style.ron`** tokens (`$cera`, `$papel`, `$tinta`, `$selo`, `$noite`, plus the usual `$ink $faded $ember $back $button`) and classes: `wax_stage`, `wax_page`, `wax_item` (and `_text`, `_value`, `_wick`), `wax_row` (`_label`, `_name`, `_grow`, `_val`, `_slot`, `_hint`), `wax_bar` (the slider, a candle), `wax_pill` (the switch, a seal), `wax_choice`, `wax_leaf` (a tab of leather, in four colours), `wax_sheet`, `wax_ruler`, `wax_help`, `wax_krow` and `wax_cell` (a key and its two boxes), `wax_tag` (`_out`, `_blank`, `_on`, `_name`, `_line`, `_life`, `_stamp`), `wax_hintbar` (`wax_cap`, `wax_hint`), `wax_dialog`, `wax_veil`, `wax_divider`. Give it to the UI plugin: `.style("packages/prism.ui-kit-wax/ui/wax.style.ron")`.
* **`ui/widgets/*.ui.ron`** the eight prefabs (the four rows of a settings page: slider, switch, choice and key; the tab, the item, the save tag and the hint bar), in the UI editor's palette once installed.
* **`scripts/waxmenu.gobo`** `use pkg::prism_ui_kit_wax::waxmenu`. `waxmenu::tick(root, ["play", "options", "quit"])` every frame puts the flame beside the focused item and slides its strip in three steps; `waxmenu::enter(page, first)` and `waxmenu::leave(page, back_page, line)` open and close a page and move the focus; `waxmenu::calm(on)` turns every glide into an instant change.

Texts are the game's own: the kit has no words. Fonts follow the project (Jersey 15, VT323 for the readable text on Shift).
