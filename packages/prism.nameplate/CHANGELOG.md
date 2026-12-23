# Changelog

## 1.2.0
- The plate is a card: the ink of the HUD (`#0b1a1ee8`) with a teal edge and rounded corners, so the name reads over any ground. Name and grade are 16 px (they were 13 and 12), the bar is 10 px, the gem 7 px, the plate is 112 px wide at least. The text shadow is gone (the card is the edge).
## 1.1.0
- Compact plate: the three lines share one left edge and the width of the bar, tight line spacing, small text, a small gem. `NameplateStyle { centered }` (resource, insert it before the plates spawn) lines them up at the middle instead. Status icons are 12 by 12 pixels in a one pixel ring, as tall as the grade line, and take no room (the plate keeps its width). Status icons on the grade line (the plate has three lines: name and level; grade with the icons after it; the bar): `nameplate::status(e, icon, fraction, colour)` (a 12 by 12 picture of the assets in a ring that empties as the time runs out; refresh it while the status lasts) and `nameplate::clear_statuses(e)`. A plate with icons always shows.

## 1.0.0
- `Nameplate` component, the `nameplate` Gobo module (`describe`, `health`, `show`, `pulse`, `focus`) and the plate that follows the entity on the screen.
