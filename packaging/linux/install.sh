#!/bin/sh
set -eu

prefix=$1
executable=$2
app_id=io.github.svenbuild.Vela
desktop=packaging/linux

install -Dm644 "$desktop/$app_id.desktop" "$prefix/share/applications/$app_id.desktop"
install -Dm644 "$desktop/$app_id.metainfo.xml" "$prefix/share/metainfo/$app_id.metainfo.xml"
install -Dm644 src-tauri/icons/vela-icon.svg "$prefix/share/icons/hicolor/scalable/apps/$app_id.svg"
install -Dm644 src-tauri/icons/128x128.png "$prefix/share/icons/hicolor/128x128/apps/$app_id.png"
if [ "$prefix" = /app ]; then
  install -Dm644 LICENSE.md "$prefix/share/licenses/$app_id/LICENSE.md"
else
  install -Dm644 LICENSE.md "$prefix/share/licenses/vela/LICENSE.md"
  # The standard bus name is shared by file managers. Keep activation opt-in.
  service="$prefix/share/vela/dbus-1/services/org.freedesktop.FileManager1.service"
  install -Dm644 "$desktop/org.freedesktop.FileManager1.service" "$service"
  sed -i "s|^Exec=/usr/bin/vela |Exec=$executable |" "$service"
fi
