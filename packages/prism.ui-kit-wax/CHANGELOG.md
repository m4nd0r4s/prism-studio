# Changelog

## 1.1.0
- The settings page (Pavio session B): classes for a sheet with a stitch of wax and a ruler (`wax_sheet`, `wax_stitch`, `wax_ruler`, `wax_tick`), the leather tabs (`wax_leaf`, `wax_leaf_game|sound|screen|keys`), a slider that is a candle with a flame at its tip (`wax_bar`, `wax_bar_sheen|shade|flame`, `wax_bf1..6`), a switch that is a wax seal (`wax_pill`, `wax_pill_on`), the flame beside the chosen line in pixels (`wax_line_flame`, `wax_fl1..7`), a key box (`wax_krow`, `wax_cell`, `wax_scroll`) and a line of help (`wax_help`).
- `wax_row` is now the full width of its page (it was 640 px), 42 px high; `wax_wick`, `wax_switch`, `wax_tab` and `wax_settings_page` are gone (a slider is `wax_bar`, a switch `wax_pill`, a tab `wax_leaf`).
- Prefabs `menu_row_slider`, `menu_row_switch`, `menu_row_choice`, `menu_tab` redrawn for the new classes; new prefab `menu_row_key`.

## 1.0.0
- First version, made for Pavio's title, pause and settings: style sheet `wax.style.ron`, prefabs `menu_item`, `menu_row_slider`, `menu_row_switch`, `menu_row_choice`, `menu_tab`, `slot_tag`, `hint_bar`, and the Gobo module `waxmenu`.
