//! The web export (`prism export --platform web`): what is different from a desktop bundle.
//!
//! ```text
//! Title-web/
//!   index.html          loads the game (a canvas filling the page)
//!   <bin>.js            wasm-bindgen's glue (`--target web`)
//!   <bin>_bg.wasm       the game
//!   assets/             the cooked assets, fetched over HTTP by Bevy's asset server
//!   prism-export.json
//! ```
//!
//! The browser has no files: the Gobo scripts and the text files the Gobo plugins read directly
//! (scenes, UI style sheets, the input map, fonts) are packed into one blob ([`pack`]) that the
//! build embeds (`GOBO_PACK`, `bevy_gobo`'s build script) and mounts at startup (`gobo_core::vfs`).
//! The game's `project_root()` is `""` on wasm (the templates write it so), so `scripts/game.gobo`
//! and `assets/ui/menu.ui.ron` are found in the pack.
//!
//! Audio: Bevy's own `audio` feature stays off (as on desktop); `bevy_gobo`'s engine (Firewheel
//! through `bevy_seedling`) uses the Web Audio backend of `cpal` on wasm. Browsers only start audio
//! after a user gesture, so `index.html` resumes the audio contexts on the first click or key.
//!
//! Tools: `rustup target add wasm32-unknown-unknown` and `cargo install wasm-bindgen-cli` (the
//! version of the game's `wasm-bindgen` crate). `wasm-opt` (binaryen), when on PATH, shrinks the
//! binary (`-Oz`).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The Rust target of a web build.
pub const TARGET: &str = "wasm32-unknown-unknown";

/// Extensions of the files packed into the binary: what the Gobo plugins read without the asset
/// server. Images, sounds and models stay files, fetched over HTTP.
pub const PACKED_EXT: &[&str] = &[
    "gobo", "goboi", "ron", "toml", "json", "txt", "lang", "ttf", "otf",
];

/// Whether `rel` (a path inside the staged bundle) goes into the pack.
pub fn packed(rel: &str) -> bool {
    if rel.starts_with("scripts/") {
        return true;
    }
    rel.starts_with("assets/")
        && Path::new(rel)
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| PACKED_EXT.contains(&e.to_ascii_lowercase().as_str()))
}

/// The pack of the staged bundle `dir` (relative paths with `/`), in `gobo_core::vfs`'s format.
/// Returns the blob and the number of files.
pub fn pack(dir: &Path) -> std::io::Result<(Vec<u8>, usize)> {
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    fn walk(root: &Path, dir: &Path, out: &mut Vec<(String, Vec<u8>)>) -> std::io::Result<()> {
        let mut entries: Vec<_> = fs::read_dir(dir)?.flatten().map(|e| e.path()).collect();
        entries.sort();
        for p in entries {
            if p.is_dir() {
                walk(root, &p, out)?;
                continue;
            }
            let rel = p
                .strip_prefix(root)
                .unwrap_or(&p)
                .to_string_lossy()
                .replace('\\', "/");
            if packed(&rel) {
                out.push((rel, fs::read(&p)?));
            }
        }
        Ok(())
    }
    walk(dir, dir, &mut files)?;
    let n = files.len();
    let blob = gobo_core::vfs::encode_pack(files.iter().map(|(p, d)| (p.as_str(), d.as_slice())));
    Ok((blob, n))
}

