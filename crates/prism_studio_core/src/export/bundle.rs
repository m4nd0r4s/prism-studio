//! The macOS `.app` bundle (S14): `Info.plist`, the icon, the copy of the game's files, an ad-hoc
//! signature and the optional zip.
//!
//! ```text
//! Halflight.app/Contents/
//! ├─ Info.plist                 name, identifier, version, build number, icon
//! ├─ MacOS/halflight            the release binary (no `studio` feature)
//! └─ Resources/
//!    ├─ AppIcon.icns            made from [export] icon with `sips` and `iconutil`
//!    ├─ assets/ …               the assets that are referenced (the plan), project layout kept
//!    ├─ scripts/ …              the Gobo scripts, as source (verified by `prism check`)
//!    └─ prism-export.json       what was exported
//! ```
//!
//! The game finds `Resources/` at run time from its executable (docs/export.md, `project_root`).

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

/// What `Info.plist` says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlistInfo {
    pub executable: String,
    pub title: String,
    pub identifier: String,
    pub version: String,
    pub build: u32,
    pub icon: bool,
    pub category: Option<String>,
    pub copyright: Option<String>,
    pub description: Option<String>,
    pub min_macos: String,
}

fn xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

pub fn info_plist(i: &PlistInfo) -> String {
    let mut rows: Vec<(&str, String)> = vec![
        ("CFBundleDevelopmentRegion", "en".into()),
        ("CFBundleExecutable", i.executable.clone()),
        ("CFBundleIdentifier", i.identifier.clone()),
        ("CFBundleInfoDictionaryVersion", "6.0".into()),
        ("CFBundleName", i.title.clone()),
        ("CFBundleDisplayName", i.title.clone()),
        ("CFBundlePackageType", "APPL".into()),
        ("CFBundleShortVersionString", i.version.clone()),
        ("CFBundleVersion", i.build.to_string()),
        ("LSMinimumSystemVersion", i.min_macos.clone()),
        ("NSPrincipalClass", "NSApplication".into()),
    ];
    if i.icon {
        rows.push(("CFBundleIconFile", "AppIcon".into()));
    }
    if let Some(c) = &i.category {
        rows.push(("LSApplicationCategoryType", c.clone()));
    }
    if let Some(c) = i.copyright.as_ref().filter(|c| !c.is_empty()) {
        rows.push(("NSHumanReadableCopyright", c.clone()));
    }
    if let Some(d) = i.description.as_ref().filter(|d| !d.is_empty()) {
        rows.push(("NSHumanReadableDescription", d.clone()));
    }
    let mut out = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\">\n<dict>\n",
    );
    for (k, v) in rows {
        out.push_str(&format!(
            "\t<key>{k}</key>\n\t<string>{}</string>\n",
            xml(&v)
        ));
    }
    out.push_str("\t<key>NSHighResolutionCapable</key>\n\t<true/>\n</dict>\n</plist>\n");
    out
}

/// Copy `src` to `dst` (a directory tree, **following symlinks**: `scripts/pkg/<id>` is a link to
/// the package's modules), skipping what `skip` says (given the path relative to `src`).
/// Returns `(files, bytes)`. `cancel` is polled between files.
pub fn copy_tree(
    src: &Path,
    dst: &Path,
    skip: &dyn Fn(&Path) -> bool,
    cancel: &dyn Fn() -> bool,
) -> io::Result<(usize, u64)> {
    fn walk(
        src: &Path,
        dst: &Path,
        rel: &Path,
        skip: &dyn Fn(&Path) -> bool,
        cancel: &dyn Fn() -> bool,
        out: &mut (usize, u64),
    ) -> io::Result<()> {
        let mut entries: Vec<_> = fs::read_dir(src.join(rel))?.collect::<Result<_, _>>()?;
        entries.sort_by_key(|e| e.file_name());
        for e in entries {
            if cancel() {
                return Err(io::Error::new(io::ErrorKind::Interrupted, "cancelled"));
            }
            let rel = rel.join(e.file_name());
            if skip(&rel) {
                continue;
            }
            let meta = fs::metadata(e.path())?; // follows links
            if meta.is_dir() {
                fs::create_dir_all(dst.join(&rel))?;
                walk(src, dst, &rel, skip, cancel, out)?;
            } else if meta.is_file() {
                out.1 += fs::copy(e.path(), dst.join(&rel))?;
                out.0 += 1;
            }
        }
        Ok(())
    }
    let mut out = (0, 0);
    fs::create_dir_all(dst)?;
    walk(src, dst, Path::new(""), skip, cancel, &mut out)?;
    Ok(out)
}

