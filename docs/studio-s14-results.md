# S14 Build & Export: results (2026-12-15)

Host: macOS aarch64, release profile, `prism export … --zip`. Each `.app` was copied to a fresh temp
folder and launched under `sandbox-exec` with a profile that **denies reading and writing
`/Users/diogoleite/dev`** (the repositories), with no Studio running and `GOBO_SAVE_PATH` pointing at the temp folder.

| Project | Bundle | Binary | Assets shipped | Dropped | Scripts | Zip | Compile (cold/incremental) | Standalone launch |
|---|---|---|---|---|---|---|---|---|
| Volley | 227.3 MB | 226.6 MB | 61 files, 539 KB | 20 unreferenced (161 KB) | 13 files, 47.9 KB (source) | 57.9 MB | 195 s / 14 s | windowed 10 s and headless autoplay: scripts and scenes load from `Contents/Resources`, exit 0 |
| Halflight | 228.7 MB | 227.5 MB | 45 files, 1.1 MB | 4 unreferenced (15 KB) | 13 files, 31.7 KB | 58.6 MB | 188 s | windowed, stays up 12 s, scripts + scene `room1` load from the copy |
| Template "Top-down shooter" (with an icon) | 211.6 MB | 211.6 MB | 7 files, 6.6 KB | 0 | 9 files, 8.0 KB | 53.2 MB | 173 s | windowed, stays up 12 s, window opens, scripts and `main.scene.ron` load; `codesign -v` valid |

In every export the Studio's link is not in the binary (the export searches it for `prism_studio_link`).

## What the proof found (and fixed)

- **Files of a kind the Studio does not know were silently left out** (Volley's `volley.layers.ron`):
  they now always ship (unless excluded).
- **Games read `assets/` from the project folder**: Volley, Halflight, `prism new` and every template
  now resolve their root from `current_exe()` (`project_root()`), so the `.app` finds `Contents/Resources`.
- **`prism.physics-rapier` read its layers file from the working directory**; it now also searches
  `<exe>/../Resources/assets` and the folder of the binary.

## Left

The binary is stripped in the bundle (polish round: Volley 249 MB → 154 MB, a template 211.6 MB → 130.0 MB; `strip = false` / `--no-strip` keeps the symbols). Scripts ship as source
(Gobo has no bytecode format). Windows, Linux and Intel macOS are in the "not yet" list with notes
(`docs/export.md`). See the beads filed with this session.
