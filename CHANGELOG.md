# Changelog

All notable changes to Vela are listed here. Each release gets a section with
the heading format `## [version] - date`.

## [1.0.0] - 2026-12-08

First stable release of Vela.

- The AppImage updates itself in place after a checksum check and restarts into
  the new version; the Windows setup is checked the same way. deb, rpm and Nix
  installs point to their package manager.
- The AppImage brings its own media plugins: video and audio previews play and
  no longer crash it.
- A window whose page process died reloads by itself instead of staying black,
  also while it waits in the tray.
- Photo thumbnails load about twice as fast and follow the photo's rotation; the
  first video thumbnail no longer freezes the window.
- Quick View zooms images; video and audio previews play on Linux.
- Share several folders on the local network at once, each with its own link.
- Folder order with three options and a default view for new folders.
- Flat context menu, drive letters first, Escape leaves settings, mouse Back and
  Forward on every page, tooltips after a short delay.
- Archive and USB drive fixes.

## [1.0.0-rc.1] - 2026-12-07

First release candidate of Vela, a file manager for Linux and Windows with a
Windows 11 Explorer layout and the Glyph look.

- Tabs, split panes, home page with quick access, gallery and several view modes.
- File operations with undo, conflicts, progress and cancel; trash and Recycle Bin.
- Archives: create, extract, and open zip, tar, 7z and RAR like folders; change
  zip, tar and 7z contents in place (RAR read-only).
- Type-to-filter on names, keyboard folder navigation with arrows, global search.
- Network shares, drives, properties, Quick View, Open with, terminal.
- Distinct file type icons and stepped dot loaders.
- Faster filter, sort and views in folders with 100k files.
- Linux packages are named `vela-file-manager`; the app is called Vela.