/// The size of everything under `dir`.
pub fn dir_bytes(dir: &Path) -> u64 {
    let mut total = 0;
    let Ok(rd) = fs::read_dir(dir) else { return 0 };
    for e in rd.flatten() {
        match e.metadata() {
            Ok(m) if m.is_dir() => total += dir_bytes(&e.path()),
            Ok(m) => total += m.len(),
            Err(_) => {}
        }
    }
    total
}

fn run(cmd: &mut Command) -> Result<(), String> {
    let name = cmd.get_program().to_string_lossy().into_owned();
    match cmd.output() {
        Ok(o) if o.status.success() => Ok(()),
        Ok(o) => Err(format!(
            "{name}: {}",
            String::from_utf8_lossy(&o.stderr).trim()
        )),
        Err(e) => Err(format!("{name}: {e}")),
    }
}

/// `AppIcon.icns` from a PNG, with `sips` and `iconutil` (both ship with macOS).
pub fn make_icns(png: &Path, out: &Path, scratch: &Path) -> Result<(), String> {
    let set = scratch.join("AppIcon.iconset");
    fs::create_dir_all(&set).map_err(|e| e.to_string())?;
    for (px, name) in [
        (16, "icon_16x16"),
        (32, "icon_16x16@2x"),
        (32, "icon_32x32"),
        (64, "icon_32x32@2x"),
        (128, "icon_128x128"),
        (256, "icon_128x128@2x"),
        (256, "icon_256x256"),
        (512, "icon_256x256@2x"),
        (512, "icon_512x512"),
        (1024, "icon_512x512@2x"),
    ] {
        run(Command::new("sips")
            .args(["-z", &px.to_string(), &px.to_string()])
            .arg(png)
            .arg("--out")
            .arg(set.join(format!("{name}.png"))))?;
    }
    run(Command::new("iconutil")
        .args(["-c", "icns"])
        .arg(&set)
        .arg("-o")
        .arg(out))
}

/// Strips the symbols of the binary at `binary` (the copy in the bundle: the build in Cargo's
/// target directory is left alone). `strip` ships with macOS; the signature is made afterwards.
pub fn strip_binary(binary: &Path) -> Result<(), String> {
    run(Command::new("strip").arg(binary))
}

/// An ad-hoc signature, so the bundle's `Info.plist` and resources are sealed and the binary
/// runs on Apple silicon without a developer identity.
pub fn sign_adhoc(app: &Path) -> Result<(), String> {
    run(Command::new("codesign")
        .args(["--force", "--sign", "-", "--timestamp=none"])
        .arg(app))
}

/// The archive of a bundle or folder: `ditto` on macOS (keeps the bundle's structure and permissions),
/// a `.tar.gz` on Linux (keeps the executable bit), a `.zip` through Windows' own `tar` on Windows.
pub fn zip(app: &Path, zip: &Path) -> Result<(), String> {
    let _ = fs::remove_file(zip);
    if cfg!(target_os = "macos") {
        return run(Command::new("ditto")
            .args(["-c", "-k", "--keepParent"])
            .arg(app)
            .arg(zip));
    }
    let parent = app.parent().unwrap_or(Path::new("."));
    let name = app.file_name().unwrap_or_default();
    let flags = if cfg!(windows) { "-acf" } else { "-czf" };
    run(Command::new("tar")
        .arg(flags)
        .arg(zip)
        .arg("-C")
        .arg(parent)
        .arg(name))
}

