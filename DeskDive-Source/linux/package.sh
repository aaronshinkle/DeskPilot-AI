#!/usr/bin/env bash
# Makes DeskPilotAI-<version>-linux-x64.tar.gz in a new folder. Usage: linux/package.sh "<new folder>"
set -eu
out="$1"; [ ! -e "$out" ] || { echo "$out already exists"; exit 1; }
cd "$(dirname "$0")/.."
version=$(tr -d '\r\n' < linux/VERSION)
# Where linux/build.sh puts it
bin=target/linux/x86_64-unknown-linux-gnu/release/deskpilot
name="DeskPilotAI-$version-linux-x64"
stage=$(mktemp -d); trap 'rm -rf "$stage"' EXIT
d="$stage/$name"; mkdir -p "$d"
cp "$bin" "$d/deskpilot"
cp linux/try-deskpilot.sh linux/first-task.txt linux/default-config.toml linux/README.txt linux/DEBUGGING.md linux/VERSION LICENSE-MIT LICENSE-APACHE NOTICE "$d/"
cp -r THIRD_PARTY_LICENSES "$d/"
[ "$(head -c4 "$d/deskpilot" | od -An -c | tr -d ' ')" = 177ELF ] || { echo "not a Linux program"; exit 1; }
me="${USERNAME:-${USER:-$(id -un)}}"
if grep -rqaiE "(Users|home).$me\b|sk-or-v1-[A-Za-z0-9]{20}|sk-ant-[A-Za-z0-9]{10}" "$d"; then echo "user folder name or key found"; exit 1; fi
if grep -lr $'\r' "$d"/*.sh "$d"/*.toml "$d"/first-task.txt "$d"/VERSION; then echo "Windows line endings"; exit 1; fi
mkdir -p "$out"
tar -C "$stage" --owner=0 --group=0 --mode='u=rwX,go=rX' --exclude=deskpilot --exclude='*.sh' -cf "$stage/p.tar" "$name"
tar -C "$stage" --owner=0 --group=0 --mode=0755 -rf "$stage/p.tar" "$name/deskpilot" "$name/try-deskpilot.sh"
gzip -9c "$stage/p.tar" > "$out/$name.tar.gz"
cp linux/README.txt "$out/README.txt"
(cd "$out" && sha256sum "$name.tar.gz" > SHA256SUMS.txt)
ls -la "$out"
