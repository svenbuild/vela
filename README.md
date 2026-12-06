# Vela

Vela is a file manager for Linux and Windows. It takes part of its layout from
the Windows 11 Explorer and has a black, dot-matrix look.

**Status: in development.** There is no stable release yet.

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
npm run tauri:build    # installers in src-tauri/target/release/bundle
```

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
