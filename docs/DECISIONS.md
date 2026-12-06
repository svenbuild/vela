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
| Home banner media | Sigma's bundled photos and videos are replaced by own Glyph-style artwork. | Their licenses are not documented. |
| Updater | Checks `svenbuild/vela` releases. | Must not offer upstream Sigma builds. |
