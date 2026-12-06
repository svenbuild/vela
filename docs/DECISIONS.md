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
| Customization | Everything about the look can be changed later in an Appearance settings page: colours and themes (Glyph live, presets, own colour per role, theme files to import and export), fonts per role, sizes and density, radius, gaps, borders, transparency and blur, animations on/off and their speed, which bars and panels are visible and where, icon style, and a custom CSS field. |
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
| Flatpak | Manifest kept and renamed to `io.github.svenbuild.Vela`, not built in CI yet. | Needed later for Flathub. |
| License notice | LICENSE.md keeps Sigma's notice and adds that Vela is a modified version. | GPL-3 asks for a notice on modified works. |
| Design tokens | All colours, fonts, sizes, gaps, lines, radii and durations come from `--vela-*` variables in `src/styles/tokens.css`; components never hard-code them. Three layers, later ones win: built-in theme (dark/light), Glyph live palette, user overrides (`appearance.tokens`). `appearance.customCss` is added last. `--vela-motion` scales every duration (0 turns animations off). | One place to change the look, so the Appearance page only has to write settings. |
| Layout flags | `appearance.layout`: nav pane `left`, `right` or `hidden`; command bar and status bar on/off. The details pane keeps Sigma's `navigator.infoPanel.show`. Its side (left/right) comes with the M2 pane layout. | The page that sets them comes after M1; M2 rewrites the pane area. |
| Defaults | Theme dark (the black, white and red fallback when Glyph is off), font Space Grotesk, no grouping (folders and files mixed until M3 sorting), Sigma's colour overlay (infusion) off, no dialog blur. Settings migrations fill missing values with these defaults. | Match the renders. Sigma's overlay greyed out the whole UI. |
| Content Security Policy | All webviews only load from the app itself, the asset protocol (local files), `data:` and `blob:`; IPC is allowed. Nothing from the internet, also not from custom CSS. Remote images in previews (for example badges in a README) do not load. | Custom CSS and previewed files must not reach the network. The updater runs in Rust and is not affected. |
| Internal names | Internal identifiers such as the `sigma-ui` CSS classes and the `sfm://` virtual path stay. | Not visible to users; renaming adds risk without benefit. |
