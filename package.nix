{
  lib,
  rustPlatform,
  fetchFromGitHub,
  fetchNpmDeps,
  npmHooks,
  nodejs_24,
  pkg-config,
  wrapGAppsHook3,
  aws-lc,
  bash,
  bubblewrap,
  glib,
  glib-networking,
  gtk3,
  gvfs,
  webkitgtk_4_1,
  gst_all_1,
  libayatana-appindicator,
  libx11,
  udisks,
  which,
  xdg-utils,
  zstd,

  source ? null,
  sourceVersion ? "1.0.0",
  cargoLock ? { lockFile = ./Cargo.lock; },
}:

rustPlatform.buildRustPackage (finalAttrs: {
  pname = "vela";
  version = sourceVersion;

  src =
    if source != null then
      source
    else
      fetchFromGitHub {
        owner = "svenbuild";
        repo = "vela";
        tag = "v${finalAttrs.version}";
        hash = lib.fakeHash;
      };

  inherit cargoLock;
  cargoRoot = "src-tauri";
  buildAndTestSubdir = finalAttrs.cargoRoot;
  buildFeatures = [ "tauri/custom-protocol" ];

  npmDeps = fetchNpmDeps {
    inherit (finalAttrs) src;
    hash = "sha256-+sA5e1eCiPrxAqeINK92D0YYVkzG6SKiJp/uRHCbiE4=";
  };

  nativeBuildInputs = [
    nodejs_24
    npmHooks.npmConfigHook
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
    libayatana-appindicator
    libx11
    zstd
  ];

  nativeCheckInputs = [
    bash
    which
  ];

  # The Nix build sandbox restricts setgid and user extended attributes.
  checkFlags = [
    "--skip=system_integration::properties::linux::tests::recursive_chmod_changes_children_but_skips_symlinks"
    "--skip=system_integration::trash::platform::tests::staged_restore_preserves_times_and_extended_attributes"
  ];

  preBuild = ''
    npm run build
  '';

  postInstall = ''
    sh packaging/linux/install.sh "$out" "$out/bin/vela"
  '';

  preFixup = ''
    gappsWrapperArgs+=(
      --prefix PATH : ${lib.makeBinPath [ bubblewrap glib.bin udisks which xdg-utils ]}
      --prefix LD_LIBRARY_PATH : ${lib.makeLibraryPath [ libayatana-appindicator ]}
    )
  '';

  meta = {
    description = "File manager with global search, quick previews and LAN sharing";
    homepage = "https://github.com/svenbuild/vela";
    license = lib.licenses.gpl3Plus;
    mainProgram = "vela";
    platforms = [
      "x86_64-linux"
      "aarch64-linux"
    ];
  };
})
