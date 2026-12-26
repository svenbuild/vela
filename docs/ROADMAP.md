# Roadmap to Vela 1.0

Status: `todo`, `wip`, `review`, `done`. "Checked" means verified in the running
app with a screenshot (Linux; Windows where it applies).

## File workflows

| Feature | Status | Checked |
| --- | --- | --- |
| Quick View preserves text format, detects external changes and offers a copy | review | Automated tests, running app check pending |
| Open a local Windows shortcut target in Vela and select the file | review | Automated tests, running app check pending |
| Compare folders, inspect text side by side and copy selected files in either direction | review | Automated tests, running app check pending |
| Save project views and restore the previous layout | review | Automated tests, running app check pending |
| Sleeping network drives: a folder opened from another program opens when the drive answers (up to 30 s, in the background if the user went on), projects keep folders without an answer | done | Unit tests with no, late and missing answers; Linux (isolated X11, private SMB share awake and asleep for 3 and 9 s): Vela open, fresh start, user in another tab, project |
| Paste and verify on demand, undo hints in existing conflict dialogs | review | Automated tests, running app check pending |
| Use the file icon without logging an error for unsupported thumbnails | review | Automated tests, running app check pending |

## M0 Foundation

| Feature | Status | Checked |
| --- | --- | --- |
| Dev shell (`shell.nix`), builds and runs on NixOS | done | yes |
| Rebrand to Vela (name, IDs, icons, About, credits) | done | yes |
| Remove extensions/marketplace, macOS and CEF code | done | yes |
| Updater points to `svenbuild/vela` | done | tests only, no release yet |
| Updater offers the AppImage only to AppImage installs; deb, rpm and Nix get a package manager note | done | toast and Settings > App updates (isolated X11, stubbed release) |
| AppImage updates replace the running file in place after a SHA256SUMS check, then offer Restart now; a read-only folder falls back to Downloads, and Restart now starts the copy there | done | Linux e2e with the CI AppImage and a local fake release (isolated X11, appimage-run): rc.1 replaced itself with rc.2 and restarted into it; read-only folder saved to Downloads. 2026-12-09, CI AppImages 1.0.3 and 1.0.4 with a local fake release (isolated X11, appimage-run via binfmt): writable folder replaced and restarted into 1.0.4; read-only folder saved to Downloads and Restart now started 1.0.4 from there. Screens: `docs/design/screens/updater-*.png` |
| CI: lint, types, unit tests, Rust tests, Linux and Windows builds | done | |
| Settings choices update when the language changes | done | locale-switch regression test |

## M1 Look and shell

| Feature | Status | Checked |
| --- | --- | --- |
| Visual spec, tokens and rules (`docs/design/`) | done | `spec.html` |
| Glyph design tokens, bundled fonts (Doto, Space Grotesk, Space Mono) | done | yes |
| Live Glyph palette (`glyph.json`), fallback black/white/red | done | yes, real palette, fallback and a live change. A symlinked `glyph.json` whose target folder is renamed and recreated: watcher test |
| Title bar with window controls | done | yes |
| Command bar (New, Cut, Copy, Paste, Rename, Share, Delete, Sort, View, more) | done | yes |
| Navigation pane (Home, Gallery, Quick access, This PC, drives, Network, Trash) | done | yes |
| Details and preview pane | done | yes |
| Status bar | done | yes |
| More room for the file panes: tighter top and bottom rows, LAN share and status center on demand, details drawer on small windows | done | Linux (isolated X11) |
| Animations (glide easing, 140 ms) | done | yes |
| Dot loaders for folder loading, search, folder size and unknown transfers | done | Linux (isolated X11), dark and light |
| Appearance settings (themes, presets, own colours, theme files, fonts, density, shape, effects, layout, custom CSS) | done | yes |
| Startup colour on Windows (window opens in the page colour of the last run) | done | Windows VM |

## M2 Tabs and split view

