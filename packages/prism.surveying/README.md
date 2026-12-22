# prism.surveying

The arithmetic of a plane table.

- **Bearings** are degrees clockwise from north, north being towards -z and east towards +x: `surveying::bearing(dx, dz)`.
- **A fix.** Two stations that sight the same mark draw two lines; the mark lies where they cross: `surveying::fix(x1, z1, a1, x2, z2, a2)` gives `x,z` or nothing when the lines are parallel or meet behind a station.
- **What goes wrong.** `surveying::paced` is how far a hand that counts paces believes it walked (long on a slope, less with practice); `surveying::needle_lie` how many degrees a needle lies near iron; `surveying::board_skew` how crooked a board sits on its legs. `surveying::error` and `surveying::precision_word` tell how far out a fix is.

A runtime package: the Rust module `surveying` is pure arithmetic; `scripts/surveying_lib.gobo` has the helpers on `Vec3` places (`bearing_to`, `cross`, `meets`, `out_by`).
