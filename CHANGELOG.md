# Changelog

All notable changes to Vela are listed here. Each release gets a section with
the heading format `## [version] - date`.

## [1.0.0-rc.2] - 2026-12-08

Second release candidate. Fixes the crash of rc.1 and adds what came up in testing.

- The AppImage no longer crashes when it previews a video or audio file; it now
  brings its own media plugins.
- A window whose page process died reloads by itself instead of staying black,
  also while it waits in the tray.
- Photo thumbnails in icon views load about twice as fast and follow the photo's
  rotation.
- Video and audio previews play on Linux; Quick View zooms images.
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

Not tested on real hardware: the AppImage on an NVIDIA GPU and loader CPU use
with a GPU.
