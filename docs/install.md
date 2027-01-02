# Install Prism Studio and make a first game

For a Mac with Apple silicon (M1 or newer) and macOS 12 or newer. Plan for 15 GB of free disk: a game is a Rust program, and what Rust builds is large.

## 1. What the Studio needs

A game is compiled on your computer, so two free tools must be there. In the Terminal:

```bash
xcode-select --install                                            # Apple's command line tools (git and the linker)
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh    # Rust, from https://rustup.rs
```

Rust 1.99 or newer is needed. If you have an older one: `rustup update stable`.

## 2. The app

1. Download `Prism-Studio-<version>-macos-arm64.zip` from the [releases](https://github.com/m4nd0r4s/prism-studio/releases), open it, and move **Prism Studio** to *Applications*.
2. Open it. macOS says that it cannot check the app: this beta is not signed with a paid Apple developer account. Click **Done**, then go to *System Settings ▸ Privacy & Security*, scroll to *Security*, and click **Open Anyway**. macOS asks once.

To check the download before you open it: `shasum -a 256 <the zip>` must print what the `.sha256` file of the release says.

## 3. A first game

1. On the Welcome screen, under **New from a template**, pick *Empty 3D* and click **Create…**. Choose a folder.
2. A short tour shows the parts of the window. You can take it again from **Help ▸ Take the tour**.
3. Press **Play** (`Cmd+R`). The first time, Cargo downloads the engine (about 400 MB) and compiles all of it: several minutes, and the Studio shows how far it is. Later it takes seconds.
4. While the game runs, open the cube's script from *Assets* and change a number. Save: the game changes without a restart.
5. `Cmd+R` again stops it.

Next: **Help ▸ Learn** lists the guides. The **Marketplace** has packages (physics, sprites, dialogue, sound and more): a package with code is compiled into your game, and the Studio says so first.

## The `prism` command

The app brings the command line too. To use it in any Terminal:

```bash
xattr -dr com.apple.quarantine "/Applications/Prism Studio.app"    # only for a downloaded copy
sudo ln -s "/Applications/Prism Studio.app/Contents/MacOS/prism" /usr/local/bin/prism
prism new my-game --template top-down-shooter
prism check my-game
```

If `/usr/local/bin` is not there: `sudo mkdir -p /usr/local/bin`.

## Where things are

| | |
| --- | --- |
| your game | the folder you chose; it is plain text, so keep it in git |
| packages | `~/.prism/` (registry and installed packages) |
| what Rust built | `target/` in the game's folder; you can delete it at any time, and the next Play builds it again |

To remove the Studio: delete the app and `~/.prism`.

## When something does not work

* **"Rust is not installed"**: do step 1, then start the Studio again.
* **`linker cc not found` or `xcrun: error`**: run `xcode-select --install`.
* **The first build stops**: open *Problems* (`Ctrl+Shift+E`). A download that broke off goes on when you press Play again.
* Anything else: [open an issue](https://github.com/m4nd0r4s/prism-studio/issues) with the version and the text of *Problems* or *Console*.
