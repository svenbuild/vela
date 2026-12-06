{ pkgs ? import <nixpkgs> { } }:

let
  deps = import ./nix/deps.nix pkgs;
  runtimeLibs = deps.buildInputs ++ (with pkgs; [
    libsoup_3
    cairo
    pango
    gdk-pixbuf
    atk
    harfbuzz
    librsvg
    openssl
    dbus
    xdotool
    xz
    zlib
    stdenv.cc.cc.lib
  ]);
in
pkgs.mkShell {
  nativeBuildInputs = deps.nativeBuildInputs ++ (with pkgs; [
    rustc
    cargo
    clippy
    rustfmt
    gobject-introspection
    xdg-utils
    # bsdtar, used for RAR archives (also in the Rust tests)
    libarchive
    # sandbox for thumbnailers and RAR tools (also in the Rust tests)
    bubblewrap
  ]);

  buildInputs = runtimeLibs ++ (with pkgs; [
    gst_all_1.gstreamer
  ]);

  LD_LIBRARY_PATH = pkgs.lib.makeLibraryPath runtimeLibs;
  GIO_MODULE_DIR = "${pkgs.glib-networking}/lib/gio/modules/";
  XDG_DATA_DIRS = "${pkgs.gsettings-desktop-schemas}/share/gsettings-schemas/${pkgs.gsettings-desktop-schemas.name}:${pkgs.gtk3}/share/gsettings-schemas/${pkgs.gtk3.name}";
}
