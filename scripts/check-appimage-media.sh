#!/usr/bin/env bash
# Check that an AppImage AppDir carries the GStreamer plugins WebKitGTK needs.
# Without autoaudiosink WebKit aborts the web process as soon as a page loads
# audio or video, for example a video thumbnail.
#   scripts/check-appimage-media.sh src-tauri/target/release/bundle/appimage/*.AppDir
set -euo pipefail

if (( $# != 1 )) || [[ ! -d $1 ]]; then
  echo "Usage: $0 <AppDir>" >&2
  exit 2
fi

missing=0
for file in \
  apprun-hooks/linuxdeploy-plugin-gstreamer.sh \
  usr/lib/gstreamer1.0/gstreamer-1.0/gst-plugin-scanner \
  usr/lib/gstreamer-1.0/libgstautodetect.so \
  usr/lib/gstreamer-1.0/libgstplayback.so \
  usr/lib/gstreamer-1.0/libgsttypefindfunctions.so \
  usr/lib/gstreamer-1.0/libgstisomp4.so \
  usr/lib/gstreamer-1.0/libgstmatroska.so \
  usr/lib/gstreamer-1.0/libgstlibav.so; do
  if [[ ! -e $1/$file ]]; then
    echo "::error::AppImage is missing $file"
    missing=1
  fi
done
exit "$missing"
