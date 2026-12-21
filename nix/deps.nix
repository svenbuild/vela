pkgs:
with pkgs;
{
  nativeBuildInputs = [
    nodejs_24
    pkg-config
    wrapGAppsHook3
  ];

  buildInputs = [
    aws-lc
    glib
    glib-networking
    gtk3
    gvfs
    webkitgtk_4_1
    gst_all_1.gst-plugins-base
    gst_all_1.gst-plugins-good
    gst_all_1.gst-plugins-bad
    # H.264, H.265 and other common video codecs, for video previews and thumbnails.
    gst_all_1.gst-libav
    libayatana-appindicator
    libx11
    zstd
  ];
}
