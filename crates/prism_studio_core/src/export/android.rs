//! The Android export (`prism export --platform android`): what is different from a desktop bundle.
//!
//! ```text
//! Title-android/
//!   Title-1.0.0-1.apk    installs on a phone (`prism export --platform android --install`)
//!   Title-1.0.0-1.aab    for the Play Store, when a signing key is set
//!   prism-export.json
//! ```
//!
//! An Android app is a Java `Activity` that loads the game as a library. So the export
//!
//! 1. packs the text files the Gobo plugins read into the library, as the web export does
//!    ([`super::web::pack`]): inside an APK nothing has a path. Images, sounds and models go in as the
//!    APK's `assets/`, which Bevy's asset server reads;
//! 2. builds the game's `main.rs` as a library from a manifest made for it ([`cargo_manifest`], in
//!    `.prism/gen/android/`): the game's own `Cargo.toml` with a `cdylib`. `#[bevy_main]` above
//!    `fn main` is what makes the entry point;
//! 3. writes a small Gradle project ([`gradle_files`], in `target/android/`) and lets Gradle make the
//!    APK. Gradle is what joins the libraries of a package (an ad network's) to the app.
//!
//! Tools: a JDK (17 or newer), the Android SDK with an NDK, and the Rust target. Gradle is downloaded
//! once into `~/.prism/tools/` and checked against its checksum.
//!
//! Signing: without a key the APK gets Gradle's debug key, good for trying it. The Play Store needs
//! your own: `PRISM_ANDROID_KEYSTORE`, `PRISM_ANDROID_KEYSTORE_PASSWORD`, `PRISM_ANDROID_KEY_ALIAS`
//! and `PRISM_ANDROID_KEY_PASSWORD` (default: the keystore's). They are only ever read from the
//! environment, by Gradle: nothing of them is written to a file.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

use super::{Settings, web::which};
use crate::pkg::native::NativePackage;

/// The Rust target: every phone of the last years is arm64, and so is the emulator of an Apple silicon Mac.
pub const TARGET: &str = "aarch64-linux-android";
/// The Android name of [`TARGET`]'s processor.
pub const ABI: &str = "arm64-v8a";
/// The oldest Android that runs the game (9): Vulkan 1.1 is required from there.
pub const MIN_SDK: u32 = 28;
/// What the app is built for; the Play Store asks for a recent one.
pub const TARGET_SDK: u32 = 36;
/// The NDK to install when there is none.
pub const NDK: &str = "29.0.14206865";
/// The manifest the library is built from, relative to the project.
pub const GEN_DIR: &str = ".prism/gen/android";
/// The library in the APK: `libgame.so`.
pub const LIB: &str = "game";

const BUILD_TOOLS: &str = "36.0.0";
/// The version `android-activity` 0.6 is made for.
const GAMES_ACTIVITY: &str = "4.4.0";
const APPCOMPAT: &str = "1.7.1";
const GRADLE_PLUGIN: &str = "9.5.3";
const GRADLE: &str = "9.9.4";
const GRADLE_SHA256: &str = "b2e9488498a2495d12f499d55c9a16fc48b1961ef051d384e13276e333de9f9b";

/// The Android tools of this computer.
#[derive(Clone, Debug)]
pub struct Tools {
    pub sdk: PathBuf,
    pub ndk: PathBuf,
}

/// Where the SDK usually is, after what the environment says.
fn sdk_candidates() -> Vec<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    ["ANDROID_HOME", "ANDROID_SDK_ROOT"]
        .into_iter()
        .filter_map(std::env::var_os)
        .map(PathBuf::from)
        .chain(home.iter().map(|h| h.join("Library/Android/sdk")))
        .chain(home.iter().map(|h| h.join("Android/Sdk")))
        .chain([
            PathBuf::from("/opt/homebrew/share/android-commandlinetools"),
            PathBuf::from("/usr/local/share/android-commandlinetools"),
        ])
        .collect()
}

/// The newest NDK of an SDK folder.
fn newest_ndk(sdk: &Path) -> Option<PathBuf> {
    let number = |p: &Path| -> Vec<u32> {
        p.file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default()
            .split('.')
            .map(|n| n.parse().unwrap_or(0))
            .collect()
    };
    fs::read_dir(sdk.join("ndk"))
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.join("toolchains/llvm/prebuilt").is_dir())
        .max_by_key(|p| number(p))
}

