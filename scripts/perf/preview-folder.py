#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Times how long the app needs to show the previews of a folder, for two builds.

From nix-shell, with pdftoppm or soffice in PATH:
  PERF_DISPLAY=:398 scripts/perf/preview-folder.py <pdf|docx> <before> <after>

Starts the two app builds in turn through vela-perf.sh, each time with a new profile in a private
Xvfb. Every start opens five folders in the Large icons view. The time runs from the key press for
that view until all pictures are in the thumbnail cache. The first folder of a start is listed
apart, because the new build prepares its home folders during it.
"""

import json
import os
import statistics
import subprocess
import sys
import tempfile
import time
from importlib.util import module_from_spec, spec_from_file_location
from pathlib import Path

HERE = Path(__file__).resolve().parent
PERF = str(HERE / "vela-perf.sh")
STARTS = int(os.environ.get("PREVIEW_STARTS", "3"))
FOLDERS = 5
# Fits into the window without scrolling.
FILES = {"pdf": 12, "docx": 6}
TIMEOUT = 60


def load_bench():
    spec = spec_from_file_location("linux_bench", HERE / "linux-bench.py")
    module = module_from_spec(spec)
    sys.dont_write_bytecode = True
    spec.loader.exec_module(module)
    return module


def make_folders(home, kind):
    bench = load_bench()
    write = {"pdf": bench.pdf(bench.HELVETICA), "docx": bench.docx}[kind]
    folders = [home / f"folder-{number}" for number in range(FOLDERS)]
    for folder in folders:
        folder.mkdir(parents=True)
        for number in range(FILES[kind]):
            write(folder / f"file-{number:02}.{kind}", f"{folder.name} document {number}")
    return folders


def one_start(binary, kind, run):
    """Milliseconds for each folder."""
    profile = run / "profile"
    profile.mkdir()
    folders = make_folders(run / "home", kind)
    display = dict(os.environ, DISPLAY=os.environ["PERF_DISPLAY"])

    def press(key):
        subprocess.run(["xdotool", "key", key], env=display, check=True, capture_output=True)

    def pictures():
        return len(list(profile.glob("cache/thumbnails/*/*.png")))

    home = str(run / "home")
    start = [PERF, "start", str(binary), str(profile), home, str(folders[0])]
    subprocess.run(start, check=True, capture_output=True)
    times = []
    try:
        deadline = time.monotonic() + TIMEOUT
        while not (profile / "paint.txt").read_text().strip():
            assert time.monotonic() < deadline, "The window did not appear"
            time.sleep(0.05)
        time.sleep(3)
        press("Escape")  # The changelog of a new profile.
        for number, folder in enumerate(folders):
            if number:
                subprocess.run([PERF, "open", str(profile), str(folder)], check=True)
            time.sleep(2)
            assert pictures() == number * FILES[kind], "Previews before the view was changed"
            began = time.monotonic()
            press("ctrl+shift+2")
            while pictures() < (number + 1) * FILES[kind]:
                assert time.monotonic() - began < TIMEOUT, "Not all previews appeared"
                time.sleep(0.005)
            times.append(round((time.monotonic() - began) * 1000))
    finally:
        subprocess.run([PERF, "stop", str(profile)], check=False)
        # The session bus can have started GVfs and the document portal, which leave a mount.
        for mount in ("gvfs", "doc"):
            unmount = ["fusermount3", "-uz", str(profile / "run" / mount)]
            subprocess.run(unmount, check=False, capture_output=True)
    return times


def main(kind, before, after):
    binaries = {"before": Path(before).resolve(), "after": Path(after).resolve()}
    times = {side: [] for side in binaries}
    for number in range(STARTS):
        for side in list(binaries)[:: 1 if number % 2 == 0 else -1]:
            with tempfile.TemporaryDirectory(prefix="vela-previews-") as folder:
                times[side].append(one_start(binaries[side], kind, Path(folder)))
            print(side, times[side][-1], file=sys.stderr, flush=True)
    for side, starts in times.items():
        later = [value for start in starts for value in start[1:]]
        print(
            json.dumps(
                {
                    "build": side,
                    "files_per_folder": FILES[kind],
                    "first_folder_ms": statistics.median(start[0] for start in starts),
                    "later_folders_ms": statistics.median(later),
                    "later_folders_max_ms": max(later),
                    "later_folders": len(later),
                }
            )
        )


if __name__ == "__main__":
    if len(sys.argv) != 4 or sys.argv[1] not in FILES:
        sys.exit(__doc__)
    main(*sys.argv[1:])