| Feature | Status | Checked |
| --- | --- | --- |
| Workspace model: panes with own tabs, schema migration | done | yes |
| Up to 16 panes, horizontal and vertical splits, resizable | done | yes |
| Drag tabs between panes and to pane edges | done | yes |
| Drag files between panes (move, Ctrl copy, Shift move, Ctrl+Shift link) | done | yes |
| Alt+C copies, Alt+X moves the selection to the other pane (with more panes: the pane focused before) | done | Not yet checked in the running app |
| A folder opened from Home, Gallery or the navigation pane replaces the current tab; only middle click opens a new tab. "Folders" at the top of the navigation pane returns to the folder view | done | yes |
| Resize handles: a white line over the whole gap, double click resets folder tree, details pane, preview and pane splits to their default size | done | yes |
| Address bar editor (Alt+D, F4) grows with its list: the path field stays at the top, the list below is as tall as its rows, at most 86 % of the window as before | review | CSS checked in a layout mock-up (5 and 200 rows); not yet in the running app |
| The navigation pane (Home, Gallery, This PC ...) can be resized between 160 and 400 px, with mouse or arrow keys, left or right placement; double click resets to 208 px; the width is kept after a restart | done | yes |
| Focused pane drives command bar, info panel and the active tab mark | done | yes |
| Glyph look for panes: floating panels, pill tab strips, dot on the focused pane, 6 px gutters, drop zones | done | yes |
| Panes without focus show their files at 60 % brightness; tabs, address row and status line stay bright | done | Not yet checked in the running app |
| Reorder tabs by touch | done | Unit tests only, with synthetic touch and pointer events (hold then move drags, early move scrolls, second finger ignored). Not checked on a real touch screen: no touch hardware ([decision](DECISIONS.md)). |
| Middle click closes a tab, middle click on the free space of the tab strip opens a new tab | done | Unit tests only, not yet checked in the running app |
| Many tabs shrink evenly down to 96 px, then the tab strip scrolls | done | Layout checked in a static copy of the strip (3, 6, 12 tabs), not yet in the running app |
| Pane minimum 280 x 180 px, the split scrolls when the window is too small | done | yes |

## M3 File views

