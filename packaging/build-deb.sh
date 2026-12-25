#!/bin/sh
# Make a .deb out of a built Triphammer.
#   packaging/build-deb.sh BINARY OUTPUT_FOLDER
set -eu
umask 022
here=$(cd "$(dirname "$0")" && pwd)
version=$(sed -n 's/^version = "\(.*\)"/\1/p' "$here/../Cargo.toml" | head -1)
glibc=$(objdump -T "$1" | grep -o 'GLIBC_[0-9.]*' | sort -Vu | tail -1 | cut -d_ -f2)
root=$(mktemp -d)
trap 'rm -rf "$root"' EXIT
"$here/stage.sh" "$1" "$root/usr"
mkdir -p "$root/usr/share/doc/triphammer" "$root/DEBIAN" "$2"
mv "$root/usr/share/licenses/triphammer/LICENSE" "$root/usr/share/doc/triphammer/copyright"
rm -r "$root/usr/share/licenses"
cat > "$root/DEBIAN/control" <<C
Package: triphammer
Version: $version
Architecture: amd64
Maintainer: Triphammer contributors <noreply@github.com>
Installed-Size: $(du -sk "$root/usr" | cut -f1)
Depends: curl, libc6 (>= $glibc), libgcc-s1, libvulkan1, libx11-6, libx11-xcb1, libxcursor1, libxi6, libxkbcommon0, libxkbcommon-x11-0
Recommends: mesa-vulkan-drivers | vulkan-icd, xdg-desktop-portal
Section: devel
Priority: optional
Homepage: https://github.com/tzarame/triphammer
Description: Level editor for Source engine maps
 Opens and saves .vmf maps for Half-Life 2, Garry's Mod and other Source
 games, and compiles them with its own compiler. A fork of Hammer Pro.
C
chmod 755 "$root" "$root/DEBIAN"
dpkg-deb --root-owner-group -Zxz --build "$root" "$2/triphammer_${version}_amd64.deb"
