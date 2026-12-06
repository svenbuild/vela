# Packaging Vela

## Build from source

Install the [Tauri v2 prerequisites](https://v2.tauri.app/start/prerequisites/)
and run `npm ci` for the native bundles.

| Format | Build command |
| --- | --- |
| AppImage, deb and rpm on Linux | `NO_STRIP=true npm run tauri:build -- --bundles appimage,deb,rpm` |
| NSIS installer on Windows | `npm run tauri:build -- --bundles nsis` |
| Nix flake on Linux | `nix build` |

Tauri places packages in `src-tauri/target/release/bundle/`. The flake calls
[package.nix](../package.nix) and puts the executable at `result/bin/vela`.
If `package-lock.json` changes, update the npm hash with
`nix run nixpkgs#prefetch-npm-deps -- package-lock.json`.

The deb and rpm recommend Bubblewrap and RAR tools. The Nix wrapper puts
Bubblewrap on Vela's PATH. See [Linux desktop integration](../packaging/linux/README.md)
for the FileManager1 service template.

## Publish a release

1. Set the version in `package.json`, run `npm install --package-lock-only` and
   `npm run sync-version`, then refresh `src-tauri/Cargo.lock` with
   `cargo metadata --manifest-path src-tauri/Cargo.toml --format-version 1 > /dev/null`.
   Add the dated release entry to the [AppStream metadata](../packaging/linux/io.github.svenbuild.Vela.metainfo.xml).
2. After the version bump lands on `main`, push the matching tag, such as `v1.0.0`.
   The [Release workflow](../.github/workflows/release.yml) creates a draft
   with the AppImage, deb, rpm, Windows installer and `SHA256SUMS`.
3. Verify the assets and checksums, then publish the draft.
