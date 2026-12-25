{
  lib,
  rustPlatform,
  pkgs,
  importNpmLock,
  bash,
  bubblewrap,
  cacert,
  ffmpegthumbnailer,
  glib,
  libayatana-appindicator,
  libarchive,
  poppler-utils,
  udisks,
  which,
  xdg-utils,

  source,
  sourceVersion,
  cargoLock,
}:

let
  deps = import ./nix/deps.nix pkgs;
in
rustPlatform.buildRustPackage (finalAttrs: {
  pname = "vela";
  version = sourceVersion;

  src = source;

  inherit cargoLock;
  cargoRoot = "src-tauri";
  buildAndTestSubdir = finalAttrs.cargoRoot;
  buildFeatures = [ "tauri/custom-protocol" ];

  npmDeps = importNpmLock { npmRoot = ./.; };

  inherit (deps) buildInputs;
  nativeBuildInputs = deps.nativeBuildInputs ++ [ importNpmLock.npmConfigHook ];

  nativeCheckInputs = [
    bash
    # A test starts an HTTPS client, which needs the CA certificates.
    cacert
    libarchive
    which
  ];

  # The Nix build sandbox restricts setuid, setgid and user extended attributes.
  checkFlags = [
    "--skip=archive::extract_output::tests::an_unpacked_file_reaches_a_share_from_a_local_folder"
    "--skip=archive::extract_output::tests::an_unpacked_file_without_read_permission_is_published"
    "--skip=system_integration::properties::linux::tests::recursive_chmod_changes_children_but_skips_symlinks"
    "--skip=system_integration::trash::platform::tests::staged_restore_preserves_times_and_extended_attributes"
  ];

  preBuild = ''
    npm run build
  '';

  postInstall = ''
    rm -rf "$out/lib"
    sh packaging/linux/install.sh "$out" "$out/bin/vela"
  '';

  preFixup = ''
    gappsWrapperArgs+=(
      --prefix PATH : ${lib.makeBinPath [ glib.bin udisks which xdg-utils ]}
      --suffix PATH : ${lib.makeBinPath [ bubblewrap ffmpegthumbnailer libarchive poppler-utils ]}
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
