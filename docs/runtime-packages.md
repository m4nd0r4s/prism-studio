# Runtime packages (K3)

A package of kind `runtime` ships code that runs in the game: Rust Bevy plugins, Gobo host
modules (with a generated `host.goboi`) and pure-Gobo libraries. No common provider interface
exists; a plugin such as Rapier exposes its own API.

## Where the code goes

Studio and CLI generate a crate at `<project>/.prism/gen/prism_packages`:

- one path dependency per runtime package, pointing at its `crate/` in the registry cache
  (`~/.prism`);
- for a package whose crate builds on another package's crate, a manifest of its own
  (`crates/<id>/Cargo.toml`): the same sources, with the path dependency at the version this project
  has. In your package write the path as it is in your checkout
  (`prism_motion = { path = "../../prism.motion/crate" }`) and the package in `depends`;
- one `PrismPackagesPlugin` that adds every package's plugin (`[rust] plugin` in `package.toml`,
  default `PrismPackagePlugin`). `[rust] category = "Physics (Rapier)"` names the Add Component
  category of the crate's components (default `Game (<crate>)`).

It lives under `.prism/` so it is clearly tool-owned, and is git-ignored because it holds
machine-specific absolute paths. It is regenerated on install, remove, update and project open
(`prism check` warns `packages/runtime-crate` when it is stale).

## Opting in (once)

`prism new` does this. For an existing game:

```toml
[dependencies]
prism_packages = { path = ".prism/gen/prism_packages" }

[patch.crates-io]   # package crates name bevy_gobo / gobo / bevy_prism by version
bevy_prism = { path = "<prism>/crates/bevy_prism" }   # for packages that ship materials or post effects
bevy_gobo = { path = "<gobo>/bevy/bevy_gobo" }
gobo = { path = "<gobo>/crates/gobo" }
```

```rust
app.add_plugins(prism_packages::PrismPackagesPlugin); // after the Gobo plugins
```

`prism new --gobo-path <gobo>` writes the `[patch]`. `prism check` warns `packages/runtime-wiring`
when the dependency or the plugin is missing.

## Installing

- Studio: Marketplace, Install; a card says "This runs native code in your game" and lists the
  crate's dependencies; "Install and rebuild" applies. CLI: `prism pkg install <id> --yes`
  (without a tty and without `--yes` it refuses); `--no-build` skips the rebuild.
- `requires` (studio, prism, gobo, bevy) is checked against the project; mismatches are refused
  with both versions ("requires Bevy ^0.19, this project uses Bevy 0.20").
- One History step covers Prism.toml, `prism.lock` and the generated files; Undo restores them.
- The lock hash covers `crate/` sources; `prism check` reports `packages/hash` on tampering.
- Build errors are attributed: `error[E…] in package <id> (crate <name>): …`.
- After a rebuild, the game's schema dump (`.prism/schema/game.json`) adds the package's
  reflected components to Add Component (category "Game (<crate>)") and Properties.

## Gobo side

The plugin registers host modules; `host.goboi` (generated with `UPDATE_GOBOI=1` or the interface
test) is read by the LSP, giving completion and hover. Pure-Gobo files appear under
`scripts/pkg/<id>/` (git-ignored symlink); scripts `use` them.

## Authoring

`prism pkg new --kind runtime <id>` writes a runnable template: `crate/` (Cargo.toml, reflected
component, host module, plugin, interface test), `scripts/lib.gobo`, `scripts/host.goboi`, README.
Dev loop: `prism pkg install --path <dir> --link --yes`, `cargo test -p <crate>` in the game,
`UPDATE_GOBOI=1` to regenerate the interface. Crate names that start with `prism_` are listed in
Add Component only because they belong to an installed runtime package.

### Android

What only Java can do (an ad network, a store) a runtime package brings with an `[android]` table in `package.toml`;
`prism export --platform android` puts it into the app, other exports do not look at it:

```toml
[android]
java = "android/java/"                                             # the package's own classes
dependencies = ["com.google.android.gms:play-services-ads:25.6.0"] # group:name:version, from Google's Maven and Maven Central
permissions = ["android.permission.INTERNET"]
providers = ["dev.prism.phone.Pictures"]                           # classes that hand a file to another app (<application id>.pictures)
[android.meta_data]                                                # a project can say another value
"com.example.KEY" = "the value for trying it"
```

The crate calls the classes with `jni` (`packages/prism.ads/crate/src/device.rs`): `bevy::android::ANDROID_APP` has the VM and the
activity. A thread of Rust's own does not find the app's classes by name: ask the activity's class loader. The install
confirmation names the libraries and the permissions.

Example: `packages/prism.tween-extras` (`Bob` component, `tweenx::{bob, stop_bob, pop}`,
`juice.gobo`), used by Volley's gems and shots.

## Limits

- A shader that a package ships is a project file once the package is installed
  (`assets/packages/<id>/…`, see `docs/plugins-and-marketplace.md`, "Package assets"), so a material
  names it by that path like any shader of the project. (Before 2026-12-15 it was mounted at
  `pkg://`, which Prism cannot load as a module.)
- Exports (`prism export`, `docs/export.md`): a runtime package is compiled into the game, its assets are vendored under `assets/packages/<id>/` and ship like any asset. A package that reads files itself must look in `Contents/Resources` of the `.app` too (`prism.physics-rapier` does).