/// The `index.html` of a web export. `bin` is the wasm-bindgen output name.
pub fn index_html(title: &str, bin: &str) -> String {
    let title = title
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{title}</title>
<style>
  html, body {{ margin: 0; height: 100%; background: #000; overflow: hidden; }}
  canvas {{ display: block; width: 100% !important; height: 100% !important; outline: none; }}
  #prism-loading {{ position: fixed; inset: 0; display: flex; align-items: center; justify-content: center;
    color: #aaa; font: 14px sans-serif; pointer-events: none; }}
</style>
</head>
<body>
<div id="prism-loading">Loading {title}…</div>
<script type="module">
  // Browsers start audio only after a user gesture: resume every audio context on the first one.
  const contexts = [];
  for (const C of [window.AudioContext, window.webkitAudioContext].filter(Boolean)) {{
    const Orig = C;
    const Wrapped = function (...a) {{ const c = new Orig(...a); contexts.push(c); return c; }};
    Wrapped.prototype = Orig.prototype;
    if (C === window.AudioContext) window.AudioContext = Wrapped; else window.webkitAudioContext = Wrapped;
  }}
  const resume = () => contexts.forEach(c => c.state !== "running" && c.resume());
  ["pointerdown", "keydown", "touchstart"].forEach(e => document.addEventListener(e, resume));
  import init from "./{bin}.js";
  init().catch(e => {{
    // Bevy leaves the event loop by throwing; that is not a failure
    if (!String(e).includes("Using exceptions for control flow")) {{
      document.getElementById("prism-loading").textContent = "The game failed to start: " + e;
      throw e;
    }}
  }});
  const hide = () => document.querySelector("canvas")
    ? document.getElementById("prism-loading").remove() : setTimeout(hide, 100);
  hide();
</script>
</body>
</html>
"#
    )
}

/// Run `wasm-bindgen --target web` on `wasm`, writing `<bin>.js` and `<bin>_bg.wasm` into `dir`;
/// then `wasm-opt -Oz` when it is installed. Returns a note per optional step that was skipped.
pub fn bindgen(
    wasm: &Path,
    dir: &Path,
    bin: &str,
    want: Option<&str>,
) -> Result<Vec<String>, String> {
    let tool = find_bindgen(want)?;
    let out = Command::new(&tool)
        // the function names are half the file; a browser does not need them
        .args([
            "--target",
            "web",
            "--no-typescript",
            "--remove-name-section",
        ])
        .args(["--remove-producers-section", "--out-name", bin, "--out-dir"])
        .arg(dir)
        .arg(wasm)
        .output()
        .map_err(|e| format!("cannot run {}: {e}", tool.display()))?;
    if !out.status.success() {
        return Err(format!(
            "wasm-bindgen failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    let mut notes = Vec::new();
    let bg = dir.join(format!("{bin}_bg.wasm"));
    match which("wasm-opt") {
        Some(opt) => {
            let tmp = dir.join(format!("{bin}_bg.opt.wasm"));
            let r = Command::new(opt)
                .args(["-Oz", "--enable-bulk-memory", "--enable-nontrapping-float-to-int", "-o"])
                .arg(&tmp)
                .arg(&bg)
                .output();
            match r {
                Ok(o) if o.status.success() => {
                    fs::rename(&tmp, &bg).map_err(|e| e.to_string())?;
                }
                Ok(o) => {
                    let _ = fs::remove_file(&tmp);
                    notes.push(format!(
                        "wasm-opt failed, the binary is not optimised: {}",
                        String::from_utf8_lossy(&o.stderr).trim()
                    ));
                }
                Err(e) => notes.push(format!("cannot run wasm-opt: {e}")),
            }
        }
        None => notes.push(
            "wasm-opt (binaryen) is not on PATH: the binary is not shrunk (`brew install binaryen`)"
                .into(),
        ),
    }
    Ok(notes)
}

/// The version of the `wasm-bindgen` crate in a `Cargo.lock` (the CLI must be the same).
pub fn locked_bindgen_version(lock: &str) -> Option<String> {
    let mut lines = lock.lines();
    while let Some(l) = lines.next() {
        if l.trim() == "name = \"wasm-bindgen\"" {
            let v = lines.next()?.trim();
            return v
                .strip_prefix("version = \"")
                .and_then(|v| v.strip_suffix('"'))
                .map(str::to_string);
        }
    }
    None
}

/// The version a `wasm-bindgen` CLI says it is (`wasm-bindgen 0.2.130` → `0.2.130`).
fn tool_version(tool: &Path) -> Option<String> {
    let out = Command::new(tool).arg("--version").output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    text.split_whitespace().nth(1).map(str::to_string)
}

/// The `wasm-bindgen` to run: `$WASM_BINDGEN`, else the one on PATH (or in `~/.cargo/bin`). When
/// the game's `Cargo.lock` names a version (`want`), the tool must be that version.
pub fn find_bindgen(want: Option<&str>) -> Result<PathBuf, String> {
    let install = |v: &str| {
        format!(
            "`cargo install wasm-bindgen-cli --version {v} --locked` (or install it elsewhere with `--root <dir>` and set WASM_BINDGEN=<dir>/bin/wasm-bindgen)"
        )
    };
    let tool = std::env::var_os("WASM_BINDGEN")
        .map(PathBuf::from)
        .or_else(|| which("wasm-bindgen"))
        .ok_or_else(|| {
            format!(
                "wasm-bindgen is not installed: {}",
                install(want.unwrap_or("<the version in Cargo.lock>"))
            )
        })?;
    if let Some(want) = want
        && let Some(have) = tool_version(&tool)
        && have != want
    {
        return Err(format!(
            "{} is wasm-bindgen {have}, the game links wasm-bindgen {want}: they must match. {}",
            tool.display(),
            install(want)
        ));
    }
    Ok(tool)
}

/// A program on PATH.
pub fn which(name: &str) -> Option<PathBuf> {
    let exe = if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    };
    let path = std::env::var_os("PATH")?;
    let mut dirs: Vec<PathBuf> = std::env::split_paths(&path).collect();
    // `cargo install` puts tools here even when PATH does not have it
    if let Some(home) = std::env::var_os("CARGO_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cargo")))
    {
        dirs.push(home.join("bin"));
    }
    dirs.into_iter().map(|d| d.join(&exe)).find(|p| p.is_file())
}

/// Zip the *contents* of `dir` (itch.io wants `index.html` at the root of the zip).
pub fn zip_contents(dir: &Path, zip: &Path) -> Result<(), String> {
    let _ = fs::remove_file(zip);
    let zip = std::path::absolute(zip).map_err(|e| e.to_string())?;
    let status = if cfg!(target_os = "macos") {
        Command::new("ditto")
            .args(["-c", "-k", "--norsrc", "--noextattr"])
            .arg(dir)
            .arg(&zip)
            .status()
    } else if cfg!(windows) {
        Command::new("tar")
            .arg("-a")
            .arg("-cf")
            .arg(&zip)
            .arg("-C")
            .arg(dir)
            .arg(".")
            .status()
    } else {
        Command::new("zip")
            .arg("-qr")
            .arg(&zip)
            .arg(".")
            .current_dir(dir)
            .status()
    };
    match status {
        Ok(s) if s.success() => Ok(()),
        Ok(s) => Err(format!("the zip tool exited with {s}")),
        Err(e) => Err(format!("cannot run the zip tool: {e}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_goes_into_the_pack() {
        assert!(packed("scripts/game.gobo"));
        assert!(packed("scripts/pkg/prism.sprites/lib.gobo"));
        assert!(packed("assets/ui/theme.style.ron"));
        assert!(packed("assets/input/game.input.ron"));
        assert!(packed("assets/fonts/m6x11.TTF"));
        assert!(!packed("assets/sprites/hero.png"));
        assert!(!packed("assets/audio/hit.ogg"));
        assert!(!packed("index.html"));
    }

    #[test]
    fn the_pack_holds_the_staged_text_files() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        fs::create_dir_all(root.join("scripts/sub")).unwrap();
        fs::create_dir_all(root.join("assets/ui")).unwrap();
        fs::write(root.join("scripts/game.gobo"), "fn a() {}").unwrap();
        fs::write(root.join("scripts/sub/b.gobo"), "fn b() {}").unwrap();
        fs::write(root.join("assets/ui/menu.ui.ron"), "()").unwrap();
        fs::write(root.join("assets/ui/bg.png"), [0u8; 4]).unwrap();
        let (blob, n) = pack(root).unwrap();
        assert_eq!(n, 3);
        let files = gobo_core::vfs::decode_pack(&blob).unwrap();
        assert_eq!(files["scripts/sub/b.gobo"], b"fn b() {}");
        assert!(files.contains_key("assets/ui/menu.ui.ron"));
        assert!(!files.contains_key("assets/ui/bg.png"));
    }

    #[test]
    fn the_page_loads_the_bindgen_output() {
        let h = index_html("Portão <Rubro>", "portao_rubro");
        assert!(h.contains("import init from \"./portao_rubro.js\""));
        assert!(h.contains("Portão &lt;Rubro&gt;"));
        assert!(h.contains("resume()"));
    }

    #[test]
    fn the_bindgen_version_comes_from_the_lock() {
        let lock = "[[package]]\nname = \"wasm-bindgen\"\nversion = \"0.2.130\"\nsource = \"x\"\n";
        assert_eq!(locked_bindgen_version(lock).as_deref(), Some("0.2.130"));
        assert_eq!(locked_bindgen_version("[[package]]\nname = \"x\"\n"), None);
    }

    #[test]
    fn the_web_platform_word() {
        assert_eq!(super::super::Os::of("web"), Some(super::super::Os::Web));
        assert_eq!(super::super::Os::Web.exe_name("g"), "g.wasm");
        assert_eq!(
            super::super::bundle::bundle_dir(Path::new("o"), "G", super::super::Os::Web),
            Path::new("o/G-web")
        );
    }
}
