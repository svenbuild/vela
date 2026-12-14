<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/readme/wordmark-dark.png">
  <img src="docs/readme/wordmark-light.png" alt="Vela" width="240">
</picture>

<p><strong>Fast, minimal file manager for Linux and Windows.</strong><br>
Explorer-style layout, split panes and tabs, a dotted monochrome look.</p>

<p>
  <a href="https://github.com/svenbuild/vela/releases"><img src="https://img.shields.io/github/v/release/svenbuild/vela?include_prereleases&style=flat-square&label=release&labelColor=000000&color=1a1a1a" alt="Release"></a>
  <a href="LICENSE.md"><img src="https://img.shields.io/badge/license-GPL--3.0--or--later-1a1a1a?style=flat-square&labelColor=000000" alt="License: GPL-3.0-or-later"></a>
  <img src="https://img.shields.io/badge/platforms-Linux%20%7C%20Windows-1a1a1a?style=flat-square&labelColor=000000" alt="Platforms: Linux and Windows">
</p>

<img src="docs/readme/hero.webp" alt="Vela showing a folder of wallpapers in large icons with the details pane" width="100%">

</div>

<br>

<div align="center">
  <img src="docs/readme/demo.webp" alt="Opening a folder, stepping through images in Quick View and splitting the window from the command palette" width="100%">
  <sub><a href="docs/readme/demo.mp4">Watch as MP4</a></sub>
</div>

## Features

<table>
  <tr>
    <td width="50%"><img src="docs/readme/home.webp" alt="Home page"><br><b>Home</b><br><sub>Clock, drives, quick access folders, favourites and recent files.</sub></td>
    <td width="50%"><img src="docs/readme/split.webp" alt="Two panes side by side"><br><b>Split panes and tabs</b><br><sub>Up to 16 panes, each with its own tabs. Drag files and tabs between them.</sub></td>
  </tr>
  <tr>
    <td><img src="docs/readme/palette.webp" alt="Command palette"><br><b>Command palette</b><br><sub>Every main command with its shortcut, one key press away.</sub></td>
    <td><img src="docs/readme/quickview.webp" alt="Quick View"><br><b>Quick View</b><br><sub>Press Space to preview a file, arrow keys to step through the folder.</sub></td>
  </tr>
  <tr>
    <td><img src="docs/readme/gallery.webp" alt="Gallery"><br><b>Gallery</b><br><sub>All photos and videos from your folders, grouped by month.</sub></td>
    <td><img src="docs/readme/light.webp" alt="Light theme"><br><b>Themes</b><br><sub>Dark, light and ready-made colour sets, own colours, fonts and density.</sub></td>
  </tr>
</table>

- Details, list, tiles and four icon sizes, with sorting and grouping
- Copy and move with progress, conflict handling and undo
- Archives: zip, tar, 7z, and RAR extraction
- Search in subfolders and on This PC, tags, trash, batch rename, properties with permissions
- SMB, SFTP and NFS network locations, USB drives, sharing on the local network
- Works with the clipboard and drag and drop of other apps
- Can be set as the default file manager
- 17 languages, including right-to-left

## Install

Download Vela from [GitHub Releases](https://github.com/svenbuild/vela/releases).
Every release includes `SHA256SUMS` for verification. Replace `<version>` below
with the version you downloaded.

<details>
<summary><b>AppImage</b> (any Linux distribution)</summary>

```sh
chmod +x Vela-<version>-linux.AppImage
./Vela-<version>-linux.AppImage
```

Vela offers new versions from inside the app.
</details>

<details>
<summary><b>deb</b> (Debian, Ubuntu)</summary>

```sh
sudo apt install ./Vela-<version>-linux.deb
```

The package is named `vela-file-manager`. Remove it with
`sudo apt remove vela-file-manager`.
</details>

<details>
<summary><b>rpm</b> (Fedora, openSUSE)</summary>

```sh
sudo dnf install ./Vela-<version>-linux.rpm
```

The package is named `vela-file-manager`. Remove it with
`sudo dnf remove vela-file-manager`.
</details>

<details>
<summary><b>Nix</b></summary>

```sh
nix run github:svenbuild/vela
# or install it
nix profile install github:svenbuild/vela
```

For a tagged version, append `/v<version>` to the flake URL.
</details>

<details>
<summary><b>Windows</b></summary>

Run `Vela-<version>-windows-setup.exe`. Vela offers new versions from inside the app.

Portable: unpack `Vela-<version>-windows-portable.zip` into a folder you can write to and run `vela.exe`.
Settings and data stay in `vela-data` next to it.

For later updates in either Windows edition, choose **Install and restart** in the
notification or **Settings > App updates**. Vela checks the download and waits for
file operations and unsaved Quick View edits before restarting. The portable
edition replaces only the executable. Versions up to 1.0.10 still need a manual
update to get this feature.
</details>

## Build from source

<details>
<summary><b>NixOS</b></summary>

```sh
nix-shell
npm ci
npx tauri dev                          # run in dev mode
npx tauri build --debug --no-bundle    # debug binary in src-tauri/target/debug/vela
```
</details>

<details>
<summary><b>Other Linux distributions and Windows</b></summary>

1. Install the [Tauri v2 prerequisites](https://v2.tauri.app/start/prerequisites/)
   for your system (Rust, Node.js 24, and on Linux WebKitGTK 4.1).
2. Run:

```sh
npm ci
npm run tauri:dev      # run in dev mode
```
</details>

<details>
<summary><b>Checks</b></summary>

```sh
npm run lint:check
npm run ts
npm run test:unit:run
cd src-tauri && cargo test
```
</details>

See [Packaging Vela](docs/PACKAGING.md) for installers and Linux bundles, and
[CONTRIBUTING.md](CONTRIBUTING.md) before you open a pull request.

## License

GNU General Public License v3.0 or later. See [LICENSE.md](LICENSE.md).
