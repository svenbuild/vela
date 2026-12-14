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
install -Dm644 LICENSE.md "$prefix/share/licenses/vela/LICENSE.md"

# The standard bus name is shared by file managers. Keep activation opt-in.
service="$prefix/share/vela/dbus-1/services/org.freedesktop.FileManager1.service"
install -Dm644 "$desktop/org.freedesktop.FileManager1.service" "$service"
sed -i "s|^Exec=/usr/bin/vela |Exec=$executable |" "$service"

# File chooser backend of xdg-desktop-portal. Its bus name is Vela's own, so the service file
# is installed where the bus finds it. The portal only uses Vela once the setting puts it in
# the portal configuration.
install -Dm644 "$desktop/vela.portal" "$prefix/share/xdg-desktop-portal/portals/vela.portal"
portal_service="$prefix/share/dbus-1/services/org.freedesktop.impl.portal.desktop.vela.service"
install -Dm644 "$desktop/org.freedesktop.impl.portal.desktop.vela.service" "$portal_service"
sed -i "s|^Exec=/usr/bin/vela |Exec=$executable |" "$portal_service"
