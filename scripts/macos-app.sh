#!/usr/bin/env bash
# Builds target/dist/KCIKTV.app. `debug` for a debug build, `universal` for Apple silicon and Intel
# together, else a release build for this Mac. KCIKTV_SIGN_IDENTITY="Developer ID Application: …" signs
# it for notarization; otherwise ad hoc. scripts/macos-dmg.sh packs it (and signs it in a release).
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"

profile="${1:-release}"
# The oldest macOS in Info.plist, and the one the binaries are built for.
export MACOSX_DEPLOYMENT_TARGET="${MACOSX_DEPLOYMENT_TARGET:-11.0}"

if [ "$profile" = "universal" ]; then
    out="target/universal-apple-darwin/release"
    mkdir -p "$out"
    for target in aarch64-apple-darwin x86_64-apple-darwin; do
        cargo build --release --locked --target "$target" -p kciktv-desktop
    done
    lipo -create -output "$out/kciktv" \
        target/aarch64-apple-darwin/release/kciktv target/x86_64-apple-darwin/release/kciktv
elif [ "$profile" = "release" ]; then
    cargo build --release --locked -p kciktv-desktop
    out="target/release"
else
    cargo build --locked -p kciktv-desktop
    out="target/debug"
fi

version="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
app="target/dist/KCIKTV.app"
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$out/kciktv" "$app/Contents/MacOS/"
cp LICENSE "$app/Contents/Resources/LICENSE.txt"

# Every icon size macOS asks for, from the 1024 px picture.
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
iconset="$work/KCIKTV.iconset"
mkdir -p "$iconset"
for size in 16 32 128 256 512; do
    sips -z $size $size apps/desktop/assets/macos/icon.png --out "$iconset/icon_${size}x${size}.png" >/dev/null
    sips -z $((size * 2)) $((size * 2)) apps/desktop/assets/macos/icon.png --out "$iconset/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns "$iconset" -o "$app/Contents/Resources/KCIKTV.icns"

cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key><string>KCIKTV</string>
    <key>CFBundleDisplayName</key><string>KCIKTV</string>
    <key>CFBundleIdentifier</key><string>dev.xacnio.kciktv.desktop</string>
    <key>CFBundleExecutable</key><string>kciktv</string>
    <key>CFBundleIconFile</key><string>KCIKTV</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleShortVersionString</key><string>${version}</string>
    <key>CFBundleVersion</key><string>${version}</string>
    <key>LSMinimumSystemVersion</key><string>${MACOSX_DEPLOYMENT_TARGET}</string>
    <key>LSApplicationCategoryType</key><string>public.app-category.entertainment</string>
    <key>NSHighResolutionCapable</key><true/>
    <key>NSSupportsAutomaticGraphicsSwitching</key><true/>
    <key>NSHumanReadableCopyright</key><string>© 2026 xacnio. MIT License.</string>
    <key>CFBundleDevelopmentRegion</key><string>en</string>
    <key>CFBundleLocalizations</key>
    <array><string>en</string><string>tr</string><string>de</string><string>es</string><string>fr</string><string>ar</string></array>
</dict>
</plist>
PLIST
plutil -lint "$app/Contents/Info.plist" >/dev/null

identity="${KCIKTV_SIGN_IDENTITY:-}"
if [ -n "$identity" ]; then
    codesign --force --timestamp --options runtime --sign "$identity" "$app"
else
    # The hardened runtime here too: it keeps other programs from loading a library into the app.
    codesign --force --options runtime --sign - "$app"
fi
codesign --verify --strict "$app"
echo "Done: $app"