/// The tools, or what is missing and how to get it.
pub fn find_tools() -> Result<Tools, String> {
    const HOW: &str = "see docs/export.md, \"Android\"";
    let sdk = sdk_candidates()
        .into_iter()
        .find(|d| d.join("platforms").is_dir() || d.join("ndk").is_dir())
        .ok_or_else(|| {
            format!("the Android SDK is not installed (or ANDROID_HOME does not say where): {HOW}")
        })?;
    let ndk = std::env::var_os("ANDROID_NDK_HOME")
        .map(PathBuf::from)
        .filter(|d| d.is_dir())
        .or_else(|| newest_ndk(&sdk))
        .ok_or_else(|| {
            format!(
                "the Android SDK in {} has no NDK: install `ndk/{NDK}` with Android Studio's SDK Manager or Google's command line tools; {HOW}",
                sdk.display()
            )
        })?;
    if which("java").is_none() && std::env::var_os("JAVA_HOME").is_none() {
        return Err(format!(
            "Java is not installed: Android's tools need a JDK, 17 or newer; {HOW}"
        ));
    }
    Ok(Tools { sdk, ndk })
}

impl Tools {
    /// The NDK's compilers and linkers.
    fn bin(&self) -> Option<PathBuf> {
        let mut dirs: Vec<PathBuf> = fs::read_dir(self.ndk.join("toolchains/llvm/prebuilt"))
            .ok()?
            .flatten()
            .map(|e| e.path().join("bin"))
            .filter(|p| p.is_dir())
            .collect();
        dirs.sort();
        dirs.pop()
    }

    /// What Cargo and the crates with C in them need to build for Android.
    pub fn cargo_env(&self) -> Result<Vec<(String, String)>, String> {
        let bin = self
            .bin()
            .ok_or_else(|| format!("{}: no compiler in this NDK", self.ndk.display()))?;
        let at = |name: String| bin.join(name).to_string_lossy().into_owned();
        let clang = at(format!("{TARGET}{MIN_SDK}-clang"));
        let var = TARGET.replace('-', "_");
        Ok(vec![
            (
                format!("CARGO_TARGET_{}_LINKER", var.to_uppercase()),
                clang.clone(),
            ),
            (format!("CC_{var}"), clang.clone()),
            (format!("CXX_{var}"), format!("{clang}++")),
            (format!("AR_{var}"), at("llvm-ar".into())),
            (
                "ANDROID_NDK_ROOT".into(),
                self.ndk.to_string_lossy().into_owned(),
            ),
            (
                "ANDROID_NDK_HOME".into(),
                self.ndk.to_string_lossy().into_owned(),
            ),
        ])
    }

    /// Takes the symbols out of a library.
    pub fn strip(&self, library: &Path) -> Result<(), String> {
        let bin = self.bin().ok_or("no llvm-strip in the NDK")?;
        run(Command::new(bin.join("llvm-strip"))
            .arg("--strip-unneeded")
            .arg(library))
        .map(drop)
    }

    pub fn adb(&self) -> PathBuf {
        self.sdk.join("platform-tools/adb")
    }
}

fn run(command: &mut Command) -> Result<String, String> {
    let name = command.get_program().to_string_lossy().into_owned();
    let out = command
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|e| format!("{name}: {e}"))?;
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    if out.status.success() {
        return Ok(text);
    }
    let all = format!("{text}{}", String::from_utf8_lossy(&out.stderr));
    let lines: Vec<&str> = all.lines().filter(|l| !l.trim().is_empty()).collect();
    Err(format!(
        "{name} failed:\n{}",
        lines[lines.len().saturating_sub(25)..].join("\n")
    ))
}

// ---- the library --------------------------------------------------------------------------------

