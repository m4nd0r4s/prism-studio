# UI fit

An interface is drawn for one window. In a smaller one the sheets run over the edge, in a bigger one the text is tiny.
This package keeps the proportion: one pixel of the style sheet grows and shrinks with the window.

```gobo
use ui_fit

@on(start)
fn start(self) {
    // the sizes in assets/ui/theme.style.ron are for a window 1080 pixels high; nothing is wider than 1440
    ui_fit::design(1440.0, 1080.0)
    // but text has to stay readable
    ui_fit::limits(0.6, 3.0)
}
```

- The side with less room decides, so give `design` the size the interface **needs**, not the window you draw in.
- `ui_fit::set_zoom(1.2)` is for a text size setting: a fifth bigger on top of the fit.
- Lengths in `vh`, `vw` and `%` are not changed: they follow the window already.
- A mouse position is in pixels of the window; divide by `ui_fit::scale()` to compare it with pixels of the interface.
- A film made in an image (`prism.cutscene`) gets the scale of the image.
