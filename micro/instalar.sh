#!/bin/sh
set -eu
cd "$(dirname "$0")"
apps="${XDG_DATA_HOME:-$HOME/.local/share}/applications"
install -Dm755 nitroview "$HOME/.local/bin/nitroview-micro"
mkdir -p "$apps"
cat > "$apps/nitroview-micro.desktop" <<ENTRY
[Desktop Entry]
Type=Application
Name=NitroView Micro
Exec="$HOME/.local/bin/nitroview-micro" %F
Icon=image-x-generic
Categories=Graphics;Viewer;
MimeType=image/jpeg;image/png;
Terminal=false
NoDisplay=true
ENTRY
