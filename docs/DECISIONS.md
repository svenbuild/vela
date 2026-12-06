# Decisions

## Product (decided by the owner, 2026-12-06)

| Topic | Decision |
| --- | --- |
| Name | **Vela**, repo `svenbuild/vela` |
| Repo | Standalone repo with full Sigma history. README and About credit Sigma File Manager and Aleksey Hoffman. GPL-3.0-or-later. |
| Look | Glyph rice: black, panels `#0E0E0E`, white pills for active things, one red dot only for the active pane. Fonts Doto (large dot type), Space Grotesk (UI), Space Mono (upper-case labels). |
| Density | Compact like mockup C, style of mockup A (floating panels, pills). |
| Colours | Follow the Glyph palette live (`$XDG_STATE_HOME/rice/glyph.json`). Fallback without Glyph: black, white, red. |
| Windows 11 layout | Take part of it, not a copy: tab strip, nav row with back/forward/up/refresh, breadcrumb address bar, search, command bar, navigation pane (Home, Gallery, Quick access, This PC, drives, Network), details and preview pane, status bar, Windows shortcuts. |
| Split view | Every pane has its own tabs. One shared command bar acts on the focused pane. Up to 16 panes, split horizontally or vertically. Tabs and files can be dragged between panes. |
| File drag and drop | Ctrl copies, Shift moves, Ctrl+Shift creates a link where supported. Without modifiers, move within a volume and copy across volumes. Apply these rules in Vela and with other apps, and show the selected operation in the drag overlay. |
| Platforms | Linux and Windows. |
| Kept from Sigma | Global search, Quick View, tags, command palette, LAN sharing, dashboard and home banner. |
| Removed from Sigma | Extensions and the marketplace. |
| Price | Free, no donation links. |
| Distribution | GitHub Releases (AppImage, deb, rpm, Windows installer), Nix flake, Flathub, nixpkgs, AUR, winget. |
| Languages | All 17 Sigma languages. |
| Owner's PC | After 1.0, Vela becomes the default file manager on the owner's NixOS PC (Thunar stays installed). |

## Technical (decided during the work)

| Topic | Decision | Why |
| --- | --- | --- |
| App ID | `io.github.svenbuild.Vela` | Flathub needs a reverse-DNS ID that the owner controls. |
| Pane cap | 16 | Owner asked for a cap between 10 and 20. |
| Webview on Linux | WebKitGTK (Tauri default). The Chromium (CEF) variant is removed. | The CEF runtime is a stub in this checkout and doubles the build matrix. |
| Returning file drags | A native drag that leaves Vela and comes back remains copy-only. | Outbound drags offer copy so the receiving app cannot delete the originals. |
| macOS | Code is removed. | Not a target platform. |
| Windows signing | Unsigned in 1.0. | Signing needs a paid certificate or a SignPath approval in the owner's name. |
| Home banner media | Sigma's bundled photos and videos are replaced by own Glyph-style artwork. Until then one built-in black image with a white dot grid is used for the home banner, page backgrounds and the dashboard hero. Nothing is downloaded. | Their licenses are not documented. |
| Updater | Checks `svenbuild/vela` releases. | Must not offer upstream Sigma builds. |
| Version | Starts at 0.1.0. The changelog starts empty; release notes open on their own only when the changelog has an entry for the running version. | New product, Sigma's history does not apply. |
| Command palette | Kept with built-in commands only (open settings, reload window). | Its commands came from extensions. |
| Themes | Only the built-in themes (dark, light, system) and icon themes (default, system). | Extra themes came from extensions. |
| Icon | Placeholder in Glyph style: black rounded square, white dot-matrix V, one red dot. Source `src-tauri/icons/vela-icon.svg`. | Until a final icon exists. |
| Release assets | `Vela-<version>-linux.AppImage`, `.deb`, `.rpm` and `Vela-<version>-windows-setup.exe`. The updater offers the AppImage on Linux and the setup on Windows. | One naming scheme for CI and updater. |
| CI | Lint, types, unit tests, `cargo test` and a Linux debug build on Ubuntu 24.04, plus `cargo test` and a debug build on Windows. The Windows WebDriver e2e job is dropped from CI; it still runs locally with `npm run test:e2e`. | Keep CI to the agreed jobs. |
| Windows portable | No portable zip in releases for now. The portable mode stays in the code. | Not in the 1.0 distribution list. |
| Flatpak | Source build on GNOME with vendored Cargo and npm dependencies. GitHub release bundles are optional. | The same offline build can be tested locally before preparing a Flathub submission. |
| License notice | LICENSE.md keeps Sigma's notice and adds that Vela is a modified version. | GPL-3 asks for a notice on modified works. |
| Internal names | Internal identifiers such as the `sigma-ui` CSS classes and the `sfm://` virtual path stay. | Not visible to users; renaming adds risk without benefit. |

### Flatpak permissions

| Permission | Why Vela needs it |
| --- | --- |
| `filesystem=host` | Browse, copy, move, delete and trash files anywhere the user already has access, including removable volumes. |
| `filesystem=xdg-run/gvfs`, `filesystem=xdg-run/gvfsd`, `talk-name=org.gtk.vfs.*` | Access network mounts including SMB and SFTP, and use GIO-backed mounts and trash. |
| `system-talk-name=org.freedesktop.UDisks2` | Mount, eject and inspect drives through UDisks. |
| `own-name=org.freedesktop.FileManager1` | Handle requests to show folders and files when M5 integration is enabled. Owning the name also permits talking to it. Flatpak cannot export its shared activation file. |
| `talk-name=org.kde.StatusNotifierWatcher`, `filesystem=xdg-run/tray-icon:create` | Register the tray icon and let the host tray read its image. |
| `share=network` | Connect to remote file shares and discover and serve LAN shares. |
| `socket=wayland`, `socket=fallback-x11`, `share=ipc`, `device=dri`, `socket=pulseaudio` | Display the UI under Wayland or X11 and render and play media previews. |
