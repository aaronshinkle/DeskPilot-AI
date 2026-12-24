#!/usr/bin/env bash
# Builds the unified Linux DeskPilot AI binary (window + engine + CLI), without this computer's
# folder names in it. Runs on Linux, and on Windows in Git Bash.
# Linux needs Rust (rustup, no root) and a C compiler (gcc). Such a build runs on this Linux and newer.
# Windows needs ~/DeskPilot-LinuxTools (Zig 0.17.1, cargo-zigbuild) and the Rust target
# x86_64-unknown-linux-gnu. That build runs on Linux Mint 21 and newer (glibc 2.35).
set -eu
cd "$(dirname "$0")/.."
export DESKPILOT_BUILD_VERSION="$(tr -d '\r\n' < linux/VERSION)"
jobs="${JOBS:-$(( ($(nproc) + 1) / 2 ))}"
target=x86_64-unknown-linux-gnu
if [ "$(uname -s)" = Linux ]; then
    export CARGO_TARGET_DIR="$PWD/target/linux"
    export CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=$HOME=~"
    cargo build --locked --manifest-path linux-app/Cargo.toml --release -j "$jobs" --features wayland --target "$target"
else
    . "$HOME/DeskPilot-LinuxTools/env.sh"
    export CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=$(cygpath -w "$HOME")=~"
    cargo-zigbuild zigbuild --manifest-path linux-app/Cargo.toml --release -j "$jobs" --features wayland --target "$target.2.35"
fi
