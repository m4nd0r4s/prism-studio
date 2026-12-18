# Sheets

Pictures of a few dozen pixels a side, drawn from code and kept as images: the text of a notice on paper, a sign, a label on a crate. Draw on a sheet, put its image on a material (`Sheets::handle(name)`), and the text lives in the world, lit and finished like everything else. The edge of every glyph is cut to whole pixels, so a pixel font stays a pixel font; the image is filtered `nearest`.

In Rust, once: `app.world_mut().resource_mut::<Sheets>().set_font(bytes)` and `.root = assets_dir` (where `ink` finds its pictures). Then `Sheets::make(&mut images, "name", w, h)` gives a `&mut Sheet` to draw on; the image uploads by itself.

From Gobo:

```gobo
sheet::new("note", 96, 128)                       // transparent
sheet::fill("note", "#e8d9b0")
sheet::text("note", "Honey Slug", 8, 6, 16, "#3a1a10", 80)   // gives the y where the text ends
sheet::ink("note", "ui/board/honey_slug.png", 24, 30, 48, 44, "#3a1a10")   // a woodcut of a picture
sheet::line("note", 8, 100, 20, 112, "#7a1d10")
```

Colours are `#rrggbb` or `#rrggbbaa`.

## By hand

Writing and drawing by a hand that is learning: `sheet::set_handwriting(q)` and `sheet::set_art(q)` take a number from 0 to 1 (both start at 0.2).

```gobo
sheet::hand("page", "Honey Slug, met near the swamp", 8, 20, 14, "#3a2414", 150)   // low: a wandering baseline, a blot now and then; always legible
sheet::sketch("page", "ui/board/honey_slug.png", 20, 40, 60, 50, "#3a2414")         // low: shaky, broken line; high: clean, hatched
sheet::portrait("page", "ui/portraits/moss_boar.png", 20, 40, 60, 54, "#3a2414")    // from art 0.35: outline and hatching drawn from the real portrait; a light wash from 0.82
sheet::weak("page", 40, 50, 20, 30, "eyes", "#8a1e10")                                      // a ring at (40, 50), a line to (20, 30) and the name there, by hand
sheet::heading("page", "Bestiary", 12, 10, 22, "#8a1e10")                           // an illuminated first letter and a wavy rule when the art is high
sheet::decorate("page", 0, 0, 180, 260, "#8a1e10", false)                           // nothing below 0.4; a curl at the foot, a vine, and from 0.85 a page worked all over
```