/// The archive's file extension for a platform's folder or bundle.
pub fn archive_ext(os: super::Os) -> &'static str {
    match os {
        super::Os::Linux => "tar.gz",
        _ => "zip",
    }
}

/// A Windows `.ico` that holds one PNG (the format Windows has read since Vista): the 6-byte header,
/// one 16-byte directory entry, then the PNG as it is. A size of 256 or more is written as 0.
pub fn ico_from_png(png: &[u8]) -> Result<Vec<u8>, String> {
    const SIGNATURE: &[u8] = &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    if png.len() < 24 || &png[..8] != SIGNATURE || &png[12..16] != b"IHDR" {
        return Err("not a PNG".into());
    }
    let w = u32::from_be_bytes([png[16], png[17], png[18], png[19]]);
    let h = u32::from_be_bytes([png[20], png[21], png[22], png[23]]);
    if w == 0 || h == 0 {
        return Err("a PNG with no size".into());
    }
    let byte = |n: u32| if n >= 256 { 0 } else { n as u8 };
    let mut out = Vec::with_capacity(22 + png.len());
    out.extend_from_slice(&[0, 0, 1, 0, 1, 0]); // reserved, type 1 (icon), one image
    out.extend_from_slice(&[byte(w), byte(h), 0, 0]); // width, height, no palette, reserved
    out.extend_from_slice(&1u16.to_le_bytes()); // colour planes
    out.extend_from_slice(&32u16.to_le_bytes()); // bits per pixel
    out.extend_from_slice(&(png.len() as u32).to_le_bytes());
    out.extend_from_slice(&22u32.to_le_bytes()); // where the image starts
    out.extend_from_slice(png);
    Ok(out)
}

/// The architecture word of the host (`aarch64`).
pub fn host_arch() -> &'static str {
    std::env::consts::ARCH
}

pub fn app_dir(out: &Path, title: &str) -> PathBuf {
    out.join(format!("{title}.app"))
}

/// What an export makes for `os`: the `.app` on macOS, a folder named after the title elsewhere.
pub fn bundle_dir(out: &Path, title: &str, os: super::Os) -> PathBuf {
    match os {
        super::Os::Mac => app_dir(out, title),
        super::Os::Web => out.join(format!("{title}-web")),
        super::Os::Android => out.join(format!("{title}-android")),
        _ => out.join(title),
    }
}

/// Where the executable goes inside what [`bundle_dir`] made.
pub fn binary_dir(bundle: &Path, os: super::Os) -> PathBuf {
    match os {
        super::Os::Mac => bundle.join("Contents/MacOS"),
        _ => bundle.to_path_buf(),
    }
}

