#!/bin/sh
# Put a built Triphammer into a folder tree. Used by the .deb, the Arch package and install.sh.
#   packaging/stage.sh BINARY PREFIX      e.g. target/release/triphammer /tmp/pkg/usr
set -eu
umask 022
here=$(cd "$(dirname "$0")" && pwd)
install -Dm755 "$1" "$2/bin/triphammer"
install -Dm644 "$here/triphammer.desktop" "$2/share/applications/triphammer.desktop"
install -Dm644 "$here/../assets/hammer-pro.png" "$2/share/icons/hicolor/256x256/apps/triphammer.png"
install -Dm644 "$here/../LICENSE" "$2/share/licenses/triphammer/LICENSE"
