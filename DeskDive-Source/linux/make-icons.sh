#!/usr/bin/env bash
# Puts DeskPilot with its icon on the desktop and in the menu. No root password. Run it again after
# moving the folder.
set -eu
here="$(cd "$(dirname "$(readlink -f "$0")")" && pwd)"
menu="${XDG_DATA_HOME:-$HOME/.local/share}/applications"
desk="$(xdg-user-dir DESKTOP 2>/dev/null || true)"; [ -d "$desk" ] || desk="$HOME/Desktop"
mkdir -p "$menu"
write() {
    printf '%s\n' '[Desktop Entry]' 'Type=Application' 'Name=DeskPilot AI' \
        'Comment=AI desktop pilot (window, pill and engine)' "Exec=\"$here/deskpilot\"" "Path=$here" \
        "Icon=$here/deskpilot-ai.png" 'StartupWMClass=deskpilot' 'Terminal=false' 'Categories=Utility;' \
        'StartupNotify=false' > "$1"
    chmod 755 "$1"
}
write "$menu/deskpilot-ai.desktop"
if [ -d "$desk" ] && [ "$desk" != "$HOME" ]; then
    write "$desk/DeskPilotAI.desktop"
    gio set "$desk/DeskPilotAI.desktop" metadata::trusted true 2>/dev/null || true
fi
echo "DeskPilot AI is on the desktop and in the menu."
