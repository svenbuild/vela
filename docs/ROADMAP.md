# Roadmap to Vela 1.0

Status: `todo`, `wip`, `review`, `done`. "Checked" means verified in the running
app with a screenshot (Linux; Windows where it applies).

## M0 Foundation

| Feature | Status | Checked |
| --- | --- | --- |
| Dev shell (`shell.nix`), builds and runs on NixOS | done | yes |
| Rebrand to Vela (name, IDs, icons, About, credits) | done | yes |
| Remove extensions/marketplace, macOS and CEF code | done | yes |
| Updater points to `svenbuild/vela` | done | tests only, no release yet |
| CI: lint, types, unit tests, Rust tests, Linux and Windows builds | review | |

## M1 Look and shell

| Feature | Status | Checked |
| --- | --- | --- |
| Visual spec, tokens and rules (`docs/design/`) | review | renders |
| Glyph design tokens, bundled fonts (Doto, Space Grotesk, Space Mono) | todo | |
| Live Glyph palette (`glyph.json`), fallback black/white/red | todo | |
| Title bar with window controls | todo | |
| Command bar (New, Cut, Copy, Paste, Rename, Share, Delete, Sort, View, more) | todo | |
| Navigation pane (Home, Gallery, Quick access, This PC, drives, Network, Trash) | todo | |
| Details and preview pane | todo | |
| Status bar | todo | |
| Animations (glide easing, 140 ms) | todo | |

## M2 Tabs and split view

| Feature | Status | Checked |
| --- | --- | --- |
| Workspace model: panes with own tabs, schema migration | review | yes |
| Up to 16 panes, horizontal and vertical splits, resizable | review | yes |
| Drag tabs between panes and to pane edges | review | yes |
| Drag files between panes (move, Ctrl copy, Shift move, Ctrl+Shift link) | review | yes |
| Focused pane drives command bar, info panel and the active tab mark | review | info panel and tab mark yes; command bar pending M1 |
| Reorder tabs by touch | todo | follow-up: needs `touch-action` on the tab strip without breaking its swipe scroll |

## M3 File views

| Feature | Status | Checked |
| --- | --- | --- |
| Details view with columns | todo | |
| List view | todo | |
| Tiles view | todo | |
| Icons: small, medium, large, extra large | todo | |
| Sort and group by | todo | |
| Multi-select (click, Shift, Ctrl, box) | todo | |
| Context menu in Windows order | todo | |
| Home page (recent, favourites, banner) | todo | |
| Gallery page | todo | |
| Quick View, global search, tags, command palette | todo | |

## M4 File operations

| Feature | Status | Checked |
| --- | --- | --- |
| Copy/move with progress and conflict dialog | todo | |
| Undo | todo | |
| Trash: browse, restore, empty | wip | |
| Rename, new file/folder, batch rename | todo | |
| Open with, set default app | wip | |
| Properties with permissions and owner | wip | |
| Archives: zip, tar (.gz/.xz/.zst/.bz2), 7z; RAR extract only | review | |
| Thumbnails: images, RAW, video, PDF (Linux: freedesktop cache and thumbnailers) | review | yes (Linux) |

## M5 System integration

| Feature | Status | Checked |
| --- | --- | --- |
| USB drives: mount, unmount, eject | wip | |
| Network: SMB, SFTP, NFS | todo | |
| Clipboard with other apps (Wayland, X11, Windows) | review | Hyprland with Thunar and isolated X11, copy and cut. Linux clipboard cleanup only updates selections Vela still owns. Clipboard content is not stored when Vela exits. |
| Drag and drop with other apps (Wayland, X11, Windows) | review | Outgoing transfers currently offer copy only. Native pointer checks are pending. |
| Default file manager (xdg-mime, FileManager1 DBus; Windows) | wip | Linux ShowItems in a split pane. Windows repairs the current launcher at startup. |
| Windows shortcuts | todo | |
| LAN sharing | todo | |

## M6 Release

| Feature | Status | Checked |
| --- | --- | --- |
| AppImage, deb, rpm | todo | |
| Package the Linux desktop entry and FileManager1 D-Bus activation | todo | See [Linux desktop integration](../packaging/linux/README.md) |
| Flatpak manifest, Flathub submission | todo | |
| Nix flake package, nixpkgs PR | todo | |
| AUR package | todo | |
| Windows installer, winget | todo | |
| README with screenshots | todo | |
| All 17 languages complete | todo | |
| Release 1.0 on GitHub | todo | |
| Vela as default file manager on the owner's PC | todo | |

## Performance

| Feature | Status | Checked |
| --- | --- | --- |
| Main-window search maintenance and protected staging indexes | review | Startup and staging-lock regression tests |
| Global shortcuts initialize on first registration | review | Shortcut registration tests |
| Directory watcher waits for filesystem events or its next deadline | review | Watcher tests |
| Smaller index writer and glibc memory trimming after commits | review | Staged-index commit test |
| Load translations on demand | review | Runtime language switch and multilingual settings search tests |
| Optimized release profile and reusable isolated resource probes | review | See [benchmark scripts](../scripts/perf/) |
