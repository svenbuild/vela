# Changelog

All notable changes to Vela are listed here. Each release gets a section with
the heading format `## [version] - date`.

## [Unreleased]

- Favorites and tags of files on a network share or drive are no longer deleted
  when Vela starts before it is connected. The history and the frequent list
  keep them too for shares that the Linux desktop connects and for Windows
  drives and network paths.
- A favorite on the home page whose file cannot be found can be removed with a
  right-click.
- The Frequent list of the dashboard takes new files and folders again once it
  holds 100. The one not opened for the longest time makes room.
- Moving to another drive is safer when somebody else works in the same folders:
  a move that fails or is cancelled removes only what it copied itself, and a
  file is deleted at its old place only when its copy is still the one that was
  made. Before, files that somebody added or edited meanwhile could be lost.
- Moving to another drive is safer. The files get their names there once they are
  complete, and the originals go only when the drive has written the copies and
  the copies are still as they were made. A move that fails or is cancelled
  removes only what it copied itself. Before, files that somebody added or edited
  meanwhile could be lost, and so could all files when a USB stick was pulled out
  right after the move. A large move now ends when the drive is really done.
- Replacing a file: if the old file is edited while the new one is copied, it is
  kept.
- Moving files out of an archive: the archive is only changed when the unpacked
  files are on the drive and nobody changed or removed them meanwhile.
- SMB shares of the Linux desktop: when saving a new text file fails, a file that
  somebody else made with this name meanwhile is kept.
- A tab whose folder is on a network share or drive that is not connected keeps
  its folder instead of changing to the default folder. It says that the folder
  cannot be opened and has a Refresh button for when the share is back.

## [1.2.3] - 2026-12-25

- The details pane shows the new number of items when another program adds or
  removes files in the open folder and nothing is selected.
- LAN share: a browser that already has a photo no longer downloads it again when
  the page is reloaded or the photo is opened again. Photos of shares without a
  password can stay in the visitor's browser cache for that; with a password
  nothing is kept, as before.
- LAN share: the photo overview loads small previews of JPEG and PNG pictures
  instead of the full photos, so it shows much sooner. Opening a photo still
  loads the original.
- Linux: LibreOffice draws an Office file once for all preview sizes. The
  details pane and Quick View show the page at once when the file list has
  already made its preview, and Vela needs far less computing time.
- Quick View uses the thumbnails of the file list for its picture strip instead
  of reading every photo of the folder again. In network folders the photo and
  the strip show much sooner.
- When the thumbnail cache of Vela is full, only its oldest pictures are removed
  instead of all. Photos in network folders and, on Windows, all previews stay
  quick then.
- Opening several files one after another from a .tar.gz, .tar.xz or similar
  archive reads the archive once per file instead of twice.
- Linux: large folders on an SMB share that the desktop connected open much
  sooner. Vela gets the details of the files together with their names instead of
  asking the server for every file.
- Linux: pasting many files into an SMB share starts sooner, for 300 files about
  a second.
- Linux: moving a folder from an SMB share no longer deletes a file that another
  computer changed right after it was copied. Vela now asks the server before it
  deletes the original, keeps a changed file and says so. A file that was still
  empty or growing a moment before is copied completely, and a copy with fewer
  bytes than the original stops the move. For folders connected through SSHFS the
  loss is much rarer now, but still possible while something else is written to
  the same connection. Other drives with their own cache, such as rclone, can
  still answer with old details.
- Linux: saving a text and replacing files after a folder comparison also ask the
  server whether a file was changed.
- An undo does not move a copy to the trash when Vela could not read it.

## [1.2.2] - 2026-12-25

- Switching, opening and closing tabs takes about 40 % less time.
- Files that another program creates or changes in the open folder show after
  about 0.1 seconds instead of 0.8, also while a download or another program
  keeps writing. While you edit a name, the list waits.
- While Vela is closed to the tray and a program keeps changing the open folder,
  Vela reads it only about every 10 seconds instead of up to twice a second. The
  list is brought up to date as soon as you open Vela again.
- Linux: copying and moving files to a network folder takes a fraction of the
  time, copying from it about half. A cancel on a slow connection works within
  about a second.
- Linux: packing to a network folder, extracting a ZIP from one and browsing a
  ZIP there take a fraction of the time. The check for conflicts before pasting
  a folder over an older copy there is faster too.
