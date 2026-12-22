#!/bin/bash
# Builds and runs the fixture preview with a throwaway profile. Usage: ./RunTests.sh [-SkipEngine]
cd "$(dirname "$0")" || exit 1
out=$(powershell.exe -NoProfile -ExecutionPolicy Bypass -File BuildPreview.ps1 -Fixture "$@" 2>&1) || { echo "$out" | grep -E "error|failed" | head -20; echo "BUILD FAILED"; exit 1; }
T=$(mktemp -d); W=$(cygpath -w "$T")
USERPROFILE="$W" HOME="$T" APPDATA="$W" LOCALAPPDATA="$W" XDG_CONFIG_HOME="$W" timeout 90 ./test/DeskPilotAI.exe 2>/dev/null | tail -${LINES_SHOWN:-12}
code=${PIPESTATUS[0]}; echo "exit $code"; exit $code
