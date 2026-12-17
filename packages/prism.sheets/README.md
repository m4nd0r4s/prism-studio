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