- Linux: in network folders (SMB), saving a text file, changing an archive and
  extracting archives made on Linux or a Mac no longer fail with "Operation not
  supported". Vela reads the new file back from the share before it replaces the
  old one. If the connection breaks, the original stays or the message says
  where it is.
- Linux: an archive with names that differ only in upper and lower case, such as
  A.txt and a.txt, unpacks both files into a network folder (SMB).
- When saving a text file fails, Quick View shows the reason.
- The search in subfolders starts 0.15 seconds after the last key instead of 0.3.
- Linux AppImage: the first video or audio preview after a start no longer
  freezes the window for seconds each time. The very first one after an install
  or an update still can.
- The file list shows sooner after the start.
- Quick View opens about a second sooner when you press Space right after the
  start. Vela no longer makes its window twice then.
- Thumbnails fade in as quickly as everything else and follow the animation
  speed setting.
- Thumbnails of photos need about 30 % less computing time, and folders with
  photos no longer make the first thumbnails twice.
- Folders show about 0.1 seconds sooner when you open them or go back.
- Opening or refreshing a folder with many subfolders needs far less computing
  time: Vela loads only the icons it shows.
- With the details pane closed, the arrow keys move through a list about twice as
  fast.
- The statistics on the Dashboard, the banner settings and further texts are now
  translated in all languages.
- Home and Settings are fully visible after about 0.2 seconds instead of 0.9 to
  1. Their cards, and those of the Dashboard, still fade in one after another,
  but without the long waits, and follow the animation speed setting.
- Batch renaming, adding to favorites and deleting thousands of items no longer
  stops the window, and folders open faster when many files have tags.
- LAN share: when files cannot be uploaded, the page names them instead of
  showing only the number of finished files.
- Russian and Slovenian: comparing folders no longer fails, 21 files no longer
  show as 1 file, and counts of 2 to 4 use the right word form. In several languages the dashboard shows "1 day ago"
  instead of "1 days ago".
- ZIP files can be unpacked with the encoding IBM437, which always failed before.
- After unpacking an archive, folder sizes are measured again. They could stay
  too small.
- The bar of a nearly full drive is red again.
- The scrollbar of the details pane no longer covers the values and the button that
  measures a folder again.
- Adding a background image that cannot be copied or loaded shows an error.
- Images with a wrong .gif extension get a thumbnail, and empty files can be
  dropped from a link.
- Address bar: the row picked right after going up a folder stays picked.
- Renaming: a rename that takes long no longer closes the name field of the next
  one.
- LAN share: going back in the media view after opening a folder with fewer files
  no longer leaves the view empty.
- The settings that pause the banner and background videos when Vela is not used
  for a minute work now. They only paused them in a minimized window.
- Windows: the file picker shows hidden files when the app asks for them.
- Popovers open without a blur, as intended.
- Windows: a command of another program in the context menu that fails shows its
  error, and dropped attachments named like a device (NUL, CON.txt) get a usable
  name.

## [1.2.1] - 2026-12-22

- Much faster with large folders. Selecting or copying everything in a folder
  with 100,000 files no longer stops the window for seconds. On Windows such a
  folder lists many times faster, the Items column no longer opens every file to
  count it, and folder icons show sooner.
- Pasting, moving and batch renaming thousands of files no longer stops the
  window. The check for conflicts and its dialog show quickly.
- Copying folders with many small files, comparing them by content and packing
  many files into a ZIP use several CPU cores.
- Packing or unpacking an archive with thousands of small files no longer floods
  the window with progress messages, which could stop it for a minute.
- Tagging many files saves once instead of once per file.
- Windows: an icon that several rows ask for right after the start is no longer
  missing.
- Windows: files and folders with a path of more than about 250 characters can be
  copied, moved and renamed.
- Windows: after copying very many files, Vela no longer blocks the clipboard for
  minutes, and pasting right after copying no longer fails now and then.
- Linux: Office previews show sooner, because Vela keeps a ready LibreOffice
  profile. Where the font cache of the system does not fit Poppler or
  LibreOffice (for example on NixOS with programs from another channel), PDF
  and Office previews also no longer read all fonts again for every file.
- Linux: emptying a large trash, listing it, changing the permissions of a
  whole folder and counting the items of large folders are faster.

