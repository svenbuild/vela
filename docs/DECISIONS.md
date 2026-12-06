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
| Distribution | GitHub Releases (AppImage, deb, rpm, Windows NSIS installer, SHA256SUMS) and the Nix flake in this repo. No store or distro submissions, decided by the owner on 2026-12-06. |
| Languages | All 17 Sigma languages. |
| Customization | Everything about the look can be changed later in an Appearance settings page: colours and themes (Glyph live, presets, own colour per role, theme files to import and export), fonts per role, sizes and density, radius, gaps, borders, transparency and blur, animations on/off and their speed, which bars and panels are visible and where, icon style, and a custom CSS field. |
| Owner's PC | After 1.0, Vela becomes the default file manager on the owner's NixOS PC (Thunar stays installed). |

## Technical (decided during the work)

| Topic | Decision | Why |
| --- | --- | --- |
| App ID | `io.github.svenbuild.Vela` | The Linux desktop entry and AppStream metadata use a reverse-DNS ID under the owner's namespace. |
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
| Release assets | `Vela-<version>-linux.AppImage`, `.deb`, `.rpm`, `Vela-<version>-windows-setup.exe` and `SHA256SUMS`. The updater offers the AppImage to self-managed Linux installs and the setup to installed Windows copies. Managed installs and copies without a matching asset get a release-page link. | One naming scheme for CI and updater. |
| CI | Lint, types, unit tests, `cargo test` and a Linux debug build on Ubuntu 24.04, plus `cargo test` and a debug build on Windows. CI also evaluates the Nix flake without building. The Windows WebDriver e2e job is dropped from CI; it still runs locally with `npm run test:e2e`. | Keep CI to the agreed jobs. |
| Windows portable | No portable zip in releases for now. The portable mode stays in the code. | Not in the 1.0 distribution list. |
| License notice | LICENSE.md keeps Sigma's notice and adds that Vela is a modified version. | GPL-3 asks for a notice on modified works. |
| Design tokens | All colours, fonts, sizes, gaps, lines, radii and durations come from `--vela-*` variables in `src/styles/tokens.css`; components never hard-code them. Three layers, later ones win: built-in theme (dark/light), Glyph live palette, user overrides (`appearance.tokens`). `appearance.customCss` is added last. `--vela-motion` scales every duration (0 turns animations off). | One place to change the look, so the Appearance page only has to write settings. |
| Layout flags | `appearance.layout`: nav pane `left`, `right` or `hidden`; command bar and status bar on/off. The details pane keeps Sigma's `navigator.infoPanel.show`. Its side (left/right) comes with the M2 pane layout. | The page that sets them comes after M1; M2 rewrites the pane area. |
| Defaults | Theme dark (the black, white and red fallback when Glyph is off), font Space Grotesk, no grouping (folders and files mixed until M3 sorting), Sigma's colour overlay (infusion) off, no dialog blur. Settings migrations fill missing values with these defaults. | Match the renders. Sigma's overlay greyed out the whole UI. |
| Content Security Policy | All webviews only load from the app itself, the asset protocol (local files), `data:` and `blob:`; IPC is allowed. Nothing from the internet, also not from custom CSS. Remote images in previews (for example badges in a README) do not load. | Custom CSS and previewed files must not reach the network. The updater runs in Rust and is not affected. |
| Internal names | Internal identifiers such as the `sigma-ui` CSS classes and the `sfm://` virtual path stay. | Not visible to users; renaming adds risk without benefit. |
| Pane model | A workspace holds a flat list of panes (each with its own tabs and active tab), a layout tree of horizontal and vertical splits with sizes in percent, and the focused pane. Splits in the same direction are merged into one row or column. | The flat list keeps tab lookups and path updates simple; the tree gives nested splits. |
| Old tab groups | Panes are saved under their own key `paneWorkspaces`. Sigma's tab groups under `workspaces` are never written, so an older build still opens its own last session. They are read only when no pane data exists: the first tab of every group goes to pane 1, the second tab of split groups to pane 2 (side by side). The current tab stays active. | Keeps every saved tab and makes a downgrade safe. |
| Broken saved panes | On load, repeated pane, tab and split ids get new ids, a pane keeps one place in the layout, panes over 16 are closed with their tabs moved to the neighbour pane, every split size gets at least 5 % (equal sizes when that does not fit) and all sizes add up to 100. If no pane is usable, the old tab groups are used. | A broken file must not lose tabs or break closing panes. |
| Closing a pane | Its tabs move to the neighbour pane that takes over its space. Closing the last tab of a pane removes the pane. | No tab is lost by closing a pane. |
| Split keys | Split button: one pane splits right, more panes merge into the focused pane. This toggle has no default key (it is in the command palette and can be bound in settings), because merging has no undo and Ctrl+S is pressed by reflex. Ctrl+Shift+S splits right, Ctrl+Shift+D splits down, Ctrl+Shift+W closes the pane, Ctrl+Arrow moves the focus. A new pane opens the folder of the tab it was split from. | The spec makes split an on/off button; these keys were free. |
| Tab drag | Tabs are dragged with pointer events instead of `vue3-smooth-dnd`. On a tab strip the tab moves there; on the outer quarter of a pane it opens a new split on that side; in the middle it moves into that pane. | Smooth-dnd cannot drop between strips and on pane edges. |
| Tab menu scope | "Close other tabs" and "Close all duplicates" act only on the pane of the tab; "Close all tabs" resets the window as in Sigma. Split and close pane are disabled while global search is open. | Each pane has its own tabs. |
| Paste to pane | The "Paste to pane 1 / 2" buttons stay for exactly two panes. With more panes, or while global search is open, paste goes to the focused pane. Linked mode: the first pane drives the second. | Sixteen paste buttons do not fit. |
| Global search | Shows next to the focused pane only; the split layout is kept and comes back when search closes. Meanwhile no pane is added or removed: no split, no edge drop of a tab, no move of the last tab of a pane, and the last tab of a pane stays open (a message says why). | Sigma closed the split and lost the second pane's folder. |
| Helper sandbox | External thumbnailers and RAR tools run inside bubblewrap (`bwrap`) when it is installed and works: read-only bind of the input file, one private writable output folder, no network (`--unshare-all`), new session, only the needed environment variables (`PATH`, locale, `XDG_DATA_DIRS`), die with Vela. Without bwrap they run as before, like in Thunar or KDE. | They parse untrusted files. |
| RAR extraction | The archive is listed before it is extracted. Names are checked first; then the tool unpacks once into a private hidden folder inside the destination, must have unpacked exactly the listed entries (path and type), and each file is moved into place without replacing anything; files the tool unpacked as hard links are copied. A tool that cannot read RAR at all (p7zip without its RAR codec) counts as missing. Extraction stops before unpacking when the listed size does not fit the free space. Encrypted RAR archives are refused with a message. | No tool writes anything before Vela checked the names. |
| Archive limits | At most 1,000,000 entries, 1 TiB unpacked, 1 GiB decoder memory (7z, xz), 256 folder levels and 4096 bytes per entry path, checked while the archive is read. A 7z header may be about 10 MiB, enough for 100,000 and more entries: the 7z reader reserves memory for every entry the header declares before Vela can count them. | Stops archive bombs; real archives stay far below. |
| Extraction output | Every output path is opened below the destination without following links (Linux: `openat2` with `RESOLVE_BENEATH`; Windows: no reparse point on the way). An entry inside a file or link of the same archive is refused. A rollback only removes files that are still the ones the job made. | A folder swapped for a link during extraction cannot send files elsewhere. |
| Windows network locations | SMB via UNC paths or a mapped drive. SFTP and NFS mounting are out of scope for 1.0. | Windows SMB is built in. GVfs and the SSHFS fallback are Linux integrations. |
| Gallery sources | Pictures is always included. Extra folders are saved in settings. Vela lists media recursively without following links in subfolders and caches each listing for the app session. Refresh rereads the sources. | Reopening Gallery avoids disk scans. The grid virtualizes rows and releases thumbnails as they leave the viewport. |
| Gallery dates | Group by the file's last modification month and year in local time. | It uses metadata already available on Linux and Windows and works for videos and photos. |
| Home | Quick access uses the existing editable directory cards. Favourites and the six latest files use Sigma's stats, and the banner and drives remain on Home. | The same listings are available without visiting the dashboard. |
| Context menu | Put available Open actions first, then Cut, Copy, Paste, Rename and Delete in a keyboard-accessible row. Empty space offers New and Paste first, with folder-specific extras under More. Properties uses the native Windows dialog and the existing file-manager properties view on Linux. | Common actions are in the same order across entry types while drive protections still apply. |
