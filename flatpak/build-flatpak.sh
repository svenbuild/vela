#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")/.."
app_id=io.github.svenbuild.Vela
version=$(node -p "require('./package.json').version")
manifest="flatpak/$app_id.yml"

# Build the checkout so this command also works before the first release tag.
local_manifest=$(mktemp flatpak/.vela-local.XXXXXX.yml)
trap 'rm -f "$local_manifest"' EXIT
sed '/^      - {type: git, url: .*github.com\/svenbuild\/vela\.git/s|.*|      - {type: dir, path: .., skip: [.git, .flatpak-builder, flatpak, node_modules, dist, result, src-tauri/target]}|' \
  "$manifest" > "$local_manifest"

git submodule update --init flatpak/shared-modules
mkdir -p flatpak/output
flatpak-builder --user --force-clean --disable-rofiles-fuse --install-deps-from=flathub \
  --repo=flatpak/.repo --state-dir=flatpak/.flatpak-builder flatpak/.build "$local_manifest"
flatpak build-bundle flatpak/.repo "flatpak/output/Vela-${version}-linux.flatpak" "$app_id"
