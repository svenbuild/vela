# Vela

Vela is a file manager for Linux and Windows. It takes part of its layout from
the Windows 11 Explorer and has a black, dot-matrix look.

**Status: in development.** There is no stable release yet.

## Install

Download Vela from [GitHub Releases](https://github.com/svenbuild/vela/releases).

- **Linux:** make the AppImage executable with `chmod +x` and run it, or
  install the deb with `sudo apt install ./Vela-<version>-linux.deb` or the rpm
  with `sudo dnf install ./Vela-<version>-linux.rpm`. Replace `<version>` with
  the version you downloaded.
- **Windows:** run `Vela-<version>-windows-setup.exe`.
- **Nix:** run `nix run github:svenbuild/vela` or install it with
  `nix profile install github:svenbuild/vela`. To use a tagged version, append
  `/v<version>` to the flake URL.

Release downloads include `SHA256SUMS` for verification. See
[Packaging Vela](docs/PACKAGING.md) for local package builds.

## Coming from Sigma File Manager

- Vela keeps its own profile. Settings, tags and workspaces from Sigma File
  Manager are not imported.
- Windows: if you turned on Sigma's replacement for the Open/Save dialogs, turn
  it off in Sigma first, then turn on Vela's.

## Build

### NixOS

```
nix-shell
npm ci
npx tauri dev                          # run in dev mode
npx tauri build --debug --no-bundle    # debug binary in src-tauri/target/debug/vela
```

### Other Linux distributions and Windows

1. Install the [Tauri v2 prerequisites](https://v2.tauri.app/start/prerequisites/)
   for your system (Rust, Node.js 24, and on Linux WebKitGTK 4.1).
2. Run:

```
npm ci
npm run tauri:dev      # run in dev mode
```

See [Packaging Vela](docs/PACKAGING.md) for installers and Linux bundles.

### Checks

```
npm run lint:check
npm run ts
npm run test:unit:run
cd src-tauri && cargo test
```

## Credit

Vela is based on [Sigma File Manager](https://github.com/aleksey-hoffman/sigma-file-manager)
by Aleksey Hoffman. Many thanks for the work it builds on.

## License

GNU GPLv3 or later. See [LICENSE.md](LICENSE.md).