## [1.2.0] - 2026-12-21

- Linux: other internal disks show under This PC and on the Home page, also
  when they are mounted outside /media and /mnt (for example /data from fstab,
  with their label) and when they are not mounted yet (a click mounts them).
  Boot and recovery partitions stay hidden.
- Linux: a Fylvo Desktop drive (~/Fylvo) shows in the navigation pane right
  after Gallery, with its logo and the server's free space, and on the Home
  page. Its context menu has Always keep on this device, Free up space, View
  online and Copy share link. Vela loads no thumbnails and no folder sizes
  there by itself, so browsing downloads no files; Get size still works.
- Linux: more previews in the icon and tile views, as on Windows. Without an
  installed thumbnailer Vela draws page 1 of PDFs (Poppler), a frame of videos
  (ffmpegthumbnailer) and page 1 of Word, Excel, PowerPoint and OpenDocument
  files without a stored picture (LibreOffice, when installed; setting "Office
  previews" in General > File view). The Nix package brings Poppler,
  ffmpegthumbnailer and the GStreamer codecs for H.264 videos, and builds
  again (a test needed the CA certificates).
- Linux: system folder icons load again (Settings > Appearance > Icon theme >
  Directories: System), without an error in the log for every icon.
- New > New directory and New file in the command bar keep the name field
  open for typing, as the keyboard shortcuts do.
- The command palette also finds commands by other words (refresh, new folder,
  trash, preview pane, ...) and opens the Trash.
- An Undo notice disappears once the operation was undone another way (Ctrl+Z).
- The folder list of an address bar arrow hides hidden folders where the folder
  view hides them.
- The right-click menu on empty space shows Paste as a named item.
- Dashboard cards keep their names readable in a small window.
- Linux: shortcuts with the logo key read Super, and the text about further
  windows names the app menu and launchers instead of the Start menu.
- CSV and TSV files open in Quick View as editable text.
- Fastest copy in the stats shows a dash until a copy was measured; the LAN
  share popover says "Nothing is shared" instead of "File access not granted".
- Icon buttons (back, forward, up, home, refresh, new tab, close tab, split
  view, details pane, edit address) have names for screen readers.
- The Quick access editor no longer marks a valid path as missing when an older
  check answers late, and the details pane opens without a layout warning.

## [1.1.6] - 2026-12-18

- Submenus of the context menu (Extract, Open with, 7-Zip and others) no longer
  flicker while hovered and stay open on the way to them. Another item of the
  menu, Escape, the left arrow and a click outside still close them.

## [1.1.5] - 2026-12-17

- Settings > Appearance > Icon theme > Files has a third choice on Windows:
  "Mixed (Vela and apps)". Files Vela has no icon for, like the project files of
  an IDE, show the icon their app registered. Programs and shortcuts show their
  own icon. All other files keep Vela's icons.

## [1.1.4] - 2026-12-17

- Click the name of the selected file or folder once to rename it, like in the
  Explorer. A double click still opens it.
- "Open in new window" in the context menu of folders, also with "Open a new
  window on every start" turned off.
- LAN shares started in a further window stop when that window closes. Before,
  they went on without a window that showed them.
- The context menu inside archives no longer waits for Windows app entries,
  which do not exist there.
- The German texts address you with "du" everywhere and are spelled the same way.

## [1.1.3] - 2026-12-15

- Settings > Appearance > Text: each font in the font lists is shown in itself.
- Settings > General > Startup behavior > "Open a new window on every start"
  (off by default). Starting Vela again (Start menu, Win+E, a folder from
  another app, middle click on the taskbar icon) then opens a further window.
  Further windows share settings, favorites, tags and history with the main
  window, open Quick View and Print through it and do not keep their tabs.
- German: common English terms stay English, like in Windows: "Downloads",
  "Tabs", "Update", "Symlink", "Tag", "Log". Keyboard shortcuts are called
  "Tastenkürzel" everywhere.

## [1.1.1] - 2026-12-14

- On Linux, Vela can be the Open and Save dialog of other apps through
  xdg-desktop-portal (Settings > Experimental). "System dialog" hands a
  dialog back to the previous one; turning the setting off restores it.
- The home banner keeps the aspect ratio of its picture when the window size
  or zoom changes. The gear menu > Customize banner sets the picture side
  (right, left, full or off), the banner height and width, fill or whole
  picture, a soft fade edge, the max. picture width and the clock.
- SOLIDWORKS files show their context menu entries again, with submenus. The
  SOLIDWORKS shell extension is loaded in a short helper process instead of
  Vela: if it hangs, only the helper stops, and after 10 s the menu shows
  Vela's own entries.
- The German translation says "Ordner" instead of "Verzeichnis".

## [1.1.0] - 2026-12-14

- Compare two folders in More > Compare folders. Inspect changed text side by
  side, include subfolders or compare file contents, then copy selected items
  in either direction. Vela never deletes files to synchronise folders.
- Save tabs and pane layouts as projects and restore the previous view.
- More > Paste and verify reads back copied files and checks their contents.
  The existing conflict dialogs explain when undo is unavailable.
- Quick View preserves text encoding and line endings, checks for external
  changes before replacing a file and offers to save a separate copy.
- Windows setup and portable builds can install the next update in one click.
  Vela waits for running file jobs and unsaved Quick View edits before restarting.
- Settings > General > Search can remember and select the last search across
  tabs and panes until Vela exits. This is off by default.
- On Windows, open the target of a local file shortcut directly in Vela.
  Cancelling a launch stops retries. LAN sharing tests stay on loopback.
- Unsupported thumbnails fall back to file icons without diagnostic errors.
  The yearly recap opens only from the Stats tab.

## [1.0.10] - 2026-12-11

- Many more file types get their own icon: about 80 hand-drawn icons for
  over 750 extensions, for example C, C/C++ headers, assembly, S19 and HEX
  firmware, IAR and LabWindows/CVI projects, linker scripts, SOLIDWORKS parts,
  assemblies and drawings, STEP files, PCB and CAN files, Python, Rust,
  TypeScript, Vue, Office, email and calendar files. Files like Makefile,
  Dockerfile and .gitignore are recognised by name. From Medium icons up the
  icon shows its symbol with the extension below it.
- File type icons use a wider, more vivid palette: 40 colours, each shared by
  at most two types, so related files in one folder (C, header and C++; Word,
  Excel, PowerPoint and PDF; SOLIDWORKS parts, assemblies and drawings) get
  different colours. Custom colour tokens are now `--vela-hue-<colour>`
  (for example `--vela-hue-azure`) instead of `--vela-type-<group>`.

## [1.0.9] - 2026-12-11

- SOLIDWORKS files no longer hang Vela on Windows. Their shell extension can
  stop the whole program (also in other file managers), so Vela no longer
  loads it: these files open through the Explorer, their context menu shows
  Vela's own entries, and their previews come from Vela's own reader.
- Files open with the path the Explorer would use (for example `I:\...`
  instead of `\\server\share\...`). SOLIDWORKS refused files opened by their
  network path.
- Vela writes a log to the `logs` folder of its data (next to `vela.exe` in
  the portable version). It records slow and hanging actions, errors and
  crashes, so problems on other PCs can be found. It keeps at most 10 files of
  a few MB and sends nothing anywhere. Settings > General > Performance >
  Diagnostics log turns it off.
- The context menu of a selection on a network path (`\\server\share`) is
  loaded when you open it, not in advance.

## [1.0.8] - 2026-12-11

- On Windows, opening a file and running a command from its context menu no
  longer freeze Vela when a program or shell extension (for example the one of
  SolidWorks for drawings on a network drive) takes long or hangs. This work now
  runs outside the window's main thread.

## [1.0.7] - 2026-12-11

- Ctrl+Shift+C copies the paths of the selected files and folders, like the
  Explorer's Copy as path. Without a selection it still copies the path of the
  current folder.

## [1.0.6] - 2026-12-11

- Every file can get a thumbnail in the grid and in the details pane. Word,
  Excel, PowerPoint, Visio and OpenDocument files show the picture they store;
  on Windows all other files use the thumbnail handlers installed in Windows,
  the same pictures the Explorer shows. CAD files now also show their picture
  in the details pane.
- On Windows, Word, Excel and PowerPoint files that store no preview picture
  show page 1 or slide 1, drawn by the installed Microsoft Office. Office
  starts in the background when a folder has such files and draws each file
  once for all preview sizes, two Word files at a time. Office files you have
  open and your Office settings are never touched.
  A file Office fails on is skipped and leaves no question in Office.
  Settings > General > File view turns Office previews off.
- With two panes open, changing the folder in one pane no longer reloads the
  thumbnails in the other pane.
- The details pane shows a file's preview at once when you move between files:
  the thumbnail already loaded in the grid appears right away, without fading
  in, until the sharp preview is ready.
- Quick View opens every file, and Left/Right go through all files of the
  folder. Files with an unknown extension (for example `.TUI`) open as text
  (read-only) when they contain plain text; the details pane and Print show
  them as text too. Vela reads only the first 8 KB of the shown file to decide.
- Other files (CAD, Office and anything with a system thumbnail) show their
  thumbnail in Quick View, up to 1024 px, and a small one in the strip below.
- HTML files show the rendered page next to their source in Quick View, like
  Markdown. Scripts never run and links do nothing; only images from the
  file's folder load, linked style sheets do not.
- The Dashboard has a Stats tab: a streak and a 26-week activity heatmap,
  totals, file types, top folders, tags, badges and a yearly Wrapped recap.
  Everything stays on this computer; Settings > Stats turns it off or resets
  it.
- Navigation no longer hangs on unresponsive network shares.
- The status bar text stays inside the bar in narrow panes; the typeahead hint
  gives way last.

## [1.0.5] - 2026-12-10

- CAD files get thumbnails on Linux and Windows, without any CAD program
  installed. SolidWorks parts, assemblies and drawings, DWG and 3MF show the
  picture stored in the file; STEP, IGES and DXF are drawn as white edges, STL,
  OBJ and 3MF meshes as grey shaded surfaces.
- The address bar editor is only as tall as its list. The path field stays in
  place; long lists still scroll at the old size.
- Faster CI: tests and builds run in parallel, pull requests skip the AppImage.

## [1.0.4] - 2026-12-10

- New search flow. Typing in the file list jumps to the next name that contains
  the typed text; the hint shows in the status line.
- Ctrl+F opens a filter bar above the file list. It filters the current folder
  and keeps the column prefixes (`size:`, `modified:` and others).
- "Include subfolders" in the filter bar searches the folder and everything
  below it, live on disk, with the folder of each result under its name.
- "This PC" in the filter bar (Ctrl+Shift+F) searches the whole system drive.
  It replaces the global search panel and its index, which is deleted on start.
- Folders opened from Home, Gallery or the navigation pane open in the current
  tab; a middle click opens a new tab.
- The navigation pane can be resized (160 to 400 px). Resize handles show a
  line on hover, and a double click resets the size.
- AppImage updates restart into the new version also when the update was saved
  to Downloads, and the update notice title no longer gets cut off.

## [1.0.3] - 2026-12-09

- Alt+C copies and Alt+X moves the selected items to the other pane. With more
  than two panes they go to the pane that had the focus before.
- Opening the address bar (Ctrl+L, Alt+D, F4 or a click) selects the whole
  path, so typing replaces it.
- Every release now also has a Windows portable zip. Unpack it and run
  `vela.exe`; settings stay in `vela-data` next to it.

## [1.0.2] - 2026-12-08

- LAN share links use the address of the network card with the default route.
  Before, a VirtualBox or other virtual adapter could end up in the link.
- The IP link is the main link and QR code. Announcing the `.local` name (mDNS)
  is now a switch in Settings, off by default.
- "Check for updates now" asks again after 1 minute instead of 10, and no
  longer gets stuck on an old result.
- In split view, the files of panes without focus are dimmed.

## [1.0.1] - 2026-12-08

- LAN shares get random 8-character links instead of the file name. Each share
  has its own options: uploads in FTP mode (off by default), HTTPS only, stop
  after 1, 8 or 24 hours, and an optional password.
- New LAN share mode "Web": shows HTML pages with their CSS in the browser,
  without JavaScript.
- A middle click on the free space of the tab strip opens a new tab; many tabs
  shrink evenly down to 96 px.
- Faster delete; file operations no longer block the window.
- Windows app commands in the context menu appear as an icon strip, and the
  shell menu is cached per file type.
- Less memory use on Windows, mainly after the Gallery and while Vela waits in
  the tray.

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