| Feature | Status | Checked |
| --- | --- | --- |
| Details view with columns | done | yes (Linux) |
| List view, including Home/End selection and horizontal scroll reset on direction changes | done | yes (Linux) |
| Tiles view | done | yes (Linux) |
| Icons: small, medium, large, extra large | done | yes (Linux) |
| Distinct file type icons: about 25 groups with own icon and colour, setting "Coloured file type icons" | done | yes (Linux, dark and light) |
| Extended file type icons: about 80 hand-drawn type icons (C, header, C++, Rust, Python, JS/TS, Vue, IAR, CVI/LabVIEW, linker, map, S19/HEX, CAD part, assembly, drawing and exchange, PCB, CAN databases, Office, email and more), file names like Makefile and .gitignore, glyph plus extension from 48 px, own colour per type (40 colours, each used by at most 2 types) | in progress | no (static preview at 16, 24 and 48 px, dark and light) |
| Mixed icon theme for files (Windows): icons registered by apps for types without a Vela icon, own icons of programs and shortcuts | done | Windows test build, checked by the owner (2026-12-17) |
| Sort: folders first, files first or mixed (per folder), natural name order, Kind names, Kind column sortable | done | Linux (isolated X11): Sort menu folder order, mixed sorting |
| Default folder view in Settings (view, sort, folder order, grouping, hidden items, reset all folders) | done | Linux (isolated X11) |
| Group by none, Kind, Date modified, Size, Name (per folder) | done | yes (Linux) |
| Multi-select (click, Shift, Ctrl, box), box selection on by default | done | Linux (isolated X11) in Details, List, Icons and Tiles: click, Ctrl toggle, Shift range, Ctrl+A, box, Shift+arrows. |
| Keyboard folder navigation: type to jump (typeahead, #127), Left/Right change folders in Details and List, going up selects the folder you came from, each folder of a tab keeps its selection and scroll | done | Linux (isolated X11) in Details, List and Icons: Right opens, Left and Alt+Up go up with the old folder selected, breadcrumb jumps select the child on the way, Back/Forward restore selection and scroll, Icons keep Left/Right in the row. Typing now jumps instead of filtering (#127 row below). |
| General > Search can remember and select the last query across tabs and panes until exit, off by default | implemented | Unit tests for closing, switching tabs, panes and scopes, selection, replacement and clearing. Running app check pending. |
| New search flow (#127): typeahead jumps to the next name containing the typed text, hint in the status line, Space stays Quick View plus Ctrl+Space, Backspace no longer goes back, setting for the typing pause and "Filter the list"; Ctrl+F opens the folder filter as a bar above the list, the nav row keeps only a magnifier button for it; "Include subfolders" searches the folder and all subfolders live (no depth limit, streamed, Stop/Esc, Load more at 10,000), also on shares and in archives, Ctrl+E and F3 open it; a compact "This PC" switch searches the whole system drive the same way (Linux skips `/proc`, `/sys`, `/dev`, `/run`, network, FUSE and automounts), Ctrl+Shift+F opens it; the global search panel, its index and settings page are removed | wip | Filter bar part: Linux (isolated X11) and Windows 11 VM: Ctrl+F opens and focuses, `rep` filters, Down then typing jumps inside the filtered list, `size:` with the column buttons, Esc and a folder change close it. Typeahead part: Linux (isolated X11) and Windows 11 VM: `rep` jumps with the hint, a miss turns red and keeps the selection, Space and Ctrl+Space open Quick View, Backspace stays in the folder, Alt+Left goes back. Subfolder part: Linux (isolated X11) and Windows 11 VM: Ctrl+E then `report` lists 7 results with their folders (20 levels deep, hidden, `.git`, `node_modules`), Load more at 10,000, opening a result and Back, X stops a search over `/` and `C:\`, Esc keeps the results, a second Esc closes the bar. This PC part: Linux (isolated X11) and Windows 11 VM: Ctrl+Shift+F from Home or Dashboard opens the bar with This PC on, a test file on the system drive is found with its full folder, the whole drive finishes and the app stays usable |
| Context menu in Windows order, flat without More, shell extensions at the bottom (empty space with View, Sort by, Group by, Refresh) | done | Linux (isolated X11), Windows VM |
| Windows app commands in the context menu: each shown once, commands Vela has hidden, apps with an icon in a strip, menu cached per file type and loaded on selection | in progress | Windows: unit tests, real menu not yet checked |
| Stop Windows launch retries after cancellation or denied permissions | in progress | Unit tests. Check a declined UAC prompt and a multi-file selection on Windows. |
| Home page (quick access, recent, favourites, banner) | done | Linux (isolated X11), visual check at 1280x800 and 760x600 |
| Favorites and tags stay when their drive or share is not connected; a favorite that cannot be found can be removed on Home | done | Linux (isolated X11): start without and with a private SMB share, removal with the mouse. Windows: unit test only, not yet checked in the running app |
| A tab keeps its folder when its drive or share is not connected at the start or when the tab is clicked, with a Refresh button in the error view | done | Linux (isolated X11): start without a private SMB share, Refresh and Back after connecting it. Windows: not yet checked in the running app |
| Home banner layout: image right, left, full or off, keeps its aspect ratio on resize and zoom, height, width, max. image width, fill or whole image, fade edge, clock on/off | done | Windows test build, checked by the owner (2026-12-14) |
| Gallery page, live updates for changes in each source's top folder (subfolders need Refresh) | done | Linux (isolated X11), Windows VM |
| Quick View, tags | wip | Linux (private headless sway on the GPU, 2026-12-07): Quick View for image, PDF and text with Left/Right, tags add (Enter in the tag search creates the typed tag) and filter on the Dashboard. Video and audio on Linux come from a loopback media server (WebKitGTK rejects `asset://` for media): MP4, WebM, MPG and MP3 load, play and seek with real frames in the details pane, and in Quick View MP4, WebM and MP3 show frames and seek. Untested: an MP4 with an audio track that starts by itself (Quick View, details pane autoplay) stops after the first frame in the test session, which has no sound server (MP4 without audio, WebM and MP3 play on); check on a desktop with sound. |
| Quick View image zoom (wheel, Ctrl+wheel and pinch toward the pointer, `+` `-` `0`, double click fit / 100 %, drag to pan) and focus back to the main window on close | done | Linux (private Xvfb with openbox, 2026-12-07): 6000x4000 JPEG, PNG and SVG zoom, pan stops at the edges, `0` fits, double click 100 %, `-`, Right switches file and resets the zoom, the % label fades. SVG stays sharp when zoomed. Focus: main build gave focus to an xterm after Quick View closed with Space, this build returns it to Vela. Not tried: touchpad pinch, Wayland focus, Windows, RAW previews. |
| Lifetime stats on the Dashboard: streak and 26-week activity heatmap in the hero of every tab, Stats tab with totals, file types opened, persona, top folders, forgotten favorites, biggest folders and tags (local only, can be turned off and reset in Settings > Stats) | done | Windows test build, checked by the owner (2026-12-11) |
| Badges in the Stats tab: 33 badges with 80 tiers in 11 categories, segmented ring per category, tier pips, details on hover, never a notification | done | Windows test build, checked by the owner (2026-12-11) |
| Wrapped yearly recap, opened manually from Stats only | review | Automated tests, running app check pending |
| Quick View opens every file: unknown extensions open as text when the first 8 KB are plain text (also in the details pane), other files show their system thumbnail up to 1024 px, else "not supported"; Left/Right go through all files and each one is read only when shown | done | Windows test build, checked by the owner (2026-12-11): `.TUI` as text, CAD and Office pictures, strip thumbnails |
| Command palette with the main commands and their keys | done | Linux (isolated X11): opens on every page, runs page switch and view mode commands, `command-palette` |

## M4 File operations

| Feature | Status | Checked |
| --- | --- | --- |
| Copy/move with progress and conflict dialog | done | yes (Linux) |
| Undo | done | yes (Linux) |
| Trash: browse, restore, empty | done | Linux (isolated X11): selection, live changes, restore conflicts, and a 3,500-item bin. Windows VM pending. |
| Windows Recycle Bin change notifications | done | Start on subscription. Retry missing drive watches and poll for contents if the Shell registration is unavailable. |
| Rename, new file/folder, batch rename | done | yes (Linux) |
| Rename by a single click on the name of the selected item | implemented | Unit tests. Running app check pending. |
| Open with, set default app | done | Linux (isolated X11) and Windows VM: menu, Choose another app, Always use, new default shown at once. |
| Properties with permissions and owner | done | Linux (isolated X11) |
| Archives: zip, tar (.gz/.xz/.zst/.bz2), 7z; RAR extract only | done | ZIP modified-time regression test |
| Browse archives like folders, open and copy out entries; change zip, tar and 7z | review | Linux (isolated X11): browse zip, 7z and RAR with breadcrumbs, Back and Up; open a file from a zip; F2 rename, new folder and delete inside a zip; copy out of a 7z; RAR shows its read-only reason and New is off. Windows VM pending. Follow-ups: copied out entries keep their archive time, RAR entries show their time, archive folders get a size, own delete title, cut with Keep both leaves the clipboard (Linux, isolated X11). A 7z opens on double-click and Enter on Linux (7-Zip, p7zip, libarchive and Vela-made); the Windows case is not reproduced yet. |
| Thumbnails: images, RAW, video, PDF (Linux: freedesktop cache and thumbnailers; Windows: PDF page 1 from `Windows.Data.Pdf`, also in the details pane instead of the embedded viewer); JPEGs decoded at reduced size, jobs per CPU core | done | yes (Linux); PDF on Windows 11 (2026-12-09): details pane and Large icons show page 1 of a form PDF, nothing editable |
| CAD thumbnails on Linux and Windows: SolidWorks (SLDPRT, SLDASM, SLDDRW) and DWG show their stored preview, 3MF its stored thumbnail; STEP, IGES and DXF are drawn as white edges, STL, OBJ and 3MF meshes as grey shaded surfaces, on a dark square | done | Unit tests; backend renders of real SolidWorks 2015+ parts, assemblies and drawings and of OpenCascade STEP assemblies (29 MB in 3 s, debug build). Checked by the owner in the Windows test build (2026-12-11). |
| Thumbnails of every file in grid tiles and the details pane: Office and OpenDocument stored pictures on every platform, Windows thumbnail handlers (as in the Explorer), freedesktop thumbnailers on Linux | done | Unit tests; Windows shell thumbnails of PNG and JPEG checked from a test on Windows 11. Checked by the owner in the Windows test build (2026-12-11). |
| Office previews on Windows: page 1 of Word and Excel, slide 1 of PowerPoint, drawn by the installed Office for files without a stored picture; switch in Settings > General > File view | done | Unit tests; real docx, xlsx and pptx rendered by Office 365 from a test on Windows 11, protected and internet files fail at once, an open unsaved Word document, a running PowerPoint and a file opened into Vela's own Word stay untouched, Word and Excel options in the registry unchanged after Vela's Word quits, a Word ended during a file leaves no note in the registry and the next file gets a new Word, no Office window and no Office process left. Checked by the owner in the Windows test build (2026-12-11): Word, Excel and PowerPoint in the grid, the details pane and Quick View, on a real project folder. |
| Linux: built-in thumbnailers when none is installed: video frame (ffmpegthumbnailer), PDF page 1 (Poppler), Office page 1 (LibreOffice, setting Office previews, drawn once for all preview sizes); the Nix package brings Poppler, ffmpegthumbnailer and gst-libav | done | Linux (isolated X11): docx, xlsx without stored picture, odt, pdf and H.264 mp4 show previews in Large icons and Tiles |

## M5 System integration

| Feature | Status | Checked |
| --- | --- | --- |
| USB drives: mount, unmount, eject | done | Linux (isolated X11, loop device): unmounted list, plug-in event, mount on click, Unmount, Eject and busy errors. Linux (isolated X11, real USB stick, kept read-only): listed as not mounted, mount by clicking the Home card and the side panel entry, its folders listed, Unmount from the menu while a folder of it is open. Eject on Linux was not tried with the real stick, so it was not powered off. Windows VM (USB stick): Eject, also while the drive is open, and the busy error. Both: Eject is refused while a copy runs on the drive, and system disks have no Eject. |
| Linux: internal disks outside the system disk (mounted anywhere with their label, or unmounted to mount on click), boot and recovery partitions hidden | done | Linux (isolated X11, real UDisks2): fstab disk at /data and an unmounted NTFS SSD listed, mounting an internal disk not clicked (needs the admin password) |
| Drive tooltip: used, free, total, percent, file system and mount path after the normal tooltip delay, in the navigation pane and on the Home drive cards | done | Linux (private Xvfb): mounted root and a not mounted drive in both places. |
| Windows subst drives in the drive list | done | Windows VM: `subst X:` appears and `subst X: /D` disappears without Refresh, X: opens. Subst onto a network folder counts as subst. Kept out of automatic search roots. |
| Network: SMB, SFTP, NFS | done | Linux GVfs with a Network view that offers saved locations and Add network location in the main pane, an SSHFS fallback with cancellation cleanup, and NFS entries from fstab. Mount roots are protected from file actions. Disconnect and cancelled connections check the live mount identity. Network capacity is fetched separately from the mount list. Windows SMB via UNC paths and mapped drives with native credential prompts. Windows VM (loopback share): mapped drive lists, opens, copy, move, rename, delete, Properties, Quick View, and typed `\\server\share` opens on Enter. A hung network drive no longer blocks the drive list (1.5 s per letter, late results update it). Network drives and mounts are kept out of automatic search roots, and the Linux search scan skips network mounts below a root without opening them. Windows shares connected without a drive letter appear under Connected with Disconnect, and drive letters come first (`H: homes$`, `C: Windows`, `D: Local Disk`), the server stays in the tooltip. Linux (local Samba and SFTP): connect, browse, copy, disconnect; unreachable hosts fail in about 3 s. `\\server` alone does not list its shares yet. |
| Linux: Fylvo Desktop drive (fuse.fylvo) in the navigation pane after Gallery, context menu commands (keep on device, free up space, view online, copy share link), no automatic thumbnails or folder sizes there | done | Linux (isolated X11, the real ~/Fylvo mount): nav pane, Home card, browsing, menu entries passed to a stand-in program; real pin not run |
| Clipboard with other apps (Wayland, X11, Windows) | done | Hyprland with Thunar and isolated X11, copy and cut. Linux clipboard cleanup only updates selections Vela still owns. Clipboard content is not stored when Vela exits. |
| Windows clipboard change notifications | done | Clipboard format listener, with polling if registration fails. |
| Drag and drop with other apps (Wayland, X11, Windows) | done | Outgoing transfers currently offer copy only. Native pointer checks are pending. |
| Default file manager (xdg-mime, FileManager1 DBus; Windows) | done | Linux: one setting sets and resets `inode/directory`, installs the user D-Bus activation file and claims FileManager1. Checked in a private session (own HOME, XDG dirs and `dbus-run-session`): ShowFolders, ShowItems and ShowItemProperties work in a running Vela and start it through D-Bus activation when it is closed, ShowItems selects the items, turning it off restores the previous handler and removes the activation file. Windows repairs the current launcher at startup; limits in [DECISIONS](DECISIONS.md). |
| Vela as the Open / Save dialog on Linux (xdg-desktop-portal FileChooser backend, setting in Experimental) | review | Private session (own Xvfb, `dbus-run-session`, own portal with the gtk backend, temporary XDG folders), 2026-12-14: cold start through D-Bus activation, OpenFile with a MIME and a glob filter (URI with space and umlaut, exact `current_filter`), SaveFile, Escape (response 1), Close from the app, "System dialog" hands the call to gtk and forwards Close. Turning the setting on and off in the running app is covered by unit tests only. |
| Log in the app data (slow and hanging calls, main-thread hangs, crashes, minidumps from a second process) | in progress | Diagnostics build on a colleague's PC found the SOLIDWORKS hang. Rust and unit tests; release build not yet checked in the running app. |
| No shell extensions for SOLIDWORKS files in Vela's process, open via the Explorer, Explorer-style paths | in progress | Unit tests. Needs a check on a PC with SOLIDWORKS. |
| Optional further windows (Settings > General > Startup behavior): a later launch opens a new window, shared settings and stats, Quick View through the main window | implemented | Unit tests; portable Windows debug build handed to the owner for the check (2026-12-15). Released on the owner's request; a full check with Win+E and folders from other apps is still open. |
| Saved data survives damage: settings, tabs, favorites, tags and statistics are backed up at the start and restored when a file is cut off, empty or missing, also on a full disk; a start writes nothing that did not change | done | Rust tests for every state of file and backup and for a failed restore; Linux (isolated X11, 3 MB disk): disk full while saving, start with the disk still full keeps 5 favorites, 3 tagged items and 5,000 counted folders (before 0), first start, old settings version and second window |
| Open a folder in a new window from its context menu; LAN shares end with their further window | implemented | Unit tests. Running app check pending. |
| Context menu of SOLIDWORKS files from a helper process (entries and submenus, 10 s limit) | implemented | Helper checked on Windows with a text file: same legacy and modern menu as in Vela, 7-Zip submenu included. Needs a check on a PC with SOLIDWORKS. |
| Windows shortcuts | done | Linux (isolated X11): Backspace, Alt+D, F4, Ctrl+E, F3, Alt+P. Other Explorer keys were already defaults. |
| Ctrl+Shift+C copies the paths of the selection (Explorer's Copy as path), else the current folder | in progress | Type check, lint and shortcut tests. Not yet checked in the running app. |
| LAN sharing | done | Linux: shared a file, a folder (FTP and stream) and two files; curl fetched them; Stop closes both ports, also during a running download. Glyph look in the app and on the served page. Random links, per-share options (upload, HTTPS only, stop after, password) and web mode: covered by tests, check in the running app open. IP link first, IP of the default-route card, mDNS switch (off by default): tests, not yet checked in the running app |
| LAN share tests run offline | done | HTTP and HTTPS listen on loopback only. Tests simulate mDNS registration and verify link changes without advertising files to other devices. |
| LAN share: the visitor's browser reuses photos it already has (ETag, 304) | done | Linux (isolated X11, share page in headless Firefox and Chromium) |
| LAN share: small previews in the photo overview | done | Linux (isolated X11, share page in headless Firefox and Chromium: rotated photo, transparent PNG, GIF, AVIF, broken JPEG); Windows not checked |
| Several LAN shares at once, readable link names, host name `explorer.local` in Settings, neutral share pages | done | Linux (isolated X11): two shares fetched with curl, unknown name 404, stop one keeps the other, Stop all frees the ports. |

## M6 Release

| Feature | Status | Checked |
| --- | --- | --- |
| AppImage, deb, rpm | done | release workflow |
| Package the Linux desktop entry and FileManager1 D-Bus activation | done | deb, rpm and Nix share the desktop ID and opt-in [service template](../packaging/linux/README.md) |
| Nix flake package | done | flake build and headless launch |
| Windows installer | done | release workflow |
| Windows portable zip in every release | done | release workflow |
| One-click Windows updates with automatic restart for installed and portable copies | implemented | Unit tests and headless Windows helper checks with stand-in executables. Pending a running-app check with real NSIS and portable releases. |
| README with screenshots | done | screenshots and demo from an isolated X11 session |
| All 17 languages complete | done | `npm run check-i18n` lists no untranslated keys |
| Release 1.0 on GitHub | done | version 1.0.0, release workflow |
| Vela as default file manager on the owner's PC | todo | |

## Performance

| Feature | Status | Checked |
| --- | --- | --- |
| Main-window search maintenance and protected staging indexes | done | First index of 120,309 items in 1.0 s; staging-lock tests ([numbers](PERFORMANCE.md)) |
| Global shortcuts initialize on first registration | done | First paint 1.1 to 1.2 s; shortcut registration tests |
| Directory watcher waits for filesystem events or its next deadline | done | Idle with a folder open: 0.18 % CPU, 33 wakeups/s; watcher tests |
| While Vela is hidden in the tray, a folder that keeps changing is read every 10 s; showing Vela refreshes it at once if a change is waiting | done | Linux (isolated X11), one growing file: 340 entries 117 to 8 reads/min and 3.5 to 1.5 % CPU, 10,000 entries 89 to 8 reads/min and 14.9 to 2.5 % CPU. The list is current 17 to 221 ms after showing; a folder deleted while hidden is left after about 10 s. Minimized on Windows not yet checked |
| Smaller index writer and glibc memory trimming after commits | done | 405 MB PSS for all 4 processes after indexing; staged-index commit test |
| Load translations on demand | done | First paint 1.1 to 1.2 s; language switch and settings search tests |
| Optimized release profile and reusable isolated resource probes | done | [PERFORMANCE.md](PERFORMANCE.md), [benchmark scripts](../scripts/perf/) |
| Drive list follows OS events: Linux mount table and GVfs mounts, Windows device and Shell drive events; slow poll only without events | done | Linux: a mount and unmount in the app's namespace update the navigation pane; drive watcher idles at 0.1 wakeups/s. Subscription and mount watcher tests |
| Faster filter, sort and views in large folders, faster details pane (150 ms slide) | done | Filter 100k `file_00` 2674 to 306 ms, sort 100k 104 to 75 ms ([numbers](PERFORMANCE.md)) |
| Large folders on Windows open from the folder listing; selecting, copying, pasting and comparing thousands of files; icons and item counts | done | Unit and Rust tests; frontend checked in a headless browser, not yet in the running app ([numbers](PERFORMANCE.md#large-folders-on-windows)) |
| Type filter matches only the name; theme change without GL no longer crashes the page | done | Linux (isolated X11, no GL): "m" keeps only names with m; Light, Dark, Light keep both tabs, the selection and the page. |
| Less WebView2 memory on Windows: CPU rasterization; the main window hidden in the tray or minimized tells WebView2 and uses little memory | done | Windows, 2 panes and 45 tabs, all processes: after the Gallery 841 to 715 MB, hidden in the tray 771 to 597 MB, scrolling as smooth ([numbers](PERFORMANCE.md#memory-on-windows)). First frame after restoring from the tray not yet checked on screen |
| A window whose web process dies reloads by itself and stays hidden in the tray; reopening shows the page, not a black window | done | Linux, NVIDIA in a private headless sway: web process killed while hidden, reopened through a second instance: black before, page after. |