/// The game's `Cargo.toml` as a library for Android, for a manifest in another folder (every path in
/// it becomes absolute). `small`: a release build for size, not for speed. The error says what the
/// game has to change.
pub fn cargo_manifest(root: &Path, text: &str, small: bool) -> Result<String, String> {
    let mut doc: toml_edit::DocumentMut = text.parse().map_err(|e| format!("Cargo.toml: {e}"))?;
    let bin = doc
        .get("bin")
        .and_then(|b| b.as_array_of_tables())
        .and_then(|b| b.get(0))
        .and_then(|b| b.get("path"))
        .and_then(|p| p.as_str())
        .unwrap_or("src/main.rs")
        .to_string();
    let main = root.join(&bin);
    let source = fs::read_to_string(&main).map_err(|e| format!("{}: {e}", main.display()))?;
    if !source.contains("bevy_main") {
        return Err(format!(
            "{bin} has no Android entry point: write `#[bevy_main]` on the line above `fn main()`"
        ));
    }
    for key in [
        "workspace",
        "lib",
        "bin",
        "example",
        "test",
        "bench",
        "dev-dependencies",
    ] {
        doc.remove(key);
    }
    absolute_paths(doc.as_table_mut(), root);
    let mut lib = toml_edit::Table::new();
    lib.insert("name", toml_edit::value(LIB));
    lib.insert("path", toml_edit::value(main.to_string_lossy().as_ref()));
    lib.insert(
        "crate-type",
        toml_edit::value(toml_edit::Array::from_iter(["cdylib"])),
    );
    doc.insert("lib", toml_edit::Item::Table(lib));
    if root.join("build.rs").is_file()
        && !doc["package"]
            .as_table()
            .is_some_and(|p| p.contains_key("build"))
    {
        doc["package"]["build"] =
            toml_edit::value(root.join("build.rs").to_string_lossy().as_ref());
    }
    let bevy = doc
        .get_mut("dependencies")
        .and_then(|d| d.as_table_like_mut())
        .and_then(|d| d.get_mut("bevy"))
        .ok_or("Cargo.toml: the game does not depend on `bevy`")?;
    if let Some(version) = bevy.as_str().map(String::from) {
        let mut t = toml_edit::InlineTable::new();
        t.insert("version", version.into());
        *bevy = toml_edit::value(t);
    }
    let bevy = bevy
        .as_table_like_mut()
        .ok_or("Cargo.toml: `bevy` is neither a version nor a table")?;
    let mut features = bevy
        .get("features")
        .and_then(|f| f.as_array())
        .cloned()
        .unwrap_or_default();
    features.push("android-game-activity");
    bevy.insert("features", toml_edit::value(features));
    doc.insert("workspace", toml_edit::Item::Table(toml_edit::Table::new()));
    if small {
        make_small(&mut doc);
    }
    Ok(format!(
        "# Generated by Prism Studio from the game's Cargo.toml for an Android export. Do not edit.\n{doc}"
    ))
}

/// What runs for every entity or every line of a script stays as fast as it can be.
const FAST: [&str; 9] = [
    "gobo-core",
    "gobo-host",
    "bevy_gobo",
    "bevy_ecs",
    "bevy_transform",
    "rapier2d",
    "rapier3d",
    "parry2d",
    "parry3d",
];

/// A phone downloads the library: the release profile takes out what nobody calls and prefers short
/// code (147 MB became 92 MB for a template). No `panic = "abort"`: Prism recovers from some.
fn make_small(doc: &mut toml_edit::DocumentMut) {
    let table = || toml_edit::Item::Table(toml_edit::Table::new());
    let release = doc
        .entry("profile")
        .or_insert_with(table)
        .as_table_like_mut()
        .map(|p| p.entry("release").or_insert_with(table))
        .and_then(toml_edit::Item::as_table_like_mut);
    let Some(release) = release else { return };
    release.insert("lto", toml_edit::value("thin"));
    release.insert("codegen-units", toml_edit::value(1));
    release.insert("opt-level", toml_edit::value("s"));
    let Some(packages) = release
        .entry("package")
        .or_insert_with(table)
        .as_table_like_mut()
    else {
        return;
    };
    for name in FAST {
        if !packages.contains_key(name) {
            let mut fast = toml_edit::Table::new();
            fast.insert("opt-level", toml_edit::value(3));
            packages.insert(name, toml_edit::Item::Table(fast));
        }
    }
}

/// Every relative `path = "…"` of a table and of what is in it, from `root`.
fn absolute_paths(table: &mut dyn toml_edit::TableLike, root: &Path) {
    for (key, item) in table.iter_mut() {
        if key.get() == "path"
            && let Some(path) = item.as_str().map(String::from)
        {
            *item = toml_edit::value(root.join(path).to_string_lossy().as_ref());
        } else if let Some(t) = item.as_table_like_mut() {
            absolute_paths(t, root);
        }
    }
}

// ---- the app ------------------------------------------------------------------------------------

/// How the screen may turn (`[export.android] orientation`), as Android calls it.
fn orientation(word: Option<&str>) -> Result<&'static str, String> {
    Ok(match word.unwrap_or("landscape") {
        "landscape" => "sensorLandscape",
        "portrait" => "sensorPortrait",
        "any" => "fullUser",
        other => {
            return Err(format!(
                "[export.android] orientation = \"{other}\": landscape, portrait or any"
            ));
        }
    })
}

