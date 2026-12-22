#!/usr/bin/env bash
# DeskPilot AI on Linux: first test. Needs no root password and installs nothing outside this folder
# and ~/.config/deskdive.
set -u
cd "$(dirname "$(readlink -f "$0")")" || exit 1
app=./deskpilot
conf="$HOME/.config/deskdive/deskdive.toml"
version=$(cat VERSION 2>/dev/null || echo unknown)
report="$PWD/report-$(date +%Y%m%d-%H%M%S).txt"
say() { printf '%s\n' "$*" | tee -a "$report"; }
bad=0

say "DeskPilot AI for Linux $version - first test"
. /etc/os-release 2>/dev/null
say "System:   ${PRETTY_NAME:-unknown} (based on ${UBUNTU_CODENAME:-?})"
say "Desktop:  ${XDG_CURRENT_DESKTOP:-unknown}, ${XDG_SESSION_TYPE:-unknown session}"
glibc=$(getconf GNU_LIBC_VERSION 2>/dev/null | awk '{print $2}')
say "Machine:  $(uname -m), glibc ${glibc:-unknown}"
if [ "$(uname -m)" != x86_64 ]; then say "PROBLEM: this build is for 64-bit Intel or AMD computers."; bad=1; fi
if [ -z "$glibc" ] || [ "$(printf '2.35\n%s\n' "$glibc" | sort -V | head -1)" != 2.35 ]; then
    say "PROBLEM: this Linux is too old. Linux Mint 21 or newer is needed."; bad=1
fi
if [ -z "${DISPLAY:-}" ]; then say "PROBLEM: no desktop found. Run this in a terminal on the desktop, not over SSH."; bad=1; fi
if [ "${XDG_SESSION_TYPE:-}" = wayland ]; then
    say "PROBLEM: this is a Wayland session, where DeskPilot can look but not click."
    say "         Log out, pick plain 'Cinnamon' on the login screen, and log in again."; bad=1
fi
for tool in arecord aplay ffmpeg; do
    command -v "$tool" >/dev/null || say "Note: $tool is missing (only needed later, for voice or recording)."
done
[ "$bad" = 0 ] || { say "Stopped. The report is in $report"; exit 1; }
chmod +x "$app" 2>/dev/null
"$app" --version 2>&1 | tee -a "$report"
[ "${PIPESTATUS[0]}" = 0 ] || { say "PROBLEM: the program does not start on this computer."; exit 1; }

if [ ! -e "$conf" ]; then
    mkdir -p "$(dirname "$conf")" && chmod 700 "$(dirname "$conf")"
    cp default-config.toml "$conf" && chmod 600 "$conf" && say "Made the settings file $conf"
fi
if ! "$app" credential list 2>/dev/null | grep -qi openrouter; then
    echo
    echo "Paste your OpenRouter API key and press Enter. It is not shown, and it is not put in the report."
    IFS= read -rs key; echo
    if [ -n "$key" ]; then
        if printf '%s' "$key" | "$app" credential set openrouter --stdin >/dev/null 2>&1; then say "Key saved."; else say "PROBLEM: the key could not be saved."; fi
    fi
    unset key
fi

say ""; say "== Health check"
"$app" doctor 2>&1 | tee -a "$report"
say ""; say "== Screen, pill and input check"
"$app" self-check 2>&1 | tee -a "$report"

echo
echo "Next, one real task: \"$(cat first-task.txt)\""
echo "To stop it: press Ctrl+C in this window, or Escape twice."
read -rp "Press Enter to start, or type n to skip: " answer
if [ "$answer" != n ]; then
    say ""; say "== First task"
    "$app" run --text-only --no-continuous --prompt "$(cat first-task.txt)" 2>&1 | tee -a "$report"
fi
say ""; say "Finished. The report is in $report"
