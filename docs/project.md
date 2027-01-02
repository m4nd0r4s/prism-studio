# A Prism Studio project: manifest, layout and CLI

The guide to what S1 built (`prism_studio_core` and the `prism` CLI). The design is in
[`studio-proposal.md`](studio-proposal.md) §1.2 (project), §1.3 (assets) and §2.5 (source
control); what differs from it is in "Deviations (S1)" at the end of that file.

A project is a **Bevy app crate plus a manifest**. `cargo run` runs the game; the Studio opens the
same directory and never wraps Cargo.

```
halflight/
├─ Prism.toml                  the Studio manifest (committed)
├─ Cargo.toml  src/main.rs     a normal Bevy app (bevy 0.20.1 and bevy_prism)
├─ assets/                     the primary asset root (Bevy's asset root, unchanged)
│  ├─ catalog.ron              path ↔ GUID, for repair (committed)
│  └─ materials/ scenes/ scripts/ textures/ …
├─ extensions/                 Studio extensions in Gobo
├─ .prism/                     local and rebuildable, git-ignored (below)
├─ .gitignore                  target/  .prism/  imported_assets/
└─ target/
```

## `Prism.toml`

Small and hand-editable. The Studio edits it **in place**: comments, key order and spacing survive,
and one edit changes one line (`ManifestDoc::set`). A file the Studio did not change is not
rewritten.

```toml
format = 1                       # the manifest format; absent means 1 (`prism check` warns)

[project]
name          = "halflight"      # required; also the Cargo package name `prism new` writes
prism         = "0.9"            # the Prism minor this project targets
bevy          = "0.20"           # the Bevy minor that goes with it
startup_scene = "scenes/levels/hall.scene.ron"   # an asset path (relative to an asset root)

[assets]
roots  = ["assets"]              # project-relative; the first is the primary root (holds the catalog)
ignore = ["**/*.psd", "**/.DS_Store"]   # globs, relative to an asset root

[scripts]
root           = "assets/scripts"   # Gobo module root: module path = file path
fuel_per_frame = 2_000_000
deterministic  = ["game::sim"]

[studio]
edit_world = "stock"             # "stock" (default) or "project"
play       = "process"           # always a separate process
extensions = ["extensions"]      # project-relative directories with Gobo extensions

[packages]                       # K1: what the project installs (`prism pkg install`, or the Marketplace)
"prism.prototype-materials" = "^1.0.0"      # a version requirement ...
"my.tool" = { path = "../my-tool" }         # ... or a linked dev package read in place

[targets.desktop]
profile   = "release"
platforms = ["macos-aarch64"]
features  = []                   # S14: Cargo features of this build profile (never `studio`)

[export]                         # S14: title, identifier, version, build, icon, include/exclude (docs/export.md)

[checks]
goldens   = "tests/goldens"
tolerance = { max_pixels = 0.0005, max_level = 1 }
```

| Key | Default | Notes |
|---|---|---|
| `format` | `1` | A file with a newer `format` is refused with a clear message (the Studio will open it read-only). |
| `project.name` | required | Non-empty. |
| `project.prism`, `project.bevy` | none | Compared by minor with the versions this Studio targets (0.9 and 0.20). A different Prism minor is an error in `prism check`; a different Bevy minor is a warning. |
| `project.startup_scene` | none | The project's **main scene** (an asset path): the game starts there, and the Studio opens it with the project when there is no `.prism/session.ron` to restore (the last session's tabs win otherwise). `prism new` writes `scenes/levels/main.scene.ron` and names it. Must exist and be a scene, or `prism check` fails (`manifest/startup-scene-missing`, `manifest/startup-scene-invalid`). The Studio sets it: *Set as main scene* in the Scene menu and the scene asset's menu; Assets marks it with a star. |
| `assets.roots` | `["assets"]` | More roots can be mounted. Asset paths are relative to a root; the first root that has the file wins. |
| `assets.ignore` | `[]` | Invalid globs are an error in `prism check`. |
| `scripts.root` | `"assets/scripts"` | Used to resolve `use a::b` module references. |
| `studio.edit_world` | `"stock"` | `"project"` links the project crate (later). |
| `packages` | none | Packages of the local registry (`~/.prism`, `$PRISM_HOME`). `prism.lock` next to `Prism.toml` pins the exact versions and content hashes and is committed; a package's assets are copied into `assets/packages/<id>/` and tracked in `catalog.ron`. See `docs/plugins-and-marketplace.md`. |

Errors point at the file and line: ``Prism.toml:5:14: unknown variant `banana`, expected `stock` or
`project` ``. Unknown keys are tolerated (a newer Studio may add some) and reported as warnings, so
`startup_sene` does not pass silently.

## The catalog: `assets/catalog.ron`

References inside files are **paths** (`parent: "materials/rock.mat.ron"`). The catalog gives each
asset of the primary root a GUID so that a move made outside the Studio can be repaired. It is
sorted by GUID, one line per asset, and never aligned (so one edit is one line and merges are
trivial):