/// `dev.prism.my-game` as an application id: letters, digits and `_`, each part starting with a letter.
pub fn application_id(identifier: &str) -> String {
    let parts: Vec<String> = identifier
        .split('.')
        .filter(|p| !p.is_empty())
        .map(|p| {
            let p: String = p
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
                .collect();
            if p.starts_with(|c: char| c.is_ascii_alphabetic()) {
                p
            } else {
                format!("g{p}")
            }
        })
        .collect();
    match parts.len() {
        0 => "dev.prism.game".into(),
        1 => format!("dev.prism.{}", parts[0]),
        _ => parts.join("."),
    }
}

fn xml(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// What the packages of a project and its `[export.android]` add to the app.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Extras {
    /// Libraries for Gradle, as `group:name:version` (of two versions Gradle takes the newer).
    pub dependencies: BTreeSet<String>,
    pub permissions: BTreeSet<String>,
    /// Java classes that hand files to other apps.
    pub providers: BTreeSet<String>,
    pub meta_data: BTreeMap<String, String>,
    /// Folders of Java classes.
    pub java: Vec<PathBuf>,
}

impl Extras {
    /// `own`: the project's `meta_data`, which comes before a package's.
    pub fn of(packages: &[NativePackage], own: &BTreeMap<String, String>) -> Extras {
        let mut x = Extras::default();
        for p in packages {
            x.dependencies
                .extend(p.android.dependencies.iter().cloned());
            x.permissions.extend(p.android.permissions.iter().cloned());
            x.providers.extend(p.android.providers.iter().cloned());
            x.java.extend(p.java.clone());
            x.meta_data.extend(p.android.meta_data.clone());
        }
        x.meta_data.extend(own.clone());
        x
    }
}

/// A text in a Kotlin string.
fn kotlin(text: &str) -> String {
    let text = text
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('$', "\\$");
    format!("\"{text}\"")
}

/// The name the files of this export have: `Title-1.0.0-1`.
pub fn file_stem(s: &Settings) -> String {
    let name: String = format!("{}-{}-{}", s.title, s.version, s.build);
    name.chars()
        .map(|c| {
            if c.is_whitespace() || "/\\:".contains(c) {
                '-'
            } else {
                c
            }
        })
        .collect()
}

/// The Gradle project: `(path, contents)`. `assets` is the folder that becomes the APK's `assets/`.
pub fn gradle_files(
    s: &Settings,
    more: &Extras,
    assets: &Path,
    ndk_version: &str,
    turn: Option<&str>,
) -> Result<Vec<(String, String)>, String> {
    let id = application_id(&s.identifier);
    let icon = if s.icon.is_some() {
        "\n        android:icon=\"@mipmap/ic_launcher\""
    } else {
        ""
    };
    let permissions: String = (more.permissions.iter())
        .map(|p| format!("    <uses-permission android:name=\"{}\" />\n", xml(p)))
        .collect();
    let meta: String = (more.meta_data.iter())
        .map(|(k, v)| {
            format!(
                "        <meta-data android:name=\"{}\" android:value=\"{}\" />\n",
                xml(k),
                xml(v)
            )
        })
        .collect();
    let providers: String = (more.providers.iter())
        .map(|class| {
            let name = class.rsplit('.').next().unwrap_or(class).to_lowercase();
            format!(
                "        <provider android:name=\"{class}\" android:authorities=\"{id}.{name}\" android:exported=\"false\" android:grantUriPermissions=\"true\" />\n"
            )
        })
        .collect();
    let dependencies: String = (more.dependencies.iter())
        .map(|d| format!("    implementation({})\n", kotlin(d)))
        .collect();
    let java: String = (more.java.iter())
        .map(|d| {
            let d = kotlin(&d.to_string_lossy());
            format!("    sourceSets[\"main\"].java.srcDir({d})\n")
        })
        .collect();
    let manifest = format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<manifest xmlns:android="http://schemas.android.com/apk/res/android">
    <uses-feature android:name="android.hardware.vulkan.version" android:version="0x401000" android:required="true" />
{permissions}    <application
        android:label="{label}"{icon}
        android:appCategory="game"
        android:allowBackup="true"
        android:hasCode="true"
        android:theme="@style/Game">
        <activity
            android:name="dev.prism.player.MainActivity"
            android:exported="true"
            android:launchMode="singleTask"
            android:screenOrientation="{turn}"
            android:configChanges="orientation|screenSize|smallestScreenSize|screenLayout|keyboard|keyboardHidden|navigation|uiMode|density|fontScale|layoutDirection|locale|touchscreen|colorMode">
            <meta-data android:name="android.app.lib_name" android:value="{LIB}" />
            <intent-filter>
                <action android:name="android.intent.action.MAIN" />
                <category android:name="android.intent.category.LAUNCHER" />
            </intent-filter>
        </activity>
{providers}{meta}    </application>
</manifest>
"#,
        label = xml(&s.title),
        turn = orientation(turn)?,
    );
    let theme = r#"<?xml version="1.0" encoding="utf-8"?>
