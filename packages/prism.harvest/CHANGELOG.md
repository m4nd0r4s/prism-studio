# Changelog

## Unreleased

- A part can say how big it is on the body (`size`), the force it takes best (`touch`) and what the hand feels (`feel`), for a game where the knife follows the seam by hand (`part_rx`, `part_ry`, `part_touch`, `part_feel`).
- A part can `need` a tag (`needs: "complex"`): without it the part is lost. The game marks the body with `mark(e, tag)`. Rare parts only the cleverest creatures hold.

## 0.1.0

- First version.
