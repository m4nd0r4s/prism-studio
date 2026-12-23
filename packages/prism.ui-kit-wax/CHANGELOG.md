# Changelog

## 1.2.0
- **The ficha** (Pavio screens S1): the card of a place, the dialog, the toast lane and the seal of a change of life, as classes and a Gobo module `waxficha` (`use pkg::prism_ui_kit_wax::waxficha`). A card is `waxficha::ficha(size, band, lines, foot)`: a band in the colour of the trade (`band(trade, glyph, [title, side, sub])`), lines of paragraph, section, chips (`chip(text, "has|low|missing|plain")`: a mark is drawn so the state is never only a colour), ledger lines (`line(key, label, right)`, `price("0.9d")`) and a foot of keys (`key_item`, `keys_item`, `foot`). Also `toast(text)` for the lane, `action(key, label)` for the pill, `seal(text, gain)` and `portrait(trade)`.
- Classes: `wax_ficha` (+ `_card _s _m _l _xl`, `wax_ficha_body`, `wax_ficha_stitch`), `wax_band` (+ `_title _who _side _sub`, `wax_on_dark|light`, `wax_t_<trade>` for forge, kitchen, tavern, temple, archive, tannery, woodcutter, mine, garden, scribe, square), `wax_sect wax_para wax_note wax_row_flex wax_chips wax_chip(_has _low _missing) wax_line_row wax_price`, `wax_foot(_item _text _go) wax_keycap`, `wax_talk_row wax_portrait(_slot) wax_quote(_col) wax_opts wax_opt(_text _key _flame)`, `wax_lane wax_toast(_text _flame)`, `wax_plate*`, `wax_pill_action(_text)`, `wax_seal(_slot _loss _gain _text)`, `wax_entry_slot wax_dialog_slot wax_slot_fill` (where Pavio puts them).
- The text colour of a band is chosen by the trade so it keeps a contrast of 4.5 to 1 (dark ink on forge, kitchen, temple and garden; cream on the others).
- **Glyphs**: 22 pixel drawings (anvil, axe, book, drop, flame, loaf, mug, needle, pick, quill, scale, sprout, and the marks tick, bang, cross, dot) as PNG at 2, 3 and 4 times, in `ui/glyphs/<name>_<scale>.png` (`waxficha::glyph(name, scale)`, `trade_glyph(trade)`). They are made by `vault/_ferramentas/telas/glyphs_png.py` in Pavio from the drawings of `icons.js`.
- A Gobo call takes at most four strings or lists: `band` takes its three texts as one list for that reason.

## 1.1.0
- The settings page (Pavio session B): classes for a sheet with a stitch of wax and a ruler (`wax_sheet`, `wax_stitch`, `wax_ruler`, `wax_tick`), the leather tabs (`wax_leaf`, `wax_leaf_game|sound|screen|keys`), a slider that is a candle with a flame at its tip (`wax_bar`, `wax_bar_sheen|shade|flame`, `wax_bf1..6`), a switch that is a wax seal (`wax_pill`, `wax_pill_on`), the flame beside the chosen line in pixels (`wax_line_flame`, `wax_fl1..7`), a key box (`wax_krow`, `wax_cell`, `wax_scroll`) and a line of help (`wax_help`).
- `wax_row` is now the full width of its page (it was 640 px), 42 px high; `wax_wick`, `wax_switch`, `wax_tab` and `wax_settings_page` are gone (a slider is `wax_bar`, a switch `wax_pill`, a tab `wax_leaf`).
- Prefabs `menu_row_slider`, `menu_row_switch`, `menu_row_choice`, `menu_tab` redrawn for the new classes; new prefab `menu_row_key`.

## 1.0.0
- First version, made for Pavio's title, pause and settings: style sheet `wax.style.ron`, prefabs `menu_item`, `menu_row_slider`, `menu_row_switch`, `menu_row_choice`, `menu_tab`, `slot_tag`, `hint_bar`, and the Gobo module `waxmenu`.
