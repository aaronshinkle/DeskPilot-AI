#!/usr/bin/env bash
# Builds the Linux engine on Windows (Git Bash), without this PC's folder names in it.
# Needs ~/DeskPilot-LinuxTools (Zig 0.17.1, cargo-zigbuild) and the Rust target x86_64-unknown-linux-gnu.
set -eu
cd "$(dirname "$0")/.."
. "$HOME/DeskPilot-LinuxTools/env.sh"
export DESKPILOT_BUILD_VERSION="$(tr -d '\r\n' < linux/VERSION)"
export CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=$(cygpath -w "$HOME")=~"
cargo-zigbuild zigbuild --locked --release -j "${JOBS:-$(( $(nproc) / 2 ))}" --features wayland --target x86_64-unknown-linux-gnu.2.35
