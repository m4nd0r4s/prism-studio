# prism.status

What an affliction looks like on a creature, as a Gobo library over `effects` (prism.fight-fx) and `nameplate` (prism.nameplate). The rules (how long a status lasts, what it does) stay in the game; this is only how it reads on the screen.

```gobo
use pkg::prism_status::status
use pkg::prism_status::status::Status

status::begins(here, head, Status::Bleed)           // the word that rises when it begins ("bleeding")
status::emit(Status::Poison, here)                  // what flies off the body: call it a few times a second
status::ground(creature, Status::Burn)              // the light under the creature: ask again every second
status::icon_ring(creature, Status::Slow, left, total) // the icon under the plate with its ring (nameplate::status)
status::tick(here, head, Status::Poison, 3.0)       // the number of a tick of damage over time, in its colour
status::stars(here, head, angle)                    // stun: stars that circle the head, the angle growing
status::trail(here)                                 // drops that stay on the ground (the trail of a bleeding creature)
effects::wash(creature, status::colour(Status::Burn), 0.4) // the colour on the body (prism.fight-fx; the game's body material needs a `wash` parameter)
```

`status::longest(total, left)` keeps the longest time a status has lasted, for the ring. The seven statuses are `Poison`, `Bleed`, `Stun`, `Slow`, `Marked`, `Brand` and `Burn`; each has its own colour, word and icon (a 12 by 12 picture in `assets/ico/`, installed at `assets/packages/prism_status/ico/`).

To add a status: a variant of `Status`, one arm in `colour`, `icon`, `word`, `emit` and `ground`, a picture. The particles `Bubbles`, `Drops`, `Stars`, `Mire` and `Weak` are kinds of `Burst` of prism.fight-fx.
