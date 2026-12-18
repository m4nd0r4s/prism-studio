# Changelog

## 1.1.0
- Status icons on the grade line (the plate has three lines: name and level; grade with the icons after it; the bar): `nameplate::status(e, icon, fraction, colour)` (a 16 by 16 picture of the assets in a ring that empties as the time runs out; refresh it while the status lasts) and `nameplate::clear_statuses(e)`. A plate with icons always shows.

## 1.0.0
- `Nameplate` component, the `nameplate` Gobo module (`describe`, `health`, `show`, `pulse`, `focus`) and the plate that follows the entity on the screen.
