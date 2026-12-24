#!/bin/sh
set -eu
cd "$(dirname "$0")"
apps="${XDG_DATA_HOME:-$HOME/.local/share}/applications"
install -Dm755 nitroview "$HOME/.local/bin/nitroview"
mkdir -p "$apps"
cat > "$apps/nitroview.desktop" <<ENTRY
[Desktop Entry]
Type=Application
Name=NitroView Ultra Lite
Exec="$HOME/.local/bin/nitroview" %F
Icon=image-x-generic
Categories=Graphics;Viewer;
MimeType=image/jpeg;image/png;image/webp;image/bmp;image/gif;
Terminal=false
ENTRY
