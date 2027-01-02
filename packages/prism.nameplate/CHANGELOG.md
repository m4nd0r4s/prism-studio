# Changelog

## 1.3.3
- A plate whose `level` is 0 or less is the name alone: no health bar, and no grade line unless it has a word or a status icon (a person's plate, whose life is a candle and not a bar).
## 1.3.2
- A plate whose `level` is 0 or less shows the name alone (no `Lv 0`), for somebody whose level is not known.
## 1.3.1
- A creature whose anchor (the point above its head) is past the edge of the screen but whose feet are on it still has a plate: it is kept inside the screen like any plate at the edge (it used to vanish as soon as the anchor left the screen).
## 1.2.1
- A plate is drawn whole inside the screen: a creature at the edge of the screen no longer has its plate half out of it (the plate is pushed in by its own size). A plate pushed in that lands under a `keep_clear` rectangle waits.
- Popups (damage numbers, gains, the word of a status) keep inside the screen and out of the `keep_clear` rectangles: a number that would rise over a panel of the HUD is put beside it, by the nearest side that is not the edge of the screen. Positions are in the layout pixels of the interface (read from the root node, so a pixel-art game whose world camera draws a smaller picture is placed right).
## 1.2.0
- The plate is a card: the ink of the HUD (`#0b1a1ee8`) with a teal edge and rounded corners, so the name reads over any ground. Name and grade are 16 px (they were 13 and 12), the bar is 10 px, the gem 7 px, the plate is 112 px wide at least. The text shadow is gone (the card is the edge).
## 1.1.0
- Compact plate: the three lines share one left edge and the width of the bar, tight line spacing, small text, a small gem. `NameplateStyle { centered }` (resource, insert it before the plates spawn) lines them up at the middle instead. Status icons are 12 by 12 pixels in a one pixel ring, as tall as the grade line, and take no room (the plate keeps its width). Status icons on the grade line (the plate has three lines: name and level; grade with the icons after it; the bar): `nameplate::status(e, icon, fraction, colour)` (a 12 by 12 picture of the assets in a ring that empties as the time runs out; refresh it while the status lasts) and `nameplate::clear_statuses(e)`. A plate with icons always shows.

## 1.0.0
- `Nameplate` component, the `nameplate` Gobo module (`describe`, `health`, `show`, `pulse`, `focus`) and the plate that follows the entity on the screen.
