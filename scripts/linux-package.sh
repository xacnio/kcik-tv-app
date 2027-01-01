#!/usr/bin/env bash
# Linux release for this machine's architecture, into artifacts/:
#   KCIKTV_<version>_linux_<x86_64|aarch64>.tar.gz
#   KCIKTV_<version>_linux_<amd64|arm64>.deb
#   KCIKTV_<version>_linux_<x86_64|aarch64>.rpm
# The packages install the app to /usr/bin with its launcher and icon. Needs dpkg-deb and dpkg-shlibdeps
# for the .deb and rpmbuild for the .rpm (Debian/Ubuntu: apt install dpkg-dev rpm); a missing tool skips its
# package. `linux-package.sh debug` packs a debug build, to try the packages quickly.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"

profile="${1:-release}"
version="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
arch="$(uname -m)"
case "$arch" in
    x86_64) deb_arch=amd64 ;;
    aarch64) deb_arch=arm64 ;;
    *) echo "unsupported architecture: $arch" >&2; exit 1 ;;
esac

target_dir="${CARGO_TARGET_DIR:-target}"
if [ "$profile" = "debug" ]; then
    build=()
    out="$target_dir/debug"
else
    build=(--release)
    out="$target_dir/release"
fi
cargo build "${build[@]}" --locked -p kciktv-desktop
# The helpers run apart from the app: captions (whisper.cpp; sherpa-onnx's libraries beside it, found through
# its $ORIGIN rpath) and local translation (llama.cpp).
for helper in kciktv-captions kciktv-translate; do
    cargo build "${build[@]}" --locked -p "$helper" --features engine --bin "$helper"
done

dist="artifacts"
mkdir -p "$dist"
name="KCIKTV_${version}_linux"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

# The installed tree, shared by every package.
stage="$work/root"
install -Dm755 "$out/kciktv" "$stage/usr/bin/kciktv"
install -Dm644 docs/public/logo.svg "$stage/usr/share/icons/hicolor/scalable/apps/kciktv.svg"
install -Dm644 apps/desktop/resources/app-icon.png "$stage/usr/share/icons/hicolor/256x256/apps/kciktv.png"
install -Dm644 LICENSE "$stage/usr/share/doc/kciktv/copyright"
install -Dm644 apps/desktop/resources/THIRD-PARTY.txt "$stage/usr/share/doc/kciktv/THIRD-PARTY.txt"
# The helpers and their libraries, where the app looks for them (../lib/kciktv from its bin).
helpers="$stage/usr/lib/kciktv"
install -Dm755 "$out/kciktv-captions" "$helpers/kciktv-captions"
install -Dm755 "$out/kciktv-translate" "$helpers/kciktv-translate"
for lib in "$out"/libsherpa-onnx-c-api.so "$out"/libonnxruntime.so*; do
    [ -f "$lib" ] || { echo "$lib is missing (sherpa-onnx's libraries)" >&2; exit 1; }
    install -m644 "$lib" "$helpers/"
done
# Named after the window's class (kciktv, system/app_icon.rs), so docks match the window to it. The app
# writes no entry of its own when this one is installed.
mkdir -p "$stage/usr/share/applications"
cat > "$stage/usr/share/applications/kciktv.desktop" <<'DESKTOP'
[Desktop Entry]
Type=Application
Name=KCIKTV
GenericName=Kick client
Comment=Unofficial client for Kick.com: live streams, chat and messages
Exec=kciktv %u
Icon=kciktv
Terminal=false
Categories=AudioVideo;Video;Network;
Keywords=kick;stream;live;chat;
StartupWMClass=kciktv
DESKTOP

summary="Unofficial desktop client for Kick.com"
description="Live streams, chat, past broadcasts and clips from Kick, with captions and end-to-end encrypted messages. Not affiliated with Kick."

# Portable archive: run kciktv from the folder; the packages add the launcher.
tarball="$work/KCIKTV"
mkdir -p "$tarball"
cp "$stage/usr/bin/kciktv" LICENSE "$tarball/"
# Next to kciktv here: the app looks beside itself first.
cp -a "$helpers/." "$tarball/"
# Each helper starts from where it is installed, its libraries found (no input: it ends at once).
for helper in "$helpers"/kciktv-captions "$helpers"/kciktv-translate "$tarball"/kciktv-captions; do
    "$helper" < /dev/null > /dev/null || { echo "$helper does not start" >&2; exit 1; }
done
cp -r "$stage/usr/share" "$tarball/share"
tar -C "$work" -czf "$dist/${name}_$arch.tar.gz" KCIKTV
echo "packaged $dist/${name}_$arch.tar.gz"

if command -v dpkg-deb >/dev/null && command -v dpkg-shlibdeps >/dev/null; then
    deb="$work/deb"
    cp -a "$stage" "$deb"
    mkdir -p "$deb/DEBIAN" "$work/shlibs/debian"
    printf 'Source: kciktv\n\nPackage: kciktv\nArchitecture: any\n' > "$work/shlibs/debian/control"
    # The helpers' own libraries ship with them: found there, not asked of the system.
    libraries="$(cd "$work/shlibs" && dpkg-shlibdeps --ignore-missing-info -l"$deb/usr/lib/kciktv" -O \
        "$deb/usr/bin/kciktv" "$deb"/usr/lib/kciktv/* | sed -n 's/^shlibs:Depends=//p')"
    # GPUI loads Vulkan at run time, so it isn't among the linked libraries.
    depends="${libraries:+$libraries, }libvulkan1"
    cat > "$deb/DEBIAN/control" <<CONTROL
Package: kciktv
Version: $version
Architecture: $deb_arch
Maintainer: xacnio <me@xacnio.dev>
Installed-Size: $(du -sk "$deb/usr" | cut -f1)
Depends: $depends
Recommends: gnome-keyring | kwalletmanager
Section: video
Priority: optional
Homepage: https://kcik-tv.xacnio.dev/
Description: $summary
 $description
CONTROL
    dpkg-deb --root-owner-group --build "$deb" "$dist/${name}_$deb_arch.deb" >/dev/null
    echo "packaged $dist/${name}_$deb_arch.deb"
else
    echo "dpkg-deb or dpkg-shlibdeps missing: no .deb" >&2
fi

if command -v rpmbuild >/dev/null; then
    top="$work/rpm"
    mkdir -p "$top/SPECS"
    files="$(cd "$stage" && find . -type f | sed 's#^\.##' | sort)"
    # Linked libraries come from rpm's own scan; Vulkan, loaded at run time, by its soname.
    cat > "$top/SPECS/kciktv.spec" <<SPEC
%global debug_package %{nil}
%global __os_install_post %{nil}
# The helpers' libraries ship in /usr/lib/kciktv: neither asked of the system nor offered to it.
%global __requires_exclude ^lib(sherpa-onnx-c-api|onnxruntime)\\.so
%global __provides_exclude_from ^/usr/lib/kciktv/.*$
%define _build_id_links none
Name: kciktv
Version: $version
Release: 1
Summary: $summary
License: MIT
URL: https://kcik-tv.xacnio.dev/
Requires: libvulkan.so.1()(64bit)

%description
$description

%install
cp -a "$stage/." %{buildroot}/

%files
$files
SPEC
    rpmbuild -bb --quiet --target "$arch" --define "_topdir $top" "$top/SPECS/kciktv.spec"
    cp "$top/RPMS/$arch/kciktv-$version-1.$arch.rpm" "$dist/${name}_$arch.rpm"
    echo "packaged $dist/${name}_$arch.rpm"
else
    echo "rpmbuild missing: no .rpm" >&2
fi