<resources>
    <style name="Game" parent="Theme.AppCompat.NoActionBar">
        <item name="android:windowBackground">@android:color/black</item>
        <item name="android:windowLayoutInDisplayCutoutMode">shortEdges</item>
    </style>
</resources>
"#;
    let activity = format!(
        r#"package dev.prism.player;

import android.content.Intent;
import android.os.Bundle;
import androidx.core.view.WindowCompat;
import androidx.core.view.WindowInsetsCompat;
import androidx.core.view.WindowInsetsControllerCompat;
import com.google.androidgamesdk.GameActivity;

/** Loads the game (lib{LIB}.so) and gives it the whole screen. */
public class MainActivity extends GameActivity {{
    static {{
        System.loadLibrary("{LIB}");
    }}

    @Override
    protected void onCreate(Bundle state) {{
        super.onCreate(state);
        wholeScreen();
    }}

    @Override
    protected void onNewIntent(Intent intent) {{
        super.onNewIntent(intent);
        // what opened the running game (a notification) is what `getIntent` has to say
        setIntent(intent);
    }}

    @Override
    public void onWindowFocusChanged(boolean focus) {{
        super.onWindowFocusChanged(focus);
        if (focus) {{
            wholeScreen();
        }}
    }}

    private void wholeScreen() {{
        WindowCompat.setDecorFitsSystemWindows(getWindow(), false);
        WindowInsetsControllerCompat bars =
                WindowCompat.getInsetsController(getWindow(), getWindow().getDecorView());
        bars.hide(WindowInsetsCompat.Type.systemBars());
        bars.setSystemBarsBehavior(
                WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE);
    }}
}}
"#
    );
    let build = format!(
        r#"plugins {{
    id("com.android.application") version "{GRADLE_PLUGIN}"
}}

// the key of the Play Store, from the environment only
val keystore: String? = System.getenv("PRISM_ANDROID_KEYSTORE")

android {{
    namespace = "dev.prism.player"
    compileSdk = {TARGET_SDK}
    buildToolsVersion = "{BUILD_TOOLS}"
    ndkVersion = {ndk}
    defaultConfig {{
        applicationId = {id}
        minSdk = {MIN_SDK}
        targetSdk = {TARGET_SDK}
        versionCode = {code}
        versionName = {version}
        ndk {{ abiFilters += "{ABI}" }}
    }}
    signingConfigs {{
        if (keystore != null) create("store") {{
            storeFile = file(keystore)
            storePassword = System.getenv("PRISM_ANDROID_KEYSTORE_PASSWORD")
            keyAlias = System.getenv("PRISM_ANDROID_KEY_ALIAS")
            keyPassword = System.getenv("PRISM_ANDROID_KEY_PASSWORD")
                ?: System.getenv("PRISM_ANDROID_KEYSTORE_PASSWORD")
        }}
    }}
    buildTypes {{
        release {{
            isMinifyEnabled = false
            signingConfig = signingConfigs.getByName(if (keystore != null) "store" else "debug")
        }}
    }}
    sourceSets["main"].assets.srcDir({assets})
{java}    // the library is already what it has to be
    packaging {{ jniLibs.keepDebugSymbols += "**/*.so" }}
    // Android leaves out names that start with a dot or `_`; the game decides what ships
    androidResources {{ ignoreAssetsPattern = "!.DS_Store" }}
    lint {{ checkReleaseBuilds = false }}
}}