```ron
// assets/catalog.ron: written by the Studio, rebuildable from the tree (losing it costs only move tracking)
(
    version: 1,
    assets: {
        "c1d9-4f02": ( path: "materials/rock.mat.ron", kind: Material, hash: "9a1f3c9a1f3c" ),
    },
)
```

`hash` is the first 12 hex digits of the file's SHA-256. After a `git mv` the catalog has a path no
file has; the repair finds the new file with the same kind and hash, keeps the GUID, points the
entry at the new path and rewrites every referrer. If the content changed too, the candidates are
ranked by file name and the caller (the Studio, later) chooses.

## `.prism/`

Local to a checkout, always rebuildable, **never committed**. It is created on demand
(`Project::ensure_prism_dir`) together with a `.prism/.gitignore` containing `*`, so it stays out
of git even before the project's own `.gitignore` says so.

| Path | What | Written by |
|---|---|---|
| `.prism/cache/` | compiled assets (graph to WESL, script bytecode, thumbnails), keyed by content hash plus compiler version | the Studio |
| `.prism/index/` | the dependency index and hash cache (warm start; not persisted yet) | the Studio |
| `.prism/history/` | the undo journal and recovery documents | the Studio (S10) |
| `.prism/schema/` | the last good schema dump of the game's types | the build (S7) |
| `.prism/ui.ron` | layout, favourites, recents, density | the Studio |

The file watcher ignores `cache`, `index` and `history` (the Studio writes them itself), `target/`,
`.git/` and `imported_assets/`.

## The CLI

```
prism new <dir> [--name NAME] [--prism-path DIR] [--json]
prism check [path] [--json] [--fix] [--strict]
prism pkg new|pack|install|remove|update|list|publish   (K1: docs/plugins-and-marketplace.md)
prism export [path] [--target T] [--out DIR] [--zip] [--bump] [--dry-run] …   (S14: docs/export.md)
```

Exit codes: **0** ok, **1** `prism check` found problems, **2** the command could not run (bad
arguments, the target exists, an I/O error). With `--json` the result is one JSON object on stdout.

### `prism new <dir>`

Writes `Prism.toml`, a `Cargo.toml` (`bevy = "0.20.1"` and `bevy_prism`), `src/main.rs`
(`DefaultPlugins` and `PrismPlugins`), `assets/catalog.ron` and `.gitignore`. It refuses to
overwrite and writes nothing in that case; an existing `.gitignore` only gets the missing lines. It
runs no `cargo` and no `git`.

`bevy_prism` is not on crates.io yet: the project names its repository at a fixed commit. Pass `--prism-path <dir of the
bevy_prism crate>` to depend on a local checkout by path instead (the project then builds only here). `--name` defaults to the directory name, made a valid package name.

### `prism check [path]`

Run from anywhere inside a project. It reports, as `file:line:column: severity[code]: message`:

| Code | Severity | |
|---|---|---|
| `manifest/invalid`, `manifest/newer-format` | error | syntax, schema, a newer format |
| `manifest/prism-version`, `manifest/bevy-version` | error, warning | pins against this Studio |
| `manifest/startup-scene-missing`, `manifest/bad-glob` | error | |
| `manifest/no-format`, `manifest/unknown-key` | warning | |
| `project/no-cargo-toml`, `assets/root-missing` | error | |
| `catalog/invalid`, `catalog/duplicate-path` | error | parse errors with line and column; a bad merge |
| `catalog/vanished` | error | the file is gone; says where it moved, or that it was deleted |
| `catalog/untracked`, `catalog/missing` | warning | an asset without a catalog line; no catalog |
| `refs/dangling` | error | the reference's file, line and column, with a hint after a move |
| `style/prop`, `style/invalid` | warning, error | a prop or a value of a `.style.ron` that the UI leaves out (`justify: space_between`); a sheet that does not read |
| `refs/unreadable` | warning | a file whose references could not be read |
| `refs/not-scanned` | info | kinds whose references cannot be read yet (scenes, until S4) |

Warnings do not fail the check unless `--strict`. `--fix` first repairs what is unambiguous:
assets moved outside the Studio (and their references), missing catalog lines, the entries of
deleted assets, stale hashes. Ambiguous moves are listed and left alone.

```
$ prism check
assets/materials/m.mat.ron:2:15: error[refs/dangling]: `textures/gone.png` does not exist
prism check: 1 error, 0 warnings (/work/halflight)
$ echo $?
1
```

`--json` prints `{ ok, strict, errors, warnings, project, problems: [{ severity, code, message,
file, line, column }], stats: { assets, catalog_entries, references, dangling, untracked,
vanished }, fixed }` (`fixed` is `null` without `--fix`).

## Using the core from Rust

`prism_studio_core` is pure Rust (no bevy), so it builds in seconds and keeps working when the
game does not compile. The pieces: `Project` (open, layout), `ManifestDoc` (lossless edits),
`KindRegistry` (asset kinds, the extension point), `Scan`, `Catalog`, `Index` (who references
whom), `repair`, `check`, `build::BuildRunner` (Cargo as typed events, cancellable) and
`watch::ProjectWatcher`. See the crate documentation for an example.
