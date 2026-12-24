# Changelog

## Unreleased

- Tabs with names (Pavio screens S7): a tab is 68 texels wide (78 when open) and 33 high and carries its icon (7 by 7, drawn twice as big, with a dark edge) and its name: `draw_tab(sheet, colour, icon, name, active, font)`. Seven fit on the edge of the book. New icons `archive`, `skills` and `seals` beside `jobs`, `people`, `standing` and `me`.

- The tabs sit 37 texels apart (was 42) so that seven fit on the edge of the book.

## 0.1.0

- The first version: `Notebook` (sections, spreads of two pages, the page turn as a queue of single flips that go faster the farther the jump, the place), the layout and the hit test of the book (tabs on the right edge, left and right page), the pictures of leather, paper and tabs, the `notebook` Gobo module and the `pages` helpers (headings, marks, check boxes, strike-through).

- `notebook::pointer_exact_x` and `pointer_exact_y`: the pointer between the pixels of the sheet (the whole-pixel `pointer_x`/`pointer_y` cut it), for drawing by hand.
