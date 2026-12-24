# Changelog

## 0.1.0

- The first version: `Sheets` (named RGBA pictures with a nearest-filtered `Image` each), the `sheet` Gobo module (`new`, `fill`, `rect`, `line`, `text`, `text_width`, `ink`), text in any TTF with the edge cut to whole pixels, and a stamp that turns a picture into ink.

## Unreleased
- `sheet::set_min_hand(prefix, size)`: the smallest size `hand` and `entry` write at on the sheets whose name starts with the prefix (a notebook page that is hard to read gets bigger letters; `Sheets::hand_size` is the rule).

- `sheet::stroke` and `sheet::path`: a pen with a round nib (thick lines, shaking as much as the handwriting does) and strokes given as text, to draw what the player draws (the seals of the notebook) and the drawing of a rune.

- Handwriting and art quality, each a single number from 0 to 1 (both start at 0.2): `sheet::set_handwriting`, `sheet::set_art`.
- `sheet::hand`: text written by hand. Low quality: the baseline wanders, letters sit a pixel or two off it, now and then a blot of ink falls in the line gap; it stays legible at every quality.
- `sheet::sketch`: the `ink` stamp drawn with the art there is (shaky and broken when low, clean with hatching when high). `sheet::decorate`: a curl at the foot from 0.4, a vine from 0.7, a page worked all over from 0.85 (double frame, rosettes, vine with flowers, margin drawing). `sheet::heading`: a hand-written heading with an illuminated initial and a wavy rule at high art. `sheet::portrait`: ink drawing from a real portrait (outline, hatching by shade, a light wash of colour from 0.82).
- Calligraphy and art are two separate numbers. Handwriting (letters only): from 0.6 a broad nib (thick strokes up and down), from 0.7 `sheet::entry` starts an entry with a red capital, from 0.85 lines end with a small swash. Art (drawings and decoration only): `sketch`, `portrait`, `heading`'s illuminated initial and wavy rule, `decorate`.
- `sheet::weak`: a weak point found, marked on a drawing (red ring, a line out to a label, the name written by hand). `Sheets::set_picture`: a picture made in memory (a render of a model) that `portrait` and `sketch` take by name.
