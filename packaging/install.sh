#!/bin/sh
# Build Triphammer from this checkout and install it for the current user (~/.local), on any Linux.
#   packaging/install.sh              build and install, run it again to update
#   packaging/install.sh --uninstall  remove it (settings and maps stay)
set -eu
umask 022
cd "$(dirname "$0")/.."
prefix=${PREFIX:-$HOME/.local}
if [ "${1:-}" = --uninstall ]; then
    rm -fv "$prefix/bin/triphammer" "$prefix/share/applications/triphammer.desktop" \
        "$prefix/share/icons/hicolor/256x256/apps/triphammer.png" "$prefix/share/licenses/triphammer/LICENSE"
    exit
fi
if ! command -v cargo >/dev/null || ! command -v cc >/dev/null; then
    echo "Rust and a C compiler are needed:"
    echo "  Arch:           sudo pacman -S --needed rust gcc"
    echo "  Debian, Ubuntu: sudo apt install build-essential, and Rust from https://rustup.rs"
    exit 1
fi
cargo build --release --locked -p hammerpro
packaging/stage.sh "${CARGO_TARGET_DIR:-target}/release/triphammer" "$prefix"
echo "Installed. Start it from the application menu or with: $prefix/bin/triphammer"
