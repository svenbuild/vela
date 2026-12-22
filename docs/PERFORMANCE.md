# Performance

Measured 2026-12-07 before the 1.0 release: main at `fe268851` against the
performance pass. Both were built the same way (release, opt-level 1, no LTO)
and run by [ui-probe.mjs](../scripts/perf/ui-probe.mjs) and
[baseline.sh](../scripts/perf/baseline.sh) in a private Xvfb with software
rendering. Times are milliseconds from the input until the last frame the
action changes. "Reaction" is the first changed frame. Runs vary by about
20 to 40 ms.

## Large folders

| Action | Before | After |
| --- | ---: | ---: |
| Filter 100k files, typing `file_00` | 2674 | 306 |
| Filter 100k files, typing `file_0` | 451 | 143 |
| Filter 100k files, first letter | 130 | 80 |
| Filter 10k files, typing `file_009` | 280 | 77 |
| Clear the filter, 100k files | 102 | 50 |
| Open a folder with 100k files | 946 | 689 |
| Sort 100k files by name | 104 | 75 |
| Sort 100k files back | 122 | 100 |
| View mode 1, 100k files | 120 | 72 |
| View mode 7, 100k files | 129 | 88 |
| Details view, 100k files | 94 | 63 |
| Scroll 10k and 100k files, median frame | 23 / 24 | 17 / 17 |
| Split right | 724 | 625 |
| Global search opens | 747 | 642 |

View modes 5 and 6 react in about 60 ms both before and after. They are done only
when the scrollbar has faded in, 230 to 290 ms later.

## Everyday actions

In a folder with 20 subfolders and 180 files.

| Action | Before | After | Reaction after |
| --- | ---: | ---: | ---: |
| Details pane opens | 431 | 199 | 13 |
| Details pane closes | 431 | 247 | 16 |
| Select with a click | 46 | 41 | 41 |
| Select with an arrow key | 22 | 18 | 18 |
| Select first and last (Home, End) | 71 / 58 | 58 / 57 | 58 / 57 |
| Context menu opens | 78 | 72 | 72 |
| Rename starts | 10 | 4 | 4 |
| Quick View opens | 24 | 15 | |
| Open a small folder | 234 | 204 | 49 |
| Open a normal folder | 244 | 233 | 51 |
| Back, forward, up | 102 / 108 / 98 | 100 / 89 / 100 | 31 / 36 / 31 |
| New tab | 190 | 180 | 124 |
| Switch tab | 148 | 137 | 137 |
| Close tab | 141 | 138 | 138 |
| Settings open, back | 84 / 208 | 110 / 196 | 46 / 196 |

The details pane slides in 150 ms instead of 400 ms; it reacts in under 20 ms.

## Resources

| | Before | After |
| --- | ---: | ---: |
| First paint, fresh and existing profile | 1.17 s / 1.14 s | 1.20 s / 1.09 s |
| Memory with a folder open (PSS, all 4 processes) | 405 MB | 405 MB |
| Idle CPU, wakeups per second | 0.20 %, 32.5 | 0.18 %, 32.6 |
| First index of 120,309 items | 0.9 s | 1.0 s |

From process start to the running page takes about 600 ms. That is the start
of GTK, WebKit and the graphics driver, before any Vela code runs.

## Memory on Windows

Private memory of all Vela and WebView2 processes, 2 panes with 45 tabs, 2560 x 1392 window,
Quick View and the file dialog loaded hidden.

| | Before | After |
| --- | ---: | ---: |
| Idle | 602 MB | 611 MB |
| After the Gallery (145 images) | 841 MB | 715 MB |
| Hidden in the tray | 771 MB | 597 MB |
| Scrolling `C:\Windows\System32`, average / p95 frame | 17.7 / 34.8 ms | 17.5 / 34.7 ms |

The JavaScript heap stays at 20 to 32 MB and does not grow when moving between
folders. The rest is Chromium: tiles, image caches and the GPU process. Each
loaded hidden window still costs about 60 MB for its renderer.

## Linux

Measured 2026-12-22 on NixOS (8 cores, ext4 on NVMe, warm file cache): main at `82f37282` against
the Linux performance pass, both release builds without LTO.

In the running app, from the switch to Large icons until every preview is there
([preview-folder.py](../scripts/perf/preview-folder.py), median of 12 folders per build):

| Folder | Before | After |
| --- | ---: | ---: |
| 12 PDFs whose fonts are not in the file | 5.40 s | 0.25 s |
| 6 Word files | 8.46 s | 3.88 s |
| The first PDF folder of a new installation | 5.44 s | 2.40 s |
| The first Word folder of a new installation | 8.49 s | 7.84 s |