dependencies {{
    implementation("androidx.appcompat:appcompat:{APPCOMPAT}")
    implementation("androidx.games:games-activity:{GAMES_ACTIVITY}")
{dependencies}}}
"#,
        ndk = kotlin(ndk_version),
        id = kotlin(&id),
        code = s.build.max(1),
        version = kotlin(&s.version),
        assets = kotlin(&assets.to_string_lossy()),
    );
    let settings = r#"pluginManagement {
    repositories { google(); mavenCentral(); gradlePluginPortal() }
}
dependencyResolutionManagement {
    repositories { google(); mavenCentral() }
}
rootProject.name = "game"
"#;
    let properties = "android.useAndroidX=true\norg.gradle.jvmargs=-Xmx2g\n";
    Ok(vec![
        ("src/main/AndroidManifest.xml".into(), manifest),
        ("src/main/res/values/theme.xml".into(), theme.into()),
        (
            "src/main/java/dev/prism/player/MainActivity.java".into(),
            activity,
        ),
        ("build.gradle.kts".into(), build),
        ("settings.gradle.kts".into(), settings.into()),
        ("gradle.properties".into(), properties.into()),
    ])
}

/// Writes a file unless it says that already (Gradle does again what depends on a changed file).
fn write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if fs::read(path).is_ok_and(|old| old == bytes) {
        return Ok(());
    }
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    fs::write(path, bytes)
}

/// Gradle, downloaded into `home/tools` the first time.
fn gradle(home: &Path, say: &dyn Fn(String)) -> Result<PathBuf, String> {
    let dir = home.join("tools");
    let program = dir.join(format!("gradle-{GRADLE}/bin/gradle"));
    if program.is_file() {
        return Ok(program);
    }
    fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let zip = dir.join(format!("gradle-{GRADLE}.zip"));
    let url = format!("https://services.gradle.org/distributions/gradle-{GRADLE}-bin.zip");
    say(format!("downloading Gradle {GRADLE} (once)"));
    run(Command::new("curl")
        .args(["-fsSL", "-o"])
        .arg(&zip)
        .arg(&url))?;
    let sum = run(Command::new("shasum").args(["-a", "256"]).arg(&zip))?;
    if sum.split_whitespace().next() != Some(GRADLE_SHA256) {
        let _ = fs::remove_file(&zip);
        return Err(format!("{url}: the checksum is not the expected one"));
    }
    run(Command::new("unzip")
        .args(["-q", "-o"])
        .arg(&zip)
        .arg("-d")
        .arg(&dir))?;
    let _ = fs::remove_file(&zip);
    Ok(program)
}

/// What [`package`] needs to know.
pub struct App<'a> {
    pub settings: &'a Settings,
    pub extras: &'a Extras,
    /// The library Cargo built.
    pub library: &'a Path,
    /// The folder that becomes the APK's `assets/`.
    pub assets: &'a Path,
    /// Where the Gradle project is kept between exports.
    pub work: &'a Path,
    /// Where the `.apk` (and the `.aab`) go.
    pub out: &'a Path,
    pub orientation: Option<&'a str>,
}

/// Makes the APK, and the AAB when there is a key for it. Returns the APK and whether it was signed
/// with the developer's own key.
pub fn package(
    tools: &Tools,
    app: &App,
    home: &Path,
    say: &dyn Fn(String),
) -> Result<(PathBuf, bool), String> {
    let s = app.settings;
    let fail = |p: &Path, e: io::Error| format!("{}: {e}", p.display());
    let ndk = tools
        .ndk
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    for (rel, text) in gradle_files(s, app.extras, app.assets, &ndk, app.orientation)? {
        let path = app.work.join(rel);
        write(&path, text.as_bytes()).map_err(|e| fail(&path, e))?;
    }
    if let Some(png) = &s.icon {
        let path = app.work.join("src/main/res/mipmap-xxxhdpi/ic_launcher.png");
        let bytes = fs::read(png).map_err(|e| fail(png, e))?;
        write(&path, &bytes).map_err(|e| fail(&path, e))?;
    }
    let lib = app.work.join(format!("src/main/jniLibs/{ABI}/lib{LIB}.so"));
    fs::create_dir_all(lib.parent().unwrap_or(app.work)).map_err(|e| fail(&lib, e))?;
    fs::copy(app.library, &lib).map_err(|e| fail(&lib, e))?;
    if s.strip {
        tools.strip(&lib)?;
    }

    let own_key = std::env::var_os("PRISM_ANDROID_KEYSTORE").is_some();
    let gradle = gradle(home, say)?;
    let mut tasks = vec!["assembleRelease"];
    if own_key {
        tasks.push("bundleRelease");
    }
    say(format!("gradle {}", tasks.join(" ")));
    run(Command::new(gradle)
        .arg("-p")
        .arg(app.work)
        .args(["--no-daemon", "--console=plain", "-q"])
        .args(&tasks)
        .env("ANDROID_HOME", &tools.sdk))?;

    fs::create_dir_all(app.out).map_err(|e| fail(app.out, e))?;
    let outputs = app.work.join("build/outputs");
    // Gradle names them after the project folder
    let made = |dir: &str, ext: &str| -> Result<PathBuf, String> {
        let dir = outputs.join(dir);
        fs::read_dir(&dir)
            .map_err(|e| fail(&dir, e))?
            .flatten()
            .map(|e| e.path())
            .find(|p| p.extension().is_some_and(|x| x == ext))
            .ok_or_else(|| format!("{}: Gradle made no .{ext}", dir.display()))
    };
    let stem = file_stem(s);
    let apk = app.out.join(format!("{stem}.apk"));
    fs::copy(made("apk/release", "apk")?, &apk).map_err(|e| fail(&apk, e))?;
    if own_key {
        let aab = app.out.join(format!("{stem}.aab"));
        fs::copy(made("bundle/release", "aab")?, &aab).map_err(|e| fail(&aab, e))?;
    }
    Ok((apk, own_key))
}

