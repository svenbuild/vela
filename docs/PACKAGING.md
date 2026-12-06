# Packaging Vela

## GitHub Releases

Set the version in `package.json`, update `package-lock.json` with
`npm install --package-lock-only`, run `npm run sync-version`, and refresh `src-tauri/Cargo.lock` with
`cargo metadata --manifest-path src-tauri/Cargo.toml --format-version 1 > /dev/null`. Add the
dated release entry to the [AppStream file](../packaging/linux/io.github.svenbuild.Vela.metainfo.xml).
After the version bump lands on `main`, push a matching tag such as `v1.0.0`.
The [Release workflow](../.github/workflows/release.yml) attaches the AppImage,
deb, rpm, Windows NSIS installer and `SHA256SUMS` to a draft. Inspect the
assets and publish the draft. To include Flatpak, set the repository variable
`RELEASE_FLATPAK` to `true` before pushing the tag, or rerun Release with the tag
and the Flatpak input enabled.

To build the native bundles locally after `npm ci`, run
`NO_STRIP=true npm run tauri:build -- --bundles appimage,deb,rpm` on Linux or
`npm run tauri:build -- --bundles nsis` on Windows.

## Nix flake and nixpkgs

Run `nix build` or `nix run` from the checkout. `nix develop` uses the same
dependencies as `nix-shell`. If `package-lock.json` changes, update the npm hash
in [package.nix](../package.nix) with
`nix run nixpkgs#prefetch-npm-deps -- package-lock.json`.

For nixpkgs, fork `NixOS/nixpkgs` and branch from `master`. Copy `package.nix`
and the released `src-tauri/Cargo.lock` to `pkgs/by-name/ve/vela/`. Set
`sourceVersion` to the release version and replace `lib.fakeHash` with the hash
reported by `nix-build -A vela` on its first run. Register your maintainer
details in `maintainers/maintainer-list.nix` in a separate commit and add
`meta.maintainers = [ lib.maintainers.<your-key> ];` to the recipe. Run
`nix-build -A vela` again, push to your fork and [open a PR against
`master`](https://github.com/NixOS/nixpkgs/blob/master/CONTRIBUTING.md).

## Flatpak and Flathub

Run `flatpak remote-add --user --if-not-exists flathub https://dl.flathub.org/repo/flathub.flatpakrepo`
and `npm run flatpak:build` with `flatpak-builder` and `appstreamcli compose` available. The bundle is in
`flatpak/output/`. To update the offline sources, run the
[flatpak-builder-tools generators](https://github.com/flatpak/flatpak-builder-tools)
from the Vela root:

```sh
flatpak-cargo-generator.py src-tauri/Cargo.lock -o flatpak/cargo-sources.json
flatpak-node-generator npm package-lock.json -o flatpak/npm-sources.json
```

Before tagging 1.0, add real PNG screenshots at
`docs/screenshots/explorer.png` and `docs/screenshots/quick-view.png`. Run
`appstreamcli validate packaging/linux/io.github.svenbuild.Vela.metainfo.xml`
after the images are on `main`.

After publishing, fork `flathub/flathub` with all branches and branch from
`new-pr`. Write the submission manifest yourself under
`io.github.svenbuild.Vela.yml` following the [submission
requirements](https://docs.flathub.org/docs/for-app-authors/requirements).
Include the generated dependency files and the `shared-modules` submodule
at the same revision as in Vela. Pin the Vela source to the published tag
and its commit SHA. Build and run the Flathub linter on the submission
manifest and repo, then open the PR against `flathub/flathub:new-pr` in the
GitHub web interface. Explain the [permissions](DECISIONS.md#flatpak-permissions)
in the PR. Follow the [Flathub submission guide](https://docs.flathub.org/docs/for-app-authors/submission).

## AUR

The [recipes](../packaging/aur/) use the tagged source for `vela` and the release
deb for `vela-bin`. For each, update `pkgver` and reset `pkgrel` to `1` for a
new version. On Arch run `updpkgsums` (from `pacman-contrib`),
`makepkg --printsrcinfo > .SRCINFO`, `makepkg -s` and `namcap PKGBUILD *.pkg.tar.zst`.
Add your maintainer line to each PKGBUILD. With your AUR account and SSH key,
clone `ssh://aur@aur.archlinux.org/vela.git` and
`ssh://aur@aur.archlinux.org/vela-bin.git`. In each checkout commit its own
`PKGBUILD` and `.SRCINFO` and push to AUR. [AUR submission rules](https://wiki.archlinux.org/title/AUR_submission_guidelines).

## winget

After publishing, use the x64 installer from the release. In the
[manifests](../packaging/winget/), set `PackageVersion` in all three files
and update the installer URL and the matching directory name. Replace
`InstallerSha256` with the installer hash from `SHA256SUMS` or compute it on
Windows with `Get-FileHash .\Vela-1.0.0-windows-setup.exe -Algorithm SHA256`.
Run `winget validate --manifest .\packaging\winget\1.0.0` and test the
installer. In your fork of `microsoft/winget-pkgs`, copy the version directory
to `manifests/s/svenbuild/Vela/` and [open a PR against
`master`](https://github.com/microsoft/winget-pkgs/blob/master/doc/Authoring.md).

## Optional Linux runtime tools

The Nix wrapper puts Bubblewrap (`bwrap`) on Vela's PATH. The deb and rpm
recommend `bubblewrap`, and the AUR packages list it as optional. Vela uses
it to sandbox external thumbnailers and RAR helpers when available. Flatpak
uses its own sandbox.

For RAR on native Linux, make a supported tool available on PATH. Use
`bsdtar` from libarchive (`libarchive-tools` on Debian and Ubuntu,
`bsdtar` on Fedora), or 7-Zip (`7z` or `7zz`) with its RAR decoder.
On Debian and Ubuntu, `7zip-rar` or `p7zip-rar` supplies the decoder where
available. These tools are optional for Vela.

## Linux D-Bus activation

The flake and AUR recipes install the service template under
`share/vela/dbus-1/services/`. With M5 FileManager1 support, copy that service
into `${XDG_DATA_HOME:-$HOME/.local/share}/dbus-1/services/` when choosing Vela
as your directory handler. Remove the user-level service when switching to a
different file manager.
