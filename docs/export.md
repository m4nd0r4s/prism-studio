# Build & Export (S14)

`prism export` (and the Studio's **Export** panel, Build ▸ Export…) turns a project into a macOS
`.app` that runs on its own: no Studio, no repository, no Cargo.

```
prism export [path] [--target release] [--out DIR] [--zip] [--bump | --build-number N]
             [--version X.Y.Z] [--no-prune] [--dry-run] [--platform OS-ARCH]
             [--target-dir DIR] [--binary FILE] [--json]
```

Exit codes: **0** exported, **1** the check found errors (nothing was built), **2** the export
could not run (compile failed, cancelled, unsupported platform).

## The pipeline

| Stage | What it does |
|---|---|
| **Check** | `prism check` plus the export rules (below). Errors block; warnings are listed. |
| **Cook** | Decides which assets ship (pruning), copies them and the scripts into a staging `.<Title>.app.partial`. |
| **Compile** | `cargo build --profile <p> --bin <name>` through `BuildRunner` (cancellable). The `studio` feature is never on. |
| **Package** | `Info.plist`, the icon (`.icns` from a PNG), the binary, ad-hoc `codesign`, rename to `<Title>.app`, optional zip. |
| **Report** | `<Title>-report.json` and `.txt` beside the bundle: sizes, what shipped, **what was dropped and why**, timings. |

A cancelled or failed export leaves no partial bundle; the previous `.app` is replaced only at the
end. The default output is `<project>/dist/<profile>/` (add `dist/` to the project's `.gitignore`).

## Layout of the bundle

```
<Title>.app/Contents/
  Info.plist   MacOS/<bin>
  Resources/  AppIcon.icns  assets/…  scripts/…  prism-export.json
```

The game finds its files from `current_exe()`: `Contents/Resources` in an `.app`, else the folder of
the binary when it holds `assets/`, else `CARGO_MANIFEST_DIR` (running from Cargo). New projects
(`prism new`, every template) already have `project_root()` in `src/main.rs`; an older project
needs the same few lines (see `crates/prism_studio_core/src/templates.rs`, `MAIN_RS`) and passes
`root.join("assets")` to `AssetPlugin::file_path` and the Gobo plugins. A shipped game does not
watch files or write the interface file. A runtime package that reads files itself must search the
same places (`prism.physics-rapier` does).

## Settings

```toml
[export]
title      = "Halflight"           # the app's name (default: the Cargo name, title-cased)
identifier = "com.example.halflight"
version    = "0.3.0"               # default: the Cargo package version
build      = 12                    # the build number; `--bump` / the panel's "Bump" adds one
icon       = "branding/icon.png"   # a square PNG, 512 px or more
category   = "public.app-category.games"
target     = "release"             # the profile exported by default
include    = ["levels/*.scene.ron"]   # always ship (paths built at run time)
exclude    = ["**/*.psd"]             # never ship (beats a reference)
oversize_mb = 8                    # warn about an asset bigger than this

[targets.release]                  # build profiles: Cargo profile + features
profile  = "release"
features = ["fast-audio"]
```

`release` (Cargo's release) and `debug` (dev) exist without being written. **`studio` is never a
shipped feature**: it is stripped from Cargo's default features (`--no-default-features` with the
rest), naming it in a profile is an error (`export/studio-feature`), and the finished binary is
searched for `prism_studio_link` (the export fails if it is there).

## What ships (pruning)

Roots: the main scene (`project.startup_scene`), every string literal in `src/**/*.rs` and in the Gobo
scripts that names an asset (the whole path, a suffix after `/`, or a family such as
`"sounds/{}.wav"` or `"levels/"`), and `[export] include`. From the roots the catalog's reference
graph is followed (scene → prefab → material → shader → texture…). Everything else is **dropped and
listed in the report with its size**, unless it is of a kind the Studio does not know (always shipped,
it may be read by a package or by hand). `[export] exclude` beats every reference.

A path built at run time (`format!("levels/{n}.scene.ron")`) is seen only as the family literal; if the
literal is more indirect than that, list it in `include`. `--no-prune` ships everything.

## Gobo scripts

Gobo has no bytecode file format yet (`gobo_load_dir` takes sources), so scripts ship as **source**
under `Resources/scripts`, already verified by `prism check` (a type error blocks the export). `.goboi`
interface files and `.DS_Store` are left out, symlinked package scripts are followed. When Gobo can
serialise compiled modules the cook stage switches to them without a change of the layout (follow-up).

## Validation

Errors (block): everything `prism check` reports as an error, a missing Cargo package or binary
(`export/cargo`), an unknown profile, `studio` in a profile, a platform that is not the host's.
Warnings: no icon, a bad version, absolute paths baked into the manifest (`export/baked-paths`),
unreferenced assets (they will be dropped), assets over `oversize_mb`.

## Platforms

Only the host (macOS aarch64) is built. Asking for another one is refused with the cross-compile note:

| Platform | What it takes |
|---|---|
| `windows-x86_64` | the `x86_64-pc-windows-msvc` target and a linker (`cargo-xwin`), or a Windows machine; ship a folder with the `.exe` and `assets/` beside it, or an installer |
| `linux-x86_64` | the `x86_64-unknown-linux-gnu` target and a cross linker (`cargo-zigbuild`), or a Linux machine; an AppImage or a tarball |
| `macos-x86_64` | `rustup target add x86_64-apple-darwin`, then the same pipeline; a universal binary needs `lipo` |

## In the Studio

The Export panel picks the profile, "Prune unreferenced", "Zip" and "Bump build number", and runs the
export in the background with stage chips, a progress bar (Cargo's `N/M`), the check's problems, the
report and the log tail. **Cancel** stops Cargo and removes the partial bundle. When it finishes, a
toast and the panel offer **Reveal in Finder** (the zip if there is one) and **Run build** (`open -n`).
`PRISM_STUDIO_CHECK` makes both only record what they would have opened.

## Checked by

`cargo test -p prism_studio_core export` (planner units, integration: a real bundle, dry run, blocks,
studio feature stripped), `cargo test -p prism_cli --test cli export`, and the scenario
`PRISM_STUDIO_CHECK_ONLY=export` (a template exported from the panel, copied away and launched, a
cancelled export). The standalone proof of Volley, Halflight and a template is in
`docs/studio-s14-results.md`.

## Not yet

Windows/Linux/Intel exports, notarisation and a Developer ID signature, an installer (`.dmg`),
Gobo bytecode, stripping the binary (a release binary carries symbols: Volley's is 226 MB), a settings
form for `[export]` in the Studio (edit Prism.toml: the panel has *Edit Prism.toml*).
