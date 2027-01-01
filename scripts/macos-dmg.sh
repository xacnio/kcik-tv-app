#!/usr/bin/env bash
# Packs a built KCIKTV.app into a dmg: macos-dmg.sh <KCIKTV.app> <out.dmg>
#
# With MACOS_CERTIFICATE_BASE64 (the Developer ID Application certificate and its key as a .p12) and
# MACOS_CERTIFICATE_PASSWORD it signs both, and with APPLE_API_KEY_BASE64 (an App Store Connect key, .p8),
# APPLE_API_KEY_ID and APPLE_API_ISSUER_ID Apple notarizes them. Without them the app stays signed ad hoc.
set -euo pipefail
app="$1"
dmg="$2"
work="$(mktemp -d)"
keychain="$work/signing.keychain-db"
cleanup() {
    security delete-keychain "$keychain" 2>/dev/null || true
    rm -rf "$work"
}
trap cleanup EXIT

fail() { echo "::error::$1"; exit 1; }

identity=""
if [ -n "${MACOS_CERTIFICATE_BASE64:-}" ]; then
    (umask 077; printf '%s' "$MACOS_CERTIFICATE_BASE64" | base64 -D > "$work/certificate.p12")
    # Only for this run: its password is never written down.
    password="$(openssl rand -hex 24)"
    security create-keychain -p "$password" "$keychain"
    security set-keychain-settings -lut 3600 "$keychain"
    security unlock-keychain -p "$password" "$keychain"
    security import "$work/certificate.p12" -k "$keychain" -P "${MACOS_CERTIFICATE_PASSWORD:-}" -T /usr/bin/codesign >/dev/null
    security set-key-partition-list -S apple-tool:,apple: -s -k "$password" "$keychain" >/dev/null
    rm "$work/certificate.p12"
    # codesign looks for the chain in the search list.
    security list-keychains -d user -s "$keychain" $(security list-keychains -d user | tr -d '"')
    identity="$(security find-identity -v -p codesigning "$keychain" | sed -n 's/.*) \([0-9A-F]\{40\}\) "Developer ID Application:.*/\1/p' | head -1)"
    [ -n "$identity" ] || fail "MACOS_CERTIFICATE_BASE64 has no valid Developer ID Application certificate."
    # The helpers and their dylibs first (notarization wants every one signed), then the app.
    for file in "$app"/Contents/MacOS/*; do
        [ "$(basename "$file")" = kciktv ] && continue
        codesign --force --timestamp --options runtime --keychain "$keychain" --sign "$identity" "$file"
    done
    codesign --force --timestamp --options runtime --keychain "$keychain" --sign "$identity" "$app"
else
    echo "::warning::No Developer ID certificate in the secrets: the Mac app is signed ad hoc."
fi
codesign --verify --strict --deep "$app"
# Without the hardened runtime other programs could load code into the app.
# Not `codesign | grep -q`: grep leaves at the first match and pipefail then sees codesign fail.
details="$(codesign -d --verbose=2 "$app" 2>&1)"
grep -q 'flags=.*runtime' <<< "$details" || fail "$app has no hardened runtime."

# The app and a link to Applications to drag it onto.
folder="$work/dmg"
mkdir "$folder"
cp -R "$app" "$folder/"
ln -s /Applications "$folder/Applications"
rm -f "$dmg"
# hdiutil's own guess at the size runs short for a large app ("No space left on device"): a fifth more, and room
# for the file system.
size_mb="$(du -sm "$folder" | cut -f1)"
hdiutil create -volname KCIKTV -srcfolder "$folder" -size "$((size_mb + size_mb / 5 + 32))m" -ov -format UDZO "$dmg"

if [ -n "$identity" ]; then
    codesign --force --timestamp --keychain "$keychain" --sign "$identity" "$dmg"
    if [ -n "${APPLE_API_KEY_BASE64:-}" ]; then
        (umask 077; printf '%s' "$APPLE_API_KEY_BASE64" | base64 -D > "$work/key.p8")
        xcrun notarytool submit "$dmg" --key "$work/key.p8" --key-id "$APPLE_API_KEY_ID" \
            --issuer "$APPLE_API_ISSUER_ID" --wait --timeout 30m | tee "$work/notary.txt"
        grep -q 'status: Accepted' "$work/notary.txt" || fail "Apple didn't notarize the app."
        xcrun stapler staple "$dmg"
    else
        echo "::warning::No APPLE_API_KEY_BASE64: the dmg is signed but not notarized, so macOS still warns."
    fi
fi
echo "Done: $dmg"
