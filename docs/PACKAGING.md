# Packaging Vela

## Build from source

Install the [Tauri v2 prerequisites](https://v2.tauri.app/start/prerequisites/)
and run `npm ci` for the native bundles.

| Format | Build command |
| --- | --- |
| AppImage on Linux | `npm run tauri:build:appimage` |
| deb and rpm on Linux | `npm run tauri:build` |
| NSIS installer on Windows | `npm run tauri:build -- --bundles nsis` |
| Nix flake on Linux | `nix build` |

Run `npm run tauri:build:linux` to build all three Linux bundles. The AppImage
build uses a separate Tauri config so it gets a visible desktop entry.
`tauri:build:linux` compiles once and then only bundles the AppImage with
`npm run tauri:bundle:appimage`, which needs that finished build.
Tauri places packages in `src-tauri/target/release/bundle/`. On Linux,
[tauri.linux.conf.json](../src-tauri/tauri.linux.conf.json) names the packages
`vela-file-manager` and keeps the binary at `/usr/bin/vela`, because another
project already ships a package called `vela`. The flake calls
[package.nix](../package.nix) and puts the executable at `result/bin/vela`.

Both the deb and rpm recommend Bubblewrap. The deb also recommends
`libarchive-tools`, `7zip-rar` or `p7zip-rar`, and the rpm recommends `bsdtar`.
Vela can also use a system-installed `unrar`. The Nix wrapper appends
Bubblewrap and `bsdtar` to Vela's PATH after the system tools.
See [Linux desktop integration](../packaging/linux/README.md)
for the FileManager1 service template.

## Publish a release

1. Set the version in `package.json`, run `npm install --package-lock-only` and
   `npm run sync-version`, then refresh `src-tauri/Cargo.lock` with
   `cargo metadata --manifest-path src-tauri/Cargo.toml --format-version 1 > /dev/null`.
   Add the dated release entry to the [AppStream metadata](../packaging/linux/io.github.svenbuild.Vela.metainfo.xml).
2. After the version bump lands on `main`, push the matching tag, such as `v1.0.0`.
   The [Release workflow](../.github/workflows/release.yml) creates a draft
   with the AppImage, deb, rpm, Windows installer, portable ZIP and `SHA256SUMS`.
   The installer and the portable ZIP are built in parallel jobs, because the
   portable config is compiled into `vela.exe`.
   The portable ZIP must contain `vela.exe` at its root. Both Windows builds
   embed the update helper. No separate helper download is required.
3. Keep the release in draft until the workflow succeeds. The upload job
   attaches files to that draft's release ID and verifies all bundles before
   attaching `SHA256SUMS`, then checks that the tag still points to the build
   commit. Verify the assets and checksums and publish the draft manually.
   A workflow retry reuses matching assets. If a rebuild
   produces different files, remove the old assets and checksum from the
   draft before retrying.
