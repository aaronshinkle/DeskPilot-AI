#!/usr/bin/env bash
# Puts a packaged build where the desktop icon and the command "deskpilot" open it. No root password.
# Usage: linux/install.sh <folder made by linux/package.sh>
# The program that was there and deskdive.toml are backed up first. Settings are not changed. An open
# DeskPilot goes on as it is; the new one is there at the next start.
set -eu
from="$(cd "$1" && pwd)"
share="${XDG_DATA_HOME:-$HOME/.local/share}"; to="$share/DeskPilotAI"
conf="${XDG_CONFIG_HOME:-$HOME/.config}/deskdive/deskdive.toml"
(cd "$from" && sha256sum -c --quiet SHA256SUMS.txt)
mkdir -p "$to"; work="$(mktemp -d "$share/.deskpilot-new.XXXXXX")"; trap 'rm -rf "$work"' EXIT
tar xzf "$from"/DeskPilotAI-*-linux-x64.tar.gz -C "$work" --strip-components=1
version="$(cat "$work/VERSION")"
[ "$("$work/deskpilot" --version)" = "deskpilot $version" ] || { echo "The new program does not start"; exit 1; }
old="$(cat "$to/VERSION" 2>/dev/null || echo none)"
save="$share/DeskPilotAI-backups/$old-$(date +%Y%m%d-%H%M%S)"
mkdir -p "$save/program"; chmod 700 "$save"
# Only what a build brings along: reports and other files of the person stay where they are.
# Not the speech folder: it is over a gigabyte, and never holds anything of the person but the voice.
for name in $(ls "$work" | grep -vx speech); do [ ! -e "$to/$name" ] || cp -a "$to/$name" "$save/program/"; done
[ ! -f "$conf" ] || cp -a "$conf" "$save/"
[ ! -f "$to/deskpilot" ] || cmp -s "$to/deskpilot" "$save/program/deskpilot" || { echo "The backup failed"; exit 1; }
cp -a "$work/THIRD_PARTY_LICENSES" "$to/"
if [ -d "$work/speech" ]; then
    [ ! -s "$to/speech/voices/voice.txt" ] || cp "$to/speech/voices/voice.txt" "$work/speech/voices/voice.txt"
    [ ! -d "$to/speech" ] || mv "$to/speech" "$work/old-speech"
    mv "$work/speech" "$to/speech"
fi
# Each file is replaced in one step, also while the old program runs. The program comes last.
for name in $(ls "$work" | grep -vxE 'THIRD_PARTY_LICENSES|speech|old-speech|deskpilot') deskpilot; do mv -f "$work/$name" "$to/$name"; done
"$to/make-icons.sh"
echo "Installed $version (was $old). Backup: $save"
