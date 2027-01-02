#!/usr/bin/env bash
# Builds Prism Studio.app: the Studio, the `prism` command, the packages of the Marketplace and the
# guides, from what is committed (the packages and the docs come from HEAD, not from the working tree).
#
# Usage: scripts/bundle.sh [--no-build] [out]     (out: target/dist)
#
# The result is signed ad hoc: macOS asks before it opens a downloaded copy (docs/install.md says what
# to do). A signature of a paid developer account and notarisation: bead prism-studio-3rp.
set -euo pipefail
cd "$(dirname "$0")/.."
build=1
if [[ "${1:-}" == "--no-build" ]]; then build=0; shift; fi
out=${1:-target/dist}
target=${CARGO_TARGET_DIR:-target}
version=$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' Cargo.toml)
arch=$(uname -m)
app="$out/Prism Studio.app"
gobo=../gobo

if [[ $build == 1 ]]; then
  # the folders of this computer do not go into the programs
  export RUSTFLAGS="${RUSTFLAGS:-} --remap-path-prefix=$HOME=~"
  CARGO_INCREMENTAL=0 cargo build --release -p prism_studio -p prism_cli
fi

[[ ! -e "$app" ]] || { echo "bundle: $app is already there: move it away first" >&2; exit 2; }
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources/gobo"
cp "$target/release/prism-studio" "$target/release/prism" "$app/Contents/MacOS/"
res="$app/Contents/Resources"
git archive HEAD packages docs/install.md docs/studio.md docs/project.md docs/ui-and-gobo-modules.md \
  docs/plugins-and-marketplace.md docs/extensions.md docs/export.md docs/templates.md docs/runtime-packages.md | tar -x -C "$res"
git -C "$gobo" archive HEAD docs/guide | tar -x -C "$res/gobo"
for f in LICENSE-MIT LICENSE-APACHE; do [[ -f $f ]] && cp "$f" "$res/"; done

icons=$(mktemp -d)/AppIcon.iconset
mkdir "$icons"
for s in 16 32 128 256 512; do
  sips -z $s $s crates/prism_studio/assets/icon.png --out "$icons/icon_${s}x$s.png" >/dev/null
  sips -z $((s * 2)) $((s * 2)) crates/prism_studio/assets/icon.png --out "$icons/icon_${s}x$s@2x.png" >/dev/null
done
iconutil -c icns "$icons" -o "$res/AppIcon.icns"

cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>CFBundleDevelopmentRegion</key><string>en</string>
	<key>CFBundleExecutable</key><string>prism-studio</string>
	<key>CFBundleIconFile</key><string>AppIcon</string>
	<key>CFBundleIdentifier</key><string>io.github.m4nd0r4s.prism-studio</string>
	<key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
	<key>CFBundleName</key><string>Prism Studio</string>
	<key>CFBundlePackageType</key><string>APPL</string>
	<key>CFBundleShortVersionString</key><string>${version%%-*}</string>
	<key>CFBundleVersion</key><string>$(git rev-list --count HEAD)</string>
	<key>PrismStudioVersion</key><string>$version</string>
	<key>LSMinimumSystemVersion</key><string>12.0</string>
	<key>LSApplicationCategoryType</key><string>public.app-category.developer-tools</string>
	<key>NSHighResolutionCapable</key><true/>
	<key>NSPrincipalClass</key><string>NSApplication</string>
</dict>
</plist>
PLIST
strip -x "$app/Contents/MacOS/prism-studio" "$app/Contents/MacOS/prism"
codesign --force --sign - "$app/Contents/MacOS/prism"
codesign --force --sign - "$app"
codesign --verify --strict "$app"
zip="$out/Prism-Studio-$version-macos-$arch.zip"
ditto -c -k --keepParent "$app" "$zip"
# (the name alone, so that `shasum -c` works beside a download)
(cd "$out" && shasum -a 256 "${zip##*/}" | tee "${zip##*/}.sha256")
du -sh "$app" "$zip"
