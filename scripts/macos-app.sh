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

# The helpers run apart from the app: captions (whisper.cpp; sherpa-onnx's dylibs beside it, found through its
# @loader_path rpath) and local translation (llama.cpp).
helpers=(kciktv-captions kciktv-translate)
if [ "$profile" = "universal" ]; then
    out="target/universal-apple-darwin/release"
    mkdir -p "$out"
    for target in aarch64-apple-darwin x86_64-apple-darwin; do
        cargo build --release --locked --target "$target" -p kciktv-desktop
        for helper in "${helpers[@]}"; do
            cargo build --release --locked --target "$target" -p "$helper" --features engine --bin "$helper"
        done
    done
    arm="target/aarch64-apple-darwin/release"
    intel="target/x86_64-apple-darwin/release"
    for binary in kciktv "${helpers[@]}"; do
        lipo -create -output "$out/$binary" "$arm/$binary" "$intel/$binary"
    done
    for lib in "$arm"/*.dylib; do
        name="$(basename "$lib")"
        [ -f "$intel/$name" ] || { echo "$name has no Intel build" >&2; exit 1; }
        lipo -create -output "$out/$name" "$lib" "$intel/$name"
    done
else
    if [ "$profile" = "release" ]; then
        build=(--release)
        out="target/release"
    else
        build=()
        out="target/debug"
    fi
    cargo build ${build[@]+"${build[@]}"} --locked -p kciktv-desktop
    for helper in "${helpers[@]}"; do
        cargo build ${build[@]+"${build[@]}"} --locked -p "$helper" --features engine --bin "$helper"
    done
fi

version="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
app="target/dist/KCIKTV.app"
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$out/kciktv" "$app/Contents/MacOS/"
for helper in "${helpers[@]}"; do
    cp "$out/$helper" "$app/Contents/MacOS/"
done
libs=("$out"/libsherpa-onnx-c-api.dylib "$out"/libonnxruntime*.dylib)
for lib in "${libs[@]}"; do
    [ -f "$lib" ] || { echo "$lib is missing (sherpa-onnx's libraries)" >&2; exit 1; }
    cp "$lib" "$app/Contents/MacOS/"
done
cp LICENSE "$app/Contents/Resources/LICENSE.txt"
cp apps/desktop/resources/THIRD-PARTY.txt "$app/Contents/Resources/THIRD-PARTY.txt"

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
# What's inside first, then the app. Ad hoc the helpers go without the hardened runtime: its library validation
# wants the dylibs from the same team, and ad hoc signatures have none.
nested=()
for file in "$app"/Contents/MacOS/*; do
    [ "$(basename "$file")" = kciktv ] || nested+=("$file")
done
if [ -n "$identity" ]; then
    codesign --force --timestamp --options runtime --sign "$identity" "${nested[@]}"
    codesign --force --timestamp --options runtime --sign "$identity" "$app"
else
    codesign --force --sign - "${nested[@]}"
    # The hardened runtime here too: it keeps other programs from loading a library into the app.
    codesign --force --options runtime --sign - "$app"
fi
codesign --verify --strict "$app"
# Each helper starts from the bundle, its dylibs found (no input: it ends at once).
for helper in "${helpers[@]}"; do
    "$app/Contents/MacOS/$helper" < /dev/null > /dev/null || { echo "$helper does not start" >&2; exit 1; }
done
echo "Done: $app"
