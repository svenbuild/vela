{ pkgs ? import <nixpkgs> { } }:

let
  runtimeLibs = with pkgs; [
    webkitgtk_4_1
    gtk3
    libsoup_3
    glib
    glib-networking
    cairo
    pango
    gdk-pixbuf
    atk
    harfbuzz
    librsvg
    openssl
    libayatana-appindicator
    dbus
    xdotool
    xz
    zlib
    stdenv.cc.cc.lib
  ];
in
pkgs.mkShell {
  nativeBuildInputs = with pkgs; [
    pkg-config
    rustc
    cargo
    clippy
    rustfmt
    nodejs_24
    wrapGAppsHook3
    gobject-introspection
    xdg-utils
    # bsdtar, used for RAR archives (also in the Rust tests)
    libarchive
    # sandbox for thumbnailers and RAR tools (also in the Rust tests)
    bubblewrap
  ];

  buildInputs = runtimeLibs ++ (with pkgs; [
    gst_all_1.gstreamer
    gst_all_1.gst-plugins-base
    gst_all_1.gst-plugins-good
    gst_all_1.gst-plugins-bad
  ]);

  LD_LIBRARY_PATH = pkgs.lib.makeLibraryPath runtimeLibs;
  GIO_MODULE_DIR = "${pkgs.glib-networking}/lib/gio/modules/";
  XDG_DATA_DIRS = "${pkgs.gsettings-desktop-schemas}/share/gsettings-schemas/${pkgs.gsettings-desktop-schemas.name}:${pkgs.gtk3}/share/gsettings-schemas/${pkgs.gtk3.name}";
}
