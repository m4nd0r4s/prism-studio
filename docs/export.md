# Build & Export (S14)

`prism export` (and the Studio's **Export** panel, Build ▸ Export…) turns a project into a macOS
`.app` (on Windows and Linux: a folder) that runs on its own: no Studio, no repository, no Cargo.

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
icon       = "branding/icon.png"   # a square PNG (512 px or more) or a ready .icns
category   = "public.app-category.games"
author     = "Studio Name"         # makes the default copyright line
copyright  = "© 2026 Studio Name"
description = "One or two sentences."
min_macos  = "12.0"                # LSMinimumSystemVersion
strip      = true                  # strip symbols from the bundled binary (default on)
zip        = false                 # also write the zip (the CLI's --zip wins)
prune      = true                  # ship only what is reached (default on)
auto_bump  = false                 # add one to `build` after every successful export
out        = "dist/mac"            # the output folder (default dist/<profile>)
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

**Stripping.** The bundled copy of the binary is stripped (`strip`) before the ad-hoc signature, so
Cargo's own build is left alone. Volley's release binary goes from 249 MB to 154 MB; a template's from
211.6 MB to 130.0 MB (bundle 211.6 MB → 130.1 MB). Backtraces lose their symbol names. Turn it off with
`strip = false`, the switch in the panel, or `prism export --no-strip`. The report says
"stripped from X".

**Builds log.** Every successful export appends to `<out>/.prism-builds.json` (the last 60); the panel
lists it, plus any `.app` or `.zip` in the folder that it does not know.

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

The export builds **natively**: run on macOS it makes the `.app`, on Windows a folder with the `.exe`,
on Linux a folder with the binary. `--platform` names the platform (`windows-x86_64`, `linux-x86_64`,
`macos-aarch64`); the host's is built here, another one is refused unless `--binary FILE` brings a
binary built elsewhere (then only the packaging runs: cook, folder, icon, archive).

```
Pavio/                        (Windows: pavio.exe, Linux: pavio)
  pavio[.exe]   Pavio.ico|png   assets/…   scripts/…   prism-export.json
```

The game finds `assets/` beside its executable (`project_root()`), so the folder runs from anywhere.
Windows gets `<Title>.ico` made from the `[export] icon` PNG (a PNG inside an ICO; a ready `.ico` is
copied), Linux `<Title>.png`; neither is embedded in the executable. There is no plist, no signature
and, on Windows, nothing to strip (the symbols live in the `.pdb`); on Linux the binary is stripped.
`--zip` writes `<name>-<version>-<build>-<platform>.zip` (Windows, through its own `tar`) or `.tar.gz`
(Linux, which keeps the executable bit).

Building for Windows or Linux from another OS is not done here (a linker for the target:
`cargo-xwin`, `cargo zigbuild`); a CI machine of that OS is the simple way (GitHub Actions
`windows-latest` / `ubuntu-latest`, see Pavio's `.github/workflows/build.yml`), and the binary of a
cross build can be packaged with `--binary`.

| Platform | Status |
|---|---|
| `macos-aarch64` | built on an Apple silicon Mac: `.app`, ad-hoc signed |
| `linux-x86_64` | built on Linux: folder (checked in GitHub Actions) |
| `windows-x86_64` | built on Windows: folder (checked in GitHub Actions) |
| `macos-x86_64` | `rustup target add x86_64-apple-darwin`, then the same pipeline; a universal binary needs `lipo` |

## Android (`--platform android`)

```bash
prism export --platform android              # dist/release/Title-android/Title-1.0.0-1.apk
prism export --platform android --install    # and puts it on the connected phone or emulator, and starts it
```

In the Studio: *Export*, **Platform: Android**, then *Install on phone*. `[export] platform = "android"` in `Prism.toml` makes it what
`prism export` does without `--platform`.

What the computer needs, once:

1. a JDK, 17 or newer (`brew install --cask temurin`);
2. the Android SDK with an NDK. With [Android Studio](https://developer.android.com/studio): *SDK Manager ▸ SDK Tools*, tick *NDK (Side by side)*, *Android SDK Build-Tools* and *Android SDK Platform-Tools*. Without it: `brew install --cask android-commandlinetools`, then install `platform-tools`, `platforms/android-36`, `build-tools/36.0.0` and `ndk/29.0.14206865` with its `android sdk install`. `ANDROID_HOME` says where the SDK is when it is in another place;
3. `rustup target add aarch64-linux-android`.

Gradle is downloaded by the first export (into `~/.prism/tools/`, checked against its checksum). About 5 GB in all, and 4 GB more for an emulator.

- **The entry point.** An Android app loads the game as a library: `#[bevy_main]` on the line above `fn main()`. New projects have it; the export says so when it is missing. `project_root()` is `""` on Android, as on the web (see the template's `main.rs`).
- **The files.** Scripts, scenes, UI documents and the input map go into the library; images, sounds and models into the APK's `assets/`.
- **The app.** The name, version, build number and icon are those of `[export]`; `identifier` is the application id (a `-` becomes `_`). Do not change it after the first upload to the store.
- **The screen.** `[export.android] orientation = "landscape"` (the default), `"portrait"` or `"any"`.
- **The size.** A release build is made for a small download: link-time optimisation and `opt-level = "s"`, with Gobo, the entity
  system and the physics still at full speed. `[export.android] small = false` takes the game's own `[profile.release]`.
- **Saves** go to the app's own folder, and go away with the app. What is not written yet is written when the player leaves the app.
- **Fingers.** The package `prism.touch` puts sticks and buttons on the screen that drive the input actions.
- **Vibration, notifications, sharing**: the package `prism.phone`.
- **Ads.** The package `prism.ads`. Your app id goes into `[export.android.meta_data]`, which is the `<meta-data>` of the app; its values come before a package's.
- **Which phones.** 64-bit ARM, Android 9 or newer, Vulkan 1.1.

**The key.** Without one the APK is signed with a debug key: it installs, but the Play Store does not take it. For the store, make a key once and keep it (and its password) safe, outside the project: without it no update is possible.

```bash
keytool -genkeypair -v -keystore ~/keys/my-game.jks -alias my-game -keyalg RSA -keysize 4096 -validity 10000
export PRISM_ANDROID_KEYSTORE=~/keys/my-game.jks PRISM_ANDROID_KEY_ALIAS=my-game
export PRISM_ANDROID_KEYSTORE_PASSWORD=…        # never in a file of the project
prism export --platform android                 # an .apk, and the .aab for the store
```

**The emulator** shows that the game works, not how fast it is: it draws with the computer's graphics chip. `adb logcat` has what the game prints.

## The web (`--platform web`)

```bash
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version <the wasm-bindgen version in the game's Cargo.lock> --locked
brew install binaryen          # optional: wasm-opt -Oz shrinks the binary
prism export --platform web --zip
```

`Title-web/` holds `index.html`, `<bin>.js` and `<bin>_bg.wasm` (wasm-bindgen `--target web`) and
`assets/`; `--zip` zips the folder's contents (index.html at the root), which is what itch.io takes
for an HTML game. Serve the folder over HTTP to try it (`python3 -m http.server -d "Title-web"`).
If the CLI is elsewhere, `WASM_BINDGEN=/path/to/wasm-bindgen`. The export checks the CLI's
version against `Cargo.lock` before it compiles.

- A browser has no disk: the scripts and the text files the Gobo plugins read (scenes, UI style
  sheets, the input map, fonts) are packed into the binary (`GOBO_PACK`, `gobo_core::vfs`). Images,
  sounds and models stay files, fetched over HTTP. The template's `project_root()` is `""` on wasm
  and `AssetMetaCheck::Never` there (no `.meta` 404s).
- Rendering is WebGPU (`bevy_gobo` turns on Bevy's `webgpu` on wasm): Prism needs compute shaders;
  WebGL 2 is not supported. Chrome, Edge and Safari 26 have WebGPU; Firefox has it behind a flag.
- Audio is `bevy_gobo`'s engine on Web Audio (`cpal`); the page resumes it on the first click or key.
- The save is in the browser's `localStorage`, for the address of the page: another address, another browser or a private window starts anew.
- The inspector's renderer-buffer overlay (`bevy_dev_tools`) is left out on the web.

## In the Studio

The Export panel is a settings form in the style of Properties, in sections:

- **Identity**: name, bundle id, version, build number (with **Bump build** and *Auto-bump*), author,
  copyright.
- **Icon**: a preview, **Choose…** (a PNG or an ICNS; one from outside the project is copied into
  `branding/`), **Generate .icns** from a PNG, **Clear**.
- **Metadata**: description, category, minimum macOS.
- **Build**: profile, its Cargo features, **strip symbols**, zip.
- **Assets**: "Prune unreferenced", a summary (files and bytes that ship, what was dropped, by kind),
  expandable to the list of dropped assets with the reason.
- **Output**: the folder (**Choose…**, **Open folder**) and the builds made so far, with sizes.

Everything edited is written to `[export]` in Prism.toml and is one step of **Undo (project)**: text
is written when the field loses the focus or on Enter, switches and pickers at once; the reset arrow
removes the key (the default shows). Each field is checked while you type with the same rules as the
CLI (reverse-DNS bundle id, `1.2.3` version, build 0..999999, an existing square icon, minimum macOS
10.13..30, an output that is a folder); a refused text shows its error under the field and is **not
written**, and **Export** is disabled while one is refused.

A footer stays at the bottom of the panel: the status line, the progress bar (Cargo's `N/M`), the stage
chips, **Cancel**, **Reveal in Finder** (the zip if there is one), **Run build** (`open -n`) and
**Export**. **Cancel** stops Cargo and removes the partial bundle. The check's problems, the report and
the log tail are under the form. `PRISM_STUDIO_CHECK` makes Reveal and Run only record what they would
have opened.

## Checked by

`cargo test -p prism_studio_core export` (planner units, integration: a real bundle, dry run, blocks,
studio feature stripped), `cargo test -p prism_cli --test cli export`, and the scenario
`PRISM_STUDIO_CHECK_ONLY=export` (a template exported from the panel, copied away and launched, a
cancelled export, the form: editing, inline errors, persistence, undo, the icon, the assets summary, the
builds list, stripped against unstripped sizes). The standalone proof of Volley, Halflight and a template is in
`docs/studio-s14-results.md`.

## Not yet

Cross-compiling for Windows/Linux, Intel Mac exports, an icon embedded in the `.exe`, an AppImage or installer, notarisation and a Developer ID signature, an installer (`.dmg`),
Gobo bytecode.
