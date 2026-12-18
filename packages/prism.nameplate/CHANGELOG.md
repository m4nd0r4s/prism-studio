# Changelog

## 1.1.0
- Status icons beside the bar (the plate has two lines: name and level, then the bar with the icons at its right): `nameplate::status(e, icon, fraction, colour)` (a 16 by 16 picture of the assets in a ring that empties as the time runs out; refresh it while the status lasts) and `nameplate::clear_statuses(e)`. A plate with icons always shows.

## 1.0.0
- `Nameplate` component, the `nameplate` Gobo module (`describe`, `health`, `show`, `pulse`, `focus`) and the plate that follows the entity on the screen.
