# Rope

A rope between two things that move: a line to a life ring, a mooring, a washing line. A runtime package: the component `Rope`
and the Gobo module `rope`.

```sh
prism pkg install prism.rope --yes
```

Give `Rope` to an empty entity with a material. It makes its own mesh, and it is not drawn while one of its ends is missing.

```ron
( id: "line", name: "Line", components: { "Transform": "()", "DynamicMaterial3d": "materials/rope.mat.ron",
    "Rope": "( from: \"Cleat\", to: \"Ring\", length: 12.0, radius: 0.02 )" } ),
```

`from` and `to` are the names of two entities; leave them empty and tie it from a script:

```gobo
use rope

rope::tie(line, hand, ring)      // from now on it hangs between them
rope::set_length(line, 6.0)      // hauled in: less sag; straight when they are further apart than this
rope::untie(line)                // gone
```

It is drawn, not simulated: it does not pull and does not collide. `rope::is_tight(line)` says that its ends are as far apart as it
is long; what that does to them is the game's.
