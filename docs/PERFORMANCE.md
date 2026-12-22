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

## Large folders on Windows

Measured 2026-12-22 on Windows 11 with an SSD, 22 logical processors and
Defender on: `82f37282` against this version, both release builds without LTO.
Median of 10 runs each (frontend: 9), in turns, after a run that does not count. Times are
milliseconds. No run opened the app window: the backend ran in the Rust test
binary, the frontend in a headless browser with prepared backend answers. The
times of backend and frontend cannot be added up.

| Action | Before | After | Less |
| --- | ---: | ---: | ---: |
| Ctrl+A with 100,000 files: page blocked, frontend | 2,306 | 132 | 94 % |
| Ctrl+C with 100,000 files: page blocked, frontend | 1,311 | 120 | 91 % |
| Conflict dialog with 2,000 files shows, frontend | 8,342 | 106 | 99 % |
| Path check before pasting 3,000 files, in Node | 5,528 | 2.4 | over 99 % |
| Batch rename preview with 3,000 files, per key, in Node | 4,415 | 5.1 | over 99 % |
| Open a folder with 100,000 files: rows show, frontend | 403 | 246 | 39 % |
| First list of a folder with 10,000 files, backend | 116 | 36 | 69 % |
| First list of a folder with 100,000 files, backend | 2,642 | 259 | 90 % |
| Items column, 50 folders with 1,000 files each | 5,949 | 162 | 97 % |
| Icons of 50 folders in 3 sizes | 3,364 | 544 | 84 % |
| Conflict check, pasting a folder over an older copy | 4,073 | 560 | 86 % |
| Counting the files before a copy | 314 | 108 | 65 % |
| Copy a folder with many small files | 2,297 | 861 | 62 % |
| Compare small files by content | 1,019 | 610 | 40 % |
| Pack 600 text files into a ZIP | 4,931 | 940 | 81 % |
| Search a name in subfolders | 524 | 516 | none |

The first list of a large folder uses the sizes and times that Windows keeps in
the folder. Vela then checks them against the files and corrects the few that
differ, for example files that are being written; in a folder with 100,000 files
this takes about 4.6 s together with the list. When the list is sorted by size or date, a corrected row
moves to its place. There are no numbers for hard disks, network drives and slow
PCs.

What changed:

- A listing goes to the frontend as one table instead of one object per file.
- Large lists of files stay out of Vue's deep reactivity.
- Pasting and batch renaming look up parent folders in a table instead of
  comparing every pair of paths.
- The conflict check reads each folder once. The dialog only draws the rows in
  view when there are more than 100.
- Small files are copied, compared and packed on up to 8 threads. Copies to USB
  sticks and cards still write one file after the other.
- Folders with the same Windows icon share one picture.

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

On Windows, without a window: the backend cases run inside the Rust test binary,
the frontend in a headless browser with prepared backend answers.

```sh
node scripts/perf/windows/make-data.mjs <data-dir>
cd src-tauri && cargo test --release --lib --no-run   # once per version, keep both binaries
node scripts/perf/windows/compare.mjs --data <data-dir> --before <old.exe> --after <new.exe>
node scripts/perf/windows/many-files.mjs --before <old tree> --after <new tree>
node scripts/perf/windows/compare-ui.mjs --browser <chrome-headless-shell.exe> \
  --before-dist <dist> --before-list <json> --after-dist <dist> --after-list <json>
```

`compare.mjs` also compares a digest of the results, so a faster version that
returns something else is reported. A list for the frontend is the answer of the
`list-100k` case, written with `VELA_BENCH_RESPONSE=<json>`.