Single actions ([linux-bench.py](../scripts/perf/linux-bench.py), 12 runs per build in
turn, milliseconds as median / p95):

| Action | Before | After | System calls before | After |
| --- | ---: | ---: | ---: | ---: |
| Preview of a PDF without its fonts | 747 / 768 | 24 / 26 | 20,905 | 3,956 |
| The same with a Poppler that fits the font cache of the system | 42 / 43 | 23 / 23 | 3,760 | 3,832 |
| Preview of a PDF with its fonts | 22 / 23 | 16 / 19 | 1,960 | 2,159 |
| Preview of a Word file | 1995 / 2085 | 860 / 912 | 59,301 | 33,169 |
| List of installed terminals | 455 / 458 | 9.6 / 12 | 8,244 | 3,192 |
| Item counts of 40 folders with 2,520 entries each | 130 / 141 | 23 / 28 | 101,849 | 1,407 |
| Item counts of 40 folders with 30 entries each | 1.9 / 5.1 | 0.8 / 2.8 | 1,531 | 706 |
| Delete a trashed folder with 20,000 files for good | 297 / 353 | 130 / 140 | 207,012 | 45,032 |
| Delete 1,000 trashed files for good | 116 / 120 | 79 / 94 | 94,316 | 49,526 |
| List a trash with 10,000 items | 81 / 83 | 26 / 38 | 81,207 | 62,116 |
| Change the permissions of 20,000 files | 153 / 160 | 82 / 85 | 206,707 | 104,488 |

- The large PDF gain needs a fontconfig that cannot use the font cache of the system. That is the
  case here: the system has fontconfig 2.17 and Poppler comes from a profile with 2.18. With a
  fitting cache a preview took 42 ms before. Of the Word gain, about 0.75 s are the fonts and
  0.4 s the LibreOffice profile.
- Vela asks for item counts only in the Tiles view, for the Items column and when sorting by it.
- The list of terminals loads in the background after the start.
- Not faster, because little or none of the time is Vela's own: copying 20,000 small files
  (0.39 s, `cp -r` 0.31 s), reading a folder of 100,000 files (0.16 s), pictures (12 photos of 12
  megapixels in 0.2 s), video frames, Open with (11 ms) and the start of the app (GTK, WebKit and
  the graphics driver).
- Opening a file waits about 150 ms for the `xdg-open` script where no desktop environment brings
  its own opener (Hyprland).

## What changed

- The file list filters, sorts and hides entries in separate steps, so typing in
  the filter no longer sorts again. Quick search keeps its parsed names.
- Layout reads (tab bar, address bar, scrollbars, list size) wait for the next
  frame instead of forcing an extra layout right after each change.
- Three small patches to reka-ui in [reka-patches.ts](../src/build/reka-patches.ts):
  the scroll thumb follows scroll events instead of a loop on every frame, the
  splitter keeps its listeners when nothing changed, and the auto scrollbar
  measures once per frame instead of after a 10 ms timer.
- Theme size tokens are read once per theme instead of on every new view.
- Startup asks for the platform values together and starts the launch request
  before the store setup.

## What stays above 80 ms and why

- **Tabs (about 125 to 140 ms).** Every tab switch builds the whole file view
  again: about 110 ms of script and layout before the list can show. Keeping
  inactive tabs alive would avoid it, but also keeps their shortcuts, folder
  watchers and listeners running. That is a larger change for after 1.0.
- **Opening folders (90 to 230 ms until done).** The first change shows in 31 to
  51 ms. The rest is reading the folder and the first layout of the new rows,
  about 25 ms per full layout in this setup.
- **Settings back (about 200 ms).** It also builds the file view again.
- **Animations.** The details pane slide (150 ms) and the menu fade-out are by
  design.

## Run it yourself

From `nix-shell`, with a free X display number:

```sh
PERF_DISPLAY=:389 scripts/perf/baseline.sh <release-binary> <work-dir>
PERF_DISPLAY=:389 scripts/perf/vela-perf.sh ui <binary> <profile-dir> <work-dir>/tree/home
```

`baseline.sh` creates the test folders and prints startup, memory and idle
values. `ui` runs the interaction probe and prints one JSON line per action;
`PERF_ONLY=filter,sort` limits it to actions whose names start that way.
`PERF_SHOT=<dir>` saves a screenshot with the details pane open.