/// Where `assets/`, `scripts/` and `prism-export.json` go: `Contents/Resources` on macOS, beside the
/// executable elsewhere (the game looks for `assets/` next to its binary).
pub fn resources_dir(bundle: &Path, os: super::Os) -> PathBuf {
    match os {
        super::Os::Mac => bundle.join("Contents/Resources"),
        _ => bundle.to_path_buf(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info() -> PlistInfo {
        PlistInfo {
            executable: "halflight".into(),
            title: "Half & <Light>".into(),
            identifier: "dev.prism.halflight".into(),
            version: "1.2.0".into(),
            build: 42,
            icon: true,
            category: Some("public.app-category.games".into()),
            copyright: Some("© 2026 Half & Co".into()),
            description: Some("A game".into()),
            min_macos: "13.0".into(),
        }
    }

    #[test]
    fn the_plist_carries_name_version_build_and_escapes() {
        let p = info_plist(&info());
        assert!(p.contains("<key>CFBundleName</key>\n\t<string>Half &amp; &lt;Light&gt;</string>"));
        assert!(p.contains("<key>CFBundleShortVersionString</key>\n\t<string>1.2.0</string>"));
        assert!(p.contains("<key>CFBundleVersion</key>\n\t<string>42</string>"));
        assert!(p.contains("<key>CFBundleIconFile</key>"));
        assert!(p.contains("LSApplicationCategoryType"));
        assert!(p.contains("<key>LSMinimumSystemVersion</key>\n\t<string>13.0</string>"));
        assert!(p.contains(
            "<key>NSHumanReadableCopyright</key>\n\t<string>© 2026 Half &amp; Co</string>"
        ));
        assert!(p.contains("NSHumanReadableDescription"));
        let none = info_plist(&PlistInfo {
            icon: false,
            category: None,
            copyright: None,
            description: Some(String::new()),
            ..info()
        });
        assert!(!none.contains("CFBundleIconFile"));
        assert!(!none.contains("LSApplicationCategoryType"));
        assert!(!none.contains("NSHumanReadable"));
    }

    #[test]
    fn an_ico_holds_the_png_and_says_its_size() {
        let mut png = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 13];
        png.extend_from_slice(b"IHDR");
        png.extend_from_slice(&64u32.to_be_bytes());
        png.extend_from_slice(&512u32.to_be_bytes());
        png.extend_from_slice(&[8, 6, 0, 0, 0]);
        let ico = ico_from_png(&png).unwrap();
        assert_eq!(&ico[..6], &[0, 0, 1, 0, 1, 0]);
        assert_eq!(
            (ico[6], ico[7]),
            (64, 0),
            "64 wide, 512 high is written as 0"
        );
        assert_eq!(
            u32::from_le_bytes([ico[14], ico[15], ico[16], ico[17]]),
            png.len() as u32
        );
        assert_eq!(u32::from_le_bytes([ico[18], ico[19], ico[20], ico[21]]), 22);
        assert_eq!(&ico[22..], &png[..]);
        assert!(ico_from_png(b"not a png at all, sorry......").is_err());
    }

    #[test]
    fn the_layout_follows_the_platform() {
        use super::super::Os;
        let (out, app) = (Path::new("o"), Path::new("o/Game"));
        assert_eq!(bundle_dir(out, "Game", Os::Windows), app);
        assert_eq!(bundle_dir(out, "Game", Os::Mac), Path::new("o/Game.app"));
        assert_eq!(binary_dir(app, Os::Linux), app);
        assert_eq!(resources_dir(app, Os::Windows), app);
        assert_eq!(
            resources_dir(Path::new("o/Game.app"), Os::Mac),
            Path::new("o/Game.app/Contents/Resources")
        );
        assert_eq!(Os::Windows.exe_name("game"), "game.exe");
        assert_eq!(Os::of("linux-x86_64"), Some(Os::Linux));
        assert_eq!(Os::of("plan9-mips"), None);
    }

    #[cfg(unix)]
    #[test]
    fn copy_tree_follows_links_and_skips() {
        let d = tempfile::tempdir().unwrap();
        let (src, lib, dst) = (d.path().join("s"), d.path().join("lib"), d.path().join("d"));
        fs::create_dir_all(src.join("sub")).unwrap();
        fs::create_dir_all(&lib).unwrap();
        fs::write(src.join("a.gobo"), "aa").unwrap();
        fs::write(src.join("host.goboi"), "zz").unwrap();
        fs::write(src.join("sub/b.gobo"), "bbb").unwrap();
        fs::write(lib.join("l.gobo"), "llll").unwrap();
        std::os::unix::fs::symlink(&lib, src.join("pkg")).unwrap();
        let skip = |p: &Path| p.extension().is_some_and(|e| e == "goboi");
        let (n, bytes) = copy_tree(&src, &dst, &skip, &|| false).unwrap();
        assert_eq!((n, bytes), (3, 9));
        assert!(dst.join("pkg/l.gobo").is_file(), "the link is followed");
        assert!(!dst.join("host.goboi").exists());
        assert_eq!(dir_bytes(&dst), 9);
        let err = copy_tree(&src, &d.path().join("c"), &skip, &|| true).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::Interrupted);
    }
}