/// A phone or emulator `adb devices -l` lists: its serial, its state and its name.
type Device = (String, String, String);

fn devices(list: &str) -> Vec<Device> {
    list.lines()
        .skip_while(|l| !l.starts_with("List of devices"))
        .skip(1)
        .filter_map(|l| {
            let mut words = l.split_whitespace();
            let (serial, state) = (words.next()?, words.next()?);
            let model = words
                .find_map(|w| w.strip_prefix("model:"))
                .unwrap_or(serial);
            Some((serial.into(), state.into(), model.replace('_', " ")))
        })
        .collect()
}

/// The one that takes the app, or what the person has to do first.
fn pick_device(list: &str) -> Result<Device, String> {
    let all = devices(list);
    if let Some(d) = all.iter().find(|d| d.1 == "device") {
        return Ok(d.clone());
    }
    Err(match all.first() {
        Some((_, state, name)) if state == "unauthorized" => format!(
            "{name} asks whether it trusts this computer: unlock it, tap Allow, and try again"
        ),
        Some((_, state, name)) => format!("{name} is {state}: unplug it, plug it in and try again"),
        None => "no phone is connected: turn on USB debugging (Settings > Developer options), plug it in, or start an emulator".into(),
    })
}

/// Installs the APK on the phone (or emulator) that is connected, and starts it. Returns the name of the phone.
pub fn install(tools: &Tools, apk: &Path, identifier: &str) -> Result<String, String> {
    let adb = tools.adb();
    let (serial, _, name) = pick_device(&run(Command::new(&adb).args(["devices", "-l"]))?)?;
    run(Command::new(&adb)
        .args(["-s", &serial, "install", "-r"])
        .arg(apk))?;
    run(Command::new(&adb).args([
        "-s",
        &serial,
        "shell",
        "am",
        "start",
        "-n",
        &format!(
            "{}/dev.prism.player.MainActivity",
            application_id(identifier)
        ),
    ]))?;
    Ok(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings() -> Settings {
        Settings {
            title: "Half & Light".into(),
            identifier: "dev.prism.half-light".into(),
            version: "1.2.0".into(),
            build: 7,
            icon: None,
            category: None,
            author: None,
            copyright: None,
            description: None,
            min_macos: "12.0".into(),
            strip: true,
            bin: "half-light".into(),
            package: "half-light".into(),
        }
    }

    #[test]
    fn the_games_manifest_becomes_a_library() {
        let root = std::env::temp_dir().join(format!("prism_android_{}", std::process::id()));
        fs::create_dir_all(root.join("src")).unwrap();
        let text = "[package]\nname = \"g\"\nversion = \"0.1.0\"\n\n[features]\nstudio = [\"dep:link\"]\n\n\
            [dependencies]\nbevy = { version = \"0.20.1\", features = [\"3d\"] }\n\
            prism_packages = { path = \".prism/gen/prism_packages\" }\n\n\
            [patch.crates-io]\ngobo = { path = \"../gobo/crates/gobo\" }\n\n[workspace]\n";
        fs::write(root.join("src/main.rs"), "fn main() {}\n").unwrap();
        let e = cargo_manifest(&root, text, true).unwrap_err();
        assert!(e.contains("#[bevy_main]"), "{e}");

        fs::write(root.join("src/main.rs"), "#[bevy_main]\nfn main() {}\n").unwrap();
        let doc: toml_edit::DocumentMut =
            cargo_manifest(&root, text, true).unwrap().parse().unwrap();
        let release = &doc["profile"]["release"];
        assert_eq!(release["opt-level"].as_str(), Some("s"));
        assert_eq!(
            release["package"]["gobo-core"]["opt-level"].as_integer(),
            Some(3)
        );
        let plain = cargo_manifest(&root, text, false).unwrap();
        assert!(!plain.contains("lto"));
        assert_eq!(
            doc["lib"]["crate-type"]
                .as_array()
                .unwrap()
                .get(0)
                .unwrap()
                .as_str(),
            Some("cdylib")
        );
        assert_eq!(
            doc["lib"]["path"].as_str(),
            root.join("src/main.rs").to_str()
        );
        let features = doc["dependencies"]["bevy"]["features"].as_array().unwrap();
        assert!(
            features
                .iter()
                .any(|f| f.as_str() == Some("android-game-activity"))
        );
        for path in [
            &doc["dependencies"]["prism_packages"]["path"],
            &doc["patch"]["crates-io"]["gobo"]["path"],
        ] {
            assert!(Path::new(path.as_str().unwrap()).is_absolute());
        }
        assert!(doc.contains_key("workspace"), "it is no member of the game");
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_app_says_what_the_project_says() {
        let files = gradle_files(
            &settings(),
            &Extras::default(),
            Path::new("/p/assets"),
            NDK,
            None,
        )
        .unwrap();
        let at = |rel: &str| &files.iter().find(|(r, _)| r == rel).unwrap().1;
        let manifest = at("src/main/AndroidManifest.xml");
        assert!(manifest.contains("android:label=\"Half &amp; Light\""));
        assert!(manifest.contains("sensorLandscape") && !manifest.contains("ic_launcher"));
        let build = at("build.gradle.kts");
        assert!(build.contains("applicationId = \"dev.prism.half_light\""));
        assert!(build.contains("versionCode = 7") && build.contains("versionName = \"1.2.0\""));
        assert!(
            gradle_files(
                &settings(),
                &Extras::default(),
                Path::new("/p"),
                NDK,
                Some("round")
            )
            .is_err()
        );
    }

    #[test]
    fn a_package_brings_its_library_and_the_project_its_own_key() {
        let pair = |k: &str, v: &str| (k.to_string(), v.to_string());
        let more = Extras {
            dependencies: ["com.x:ads:1.0".to_string()].into(),
            permissions: ["android.permission.INTERNET".to_string()].into(),
            providers: ["dev.x.Pictures".to_string()].into(),
            meta_data: [pair("com.x.KEY", "mine \"&\"")].into(),
            java: vec!["/pkg/android/java".into()],
        };
        let files = gradle_files(&settings(), &more, Path::new("/p"), NDK, None).unwrap();
        let at = |rel: &str| &files.iter().find(|(r, _)| r == rel).unwrap().1;
        let manifest = at("src/main/AndroidManifest.xml");
        assert!(manifest.contains("<uses-permission android:name=\"android.permission.INTERNET\""));
        assert!(manifest.contains("\"com.x.KEY\" android:value=\"mine &quot;&amp;&quot;\""));
        assert!(
            manifest.contains(
                "\"dev.x.Pictures\" android:authorities=\"dev.prism.half_light.pictures\""
            )
        );
        let build = at("build.gradle.kts");
        assert!(build.contains("implementation(\"com.x:ads:1.0\")\n}"));
        assert!(build.contains("java.srcDir(\"/pkg/android/java\")"));
    }

    #[test]
    fn the_phone_that_answers_gets_the_app() {
        let head = "* daemon started successfully\nList of devices attached\n";
        let ok = "R5CT\tunauthorized usb:1-1\nemulator-5554  device product:sdk model:Pixel_9 device:emu\n";
        let d = pick_device(&format!("{head}{ok}")).unwrap();
        assert_eq!((d.0.as_str(), d.2.as_str()), ("emulator-5554", "Pixel 9"));
        let e = pick_device(&format!("{head}R5CT\tunauthorized usb:1-1\n")).unwrap_err();
        assert!(e.contains("Allow"), "{e}");
        let e = pick_device(&format!("{head}\n")).unwrap_err();
        assert!(e.contains("USB debugging"), "{e}");
    }

    #[test]
    fn an_application_id_is_one_android_takes() {
        assert_eq!(
            application_id("dev.prism.rio-abaixo"),
            "dev.prism.rio_abaixo"
        );
        assert_eq!(application_id("com.studio.2048"), "com.studio.g2048");
        assert_eq!(application_id("volley"), "dev.prism.volley");
    }
}
