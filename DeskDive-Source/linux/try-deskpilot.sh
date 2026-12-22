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
base=${UBUNTU_CODENAME:-${VERSION_CODENAME:-}}
if [ -n "$base" ]; then
    say "System:   ${PRETTY_NAME:-unknown} (based on $base)"
else
    say "System:   ${PRETTY_NAME:-unknown}"
fi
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

# The live AI task needs an OpenRouter key. Without one it is skipped, not attempted.
have_key=0
skip_reason=""
if "$app" credential list 2>/dev/null | grep -qi openrouter; then
    have_key=1
else
    echo
    echo "Paste your OpenRouter API key and press Enter, or just press Enter to skip the live AI test."
    echo "It is not shown, and it is not put in the report."
    key=""
    if ! IFS= read -rs key; then
        key=""
        skip_reason="No API key was entered (end of input)"
    fi
    echo
    if [ -n "$key" ]; then
        if printf '%s' "$key" | "$app" credential set openrouter --stdin >/dev/null 2>&1; then
            say "Key saved."; have_key=1
        else
            say "PROBLEM: the key could not be saved."
            skip_reason="The API key could not be saved"
        fi
    elif [ -z "$skip_reason" ]; then
        skip_reason="No API key entered"
    fi
    unset key
    if [ "$have_key" = 0 ]; then
        say "$skip_reason - skipping the live AI test; doctor and self-check will still run."
    fi
fi

say ""; say "== Health check"
doctor_out=$("$app" doctor 2>&1); doctor_rc=$?
printf '%s\n' "$doctor_out" | tee -a "$report"
doctor_json=$("$app" doctor --json 2>/dev/null)
doctor_issues=$(printf '%s\n' "$doctor_out" | grep -c '^\[\(missing\|failed\)\]')
say ""; say "== Screen, pill and input check"
"$app" self-check 2>&1 | tee -a "$report"
self_rc=${PIPESTATUS[0]}

task_result="skipped"
if [ "$have_key" = 1 ]; then
    echo
    echo "Next, one real task: \"$(cat first-task.txt)\""
    echo "To stop it: press Ctrl+C in this window, or Escape twice."
    answer=""
    if read -rp "Press Enter to start, or type n to skip: " answer; then
        :
    else
        # End of input (no keyboard answer) means skip, never start.
        echo
        answer=n
        say "No answer was given (end of input), so the first task was skipped."
    fi
    case "$answer" in
        n|N) task_result="skipped" ;;
        *)
            say ""; say "== First task"
            "$app" run --text-only --no-continuous --prompt "$(cat first-task.txt)" 2>&1 | tee -a "$report"
            task_rc=${PIPESTATUS[0]}
            if [ "$task_rc" = 0 ]; then task_result="finished"; else task_result="failed (exit $task_rc)"; fi
            ;;
    esac
fi

say ""
say "== Summary"
problems=0
if [ "$doctor_rc" != 0 ]; then
    say "Health check (doctor): PROBLEM - doctor did not finish (exit $doctor_rc)."; problems=1
elif printf '%s' "$doctor_json" | grep -q '"status":"issues"' || [ "$doctor_issues" != 0 ]; then
    say "Health check (doctor): some checks are marked missing or failed (see above)."; problems=1
else
    say "Health check (doctor): all checks ok."
fi
if [ "$self_rc" = 0 ]; then
    say "Screen, pill and input check (self-check): passed."
else
    say "Screen, pill and input check (self-check): PROBLEM (exit $self_rc)."; problems=1
fi
case "$task_result" in
    finished) say "First task: finished." ;;
    skipped)  if [ "$have_key" = 1 ]; then say "First task: skipped."; else say "First task: skipped (no OpenRouter API key)."; fi ;;
    *)        say "First task: PROBLEM - $task_result."; problems=1 ;;
esac
if [ "$problems" = 0 ]; then
    say "Finished. No problems found. The report is in $report"
else
    say "Finished with problems (see above). The report is in $report"
fi
exit "$problems"
