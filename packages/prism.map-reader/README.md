# prism.map-reader

What a drawn map says to whoever reads it.

A sheet is a text of places joined with commas, each `id` or `id@metres` (how far out the mapmaker's fix of it was; no number means exact): `temple,mill@12,well@31`. `mapreader::readable` gives the places fixed well enough for the reader's eye; `mapreader::news` those of them the reader does not know yet; `mapreader::add` and `mapreader::merge` build sheets, keeping the better fix of each place; `mapreader::summary` tells a sheet in a line.

A runtime package: the Rust module `mapreader` is pure text and arithmetic; `scripts/map_reader.gobo` reads a map item (`places` field) into the minimap of a game: the places that can be made out are heard of, faded until seen.
