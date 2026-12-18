# Notebook

A book with tabs for the notes of a character: five sections, each of as many pages as it needs, two pages at a time. The tabs on the right edge jump to a section, A and D (or a click on a page) turn the leaves, and a jump across many pages turns every leaf on the way, quickly. The book remembers where it was.

The package is the book itself: its sections and spreads, the page turn as a queue of single flips, the layout in texels and the hit test of a pointer, the pictures of leather, paper and tab, and the Gobo module. A game draws it where it wants (in the world, on a hero's hands; or flat on the UI) from the sheets of `prism.sheets` and tells the book where the pointer is (`Notebook::set_pointer`, in texels from the middle of the spine, y up).

```gobo
notebook::clear()
let jobs = notebook::section("Jobs", "#9a3a20", "jobs")
notebook::blank("jobs.0.l", 0, 1)     // left page, number 1
notebook::blank("jobs.0.r", 1, 2)
notebook::spread(jobs, "jobs.0.l", "jobs.0.r")
pages::heading("jobs.0.l", "Jobs", 12, 10)
notebook::open(true)
notebook::go_section(jobs)
notebook::turn(1)
```

`pages` has helpers for what goes on a page: `heading`, `marks`, `checkbox`, `strike`.
