#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Compares the Linux code paths of two builds on the same generated data. For NixOS.

From nix-shell, with strace in PATH, and pdftoppm and soffice for the previews:
  scripts/perf/linux-bench.py build <commit> <binary>
  scripts/perf/linux-bench.py run <before> <after> [benchmark ...]

`build` makes the release test binary, without LTO, of a commit that has src/linux_bench.rs: the
first of them has no other change to Vela. `run` starts the two binaries in turn, one process per
sample, inside bubblewrap: it sees the generated data, the nix store and the system profile, but no
home folder, no real trash and no D-Bus. Only the previews run outside, with a home folder of their
own, because Vela starts its own bubblewrap for them. It fails when the two builds return different
results. All samples have a warm file cache.
The system calls are those of the measured action, from one extra run of each build under strace.
"""

import json
import math
import os
import random
import re
import shutil
import statistics
import subprocess
import sys
import tempfile
import time
import zipfile
from collections import Counter
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
RUNS = int(os.environ.get("BENCH_RUNS", "12"))
SYSTEM = Path("/run/current-system/sw")


def write(path, text=""):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text)


def folders_with_files(files, subfolders):
    """The folders of one screen: 40 of them."""

    def make(data):
        rng = random.Random(1)
        for folder in range(40):
            for number in range(files):
                hidden = "." if rng.random() < 0.02 else ""
                last = "desktop" if number < files / 100 else "log"
                suffix = rng.choice(["txt", "jpg", "rs", "md", "pdf", last])
                write(data / f"folder-{folder:02}" / f"{hidden}file-{number:05}.{suffix}")
            for number in range(subfolders):
                (data / f"folder-{folder:02}" / f"sub-{number:02}").mkdir()
        return "/bench/data"

    return make


def big_folder(data):
    rng = random.Random(2)
    for number in range(100_000):
        suffix = rng.choice(["txt", "jpg", "rs"])
        write(data / f"file-{rng.randrange(10**9):09}-{number:06}.{suffix}")
    return "/bench/data"


def open_with(data):
    """150 installed apps, 12 of them for text files, each with an icon in the theme."""
    share = data.parent / "share"
    ids = []
    for number in range(150):
        text = number % 13 == 0
        ids.append((f"app-{number:03}.desktop", text))
        mime = "text/plain;text/markdown;" if text else "image/png;"
        write(
            share / "applications" / f"app-{number:03}.desktop",
            f"[Desktop Entry]\nType=Application\nName=App {number}\nExec=sh %U\n"
            f"Icon=app-{number:03}\nMimeType={mime}\n",
        )
        write(share / "icons/hicolor/scalable/apps" / f"app-{number:03}.svg", "<svg/>" * 300)
    text_ids = "".join(f"{name};" for name, text in ids if text)
    image_ids = "".join(f"{name};" for name, text in ids if not text)
    write(
        share / "applications/mimeinfo.cache",
        f"[MIME Cache]\ntext/plain={text_ids}\ntext/markdown={text_ids}\nimage/png={image_ids}\n",
    )
    write(
        data.parent / "home/.config/mimeapps.list",
        "[Default Applications]\ntext/markdown=app-013.desktop\n",
    )
    write(data / "notes.md", "# Notes\n")
    write(data / "main.rs", "fn main() {}\n")
    return "/bench/data/notes.md"


def open_without_default(data):
    open_with(data)
    return "/bench/data/main.rs"


def trash_of(data):
    return data.parent / "home/.local/share/Trash"


def trash_item(trash, name):
    write(
        trash / "info" / f"{name}.trashinfo",
        f"[Trash Info]\nPath=/bench/data/{name}\nDeletionDate=2026-01-02T03:04:05\n",
    )


def trashed_tree(data):
    """One trashed project folder with 20,000 files in 400 folders."""
    trash = trash_of(data)
    trash_item(trash, "project")
    write_project(trash / "files/project")
    return "/bench/data"


def write_project(folder):
    for number in range(20_000):
        write(folder / f"pack-{number // 500:02}/part-{number // 50:03}/{number}.js", "x")


def project_tree(data):
    write_project(data / "project")
    return "/bench/data/project"


def trashed_files(count):
    def make(data):
        trash = trash_of(data)
        for number in range(count):
            trash_item(trash, f"note-{number:05}.txt")
            write(trash / f"files/note-{number:05}.txt", "x")
        return "/bench/data"

    return make


def files_to_delete(data):
    for number in range(1000):
        write(data / f"note-{number:05}.txt", "x")
    return "/bench/data"


HELVETICA = [b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>"]
# A font of one glyph, a box, that is part of the file.
EMBEDDED = [
    b"<< /Type /Font /Subtype /Type3 /FontBBox [0 0 1000 1000] /FontMatrix [0.001 0 0 0.001 0 0]"
    b" /CharProcs << /box 6 0 R >> /FirstChar 32 /LastChar 122 /Widths [%s]"
    b" /Encoding << /Type /Encoding /Differences [32 %s] >> >>" % (b"600 " * 91, b"/box " * 91),
    b"<< /Length 37 >>\nstream\n600 0 0 0 500 700 d1 0 0 500 700 re f\nendstream",
]


def pdf(font):
    def make(path, text):
        lines = f"BT /F 24 Tf 40 780 Td ({text}) Tj ET".encode()
        objects = [
            b"<< /Type /Catalog /Pages 2 0 R >>",
            b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
            b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Contents 4 0 R"
            b" /Resources << /Font << /F 5 0 R >> >> >>",
            b"<< /Length %d >>\nstream\n%s\nendstream" % (len(lines), lines),
            *font,
        ]
        content = b"%PDF-1.4\n"
        table = b"xref\n0 %d\n0000000000 65535 f \n" % (len(objects) + 1)
        for number, item in enumerate(objects, 1):
            table += b"%010d 00000 n \n" % len(content)
            content += b"%d 0 obj\n%s\nendobj\n" % (number, item)
        end = b"trailer\n<< /Size %d /Root 1 0 R >>\nstartxref\n%d\n%%%%EOF\n"
        path.write_bytes(content + table + end % (len(objects) + 1, len(content)))

    return make


def docx(path, text):
    main = "application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"
    schemas = "http://schemas.openxmlformats.org"
    paragraphs = f"<w:p><w:r><w:t>{text}</w:t></w:r></w:p>" * 30
    parts = {
        "[Content_Types].xml": f'<Types xmlns="{schemas}/package/2006/content-types">'
        '<Default Extension="rels" ContentType='
        '"application/vnd.openxmlformats-package.relationships+xml"/>'
        f'<Override PartName="/word/document.xml" ContentType="{main}"/></Types>',
        "_rels/.rels": f'<Relationships xmlns="{schemas}/package/2006/relationships">'
        f'<Relationship Id="r1" Type="{schemas}/officeDocument/2006/relationships/officeDocument"'
        ' Target="word/document.xml"/></Relationships>',
        "word/document.xml": f'<w:document xmlns:w="{schemas}/wordprocessingml/2006/main">'
        f"<w:body>{paragraphs}</w:body></w:document>",
    }
    with zipfile.ZipFile(path, "w") as archive:
        for name, content in parts.items():
            archive.writestr(name, content)


def documents(make, suffix):
    def make_both(data):
        for name in ("first", "second"):
            path = data / f"{name}.{suffix}"
            make(path, f"The {name} document of 2026")
            os.utime(path, (1_700_000_000, 1_700_000_000))
        return str(data)

    return make_both


# Name: what the binary runs, how its data is made, and whether a run uses the data up.
BENCHMARKS = {
    "item-counts": ("item-counts", folders_with_files(2500, 20), False),
    "item-counts-small": ("item-counts", folders_with_files(25, 5), False),
    "read-dir-100k": ("read-dir", big_folder, False),
    "open-with": ("open-with", open_with, False),
    "open-with-no-default": ("open-with", open_without_default, False),
    "file-type": ("file-type", open_with, False),
    "terminals": ("terminals", open_with, False),
    # Helvetica is not in the file, as in many invoices and forms, or every font is.
    "pdf-preview": ("preview", documents(pdf(HELVETICA), "pdf"), False),
    "pdf-preview-system": ("preview", documents(pdf(HELVETICA), "pdf"), False),
    "pdf-embedded-preview": ("preview", documents(pdf(EMBEDDED), "pdf"), False),
    "pdf-first-preview": ("first-preview", documents(pdf(HELVETICA), "pdf"), True),
    "office-preview": ("preview", documents(docx, "docx"), False),
    "office-first-preview": ("first-preview", documents(docx, "docx"), True),
    "copy-tree": ("copy-tree", project_tree, True),
    "chmod-tree": ("chmod-tree", project_tree, True),
    "trash-list-10k": ("trash-list", trashed_files(10_000), False),
    "trash-purge-tree": ("trash-purge", trashed_tree, True),
    "trash-purge-1k": ("trash-purge", trashed_files(1000), True),
    "trash-delete-1k": ("trash-delete", files_to_delete, True),
}


SYSTEM_POPPLER = SYSTEM / "bin/pdftoppm"


def program_folders():
    """Where the programs for previews are, as the user's session finds them."""
    programs = map(shutil.which, ("bwrap", "pdftoppm", "soffice"))
    return [str(Path(program).resolve().parent) for program in programs if program]


def sandbox(work, binary, name, folder):
    command = ["bwrap", "--unshare-all", "--die-with-parent", "--clearenv"]
    command += ["--proc", "/proc", "--dev", "/dev", "--tmpfs", "/tmp"]
    for path in ("/nix", "/etc", str(SYSTEM.parent)):
        command += ["--ro-bind", path, path]
    # As many mounts as a usual desktop has: 8 temporary ones and 12 other virtual ones.
    for number in range(20):
        command += ["--tmpfs" if number < 8 else "--mqueue", f"/run/mount-{number:02}"]
    command += ["--ro-bind", str(binary), "/run/bench-binary", "--bind", str(work), "/bench"]
    for variable, value in environment(Path("/bench"), name, folder).items():
        command += ["--setenv", variable, value]
    return command + ["/run/bench-binary"]


def environment(work, name, folder):
    # The Poppler of the system profile fits the font cache of the system. One from elsewhere, such
    # as the user's profile, can have a newer fontconfig that cannot use that cache.
    folders = [*program_folders(), f"{SYSTEM}/bin"]
    if name == "pdf-preview-system":
        folders.reverse()
    return {
        "HOME": str(work / "home"),
        "PATH": ":".join(folders),
        "LC_ALL": "C.UTF-8",
        "TZDIR": "/etc/zoneinfo",
        "XDG_DATA_DIRS": f"{work}/share:{SYSTEM}/share",
        "LD_LIBRARY_PATH": os.environ.get("LD_LIBRARY_PATH", ""),
        "VELA_BENCH": BENCHMARKS[name][0],
        "VELA_BENCH_DATA": folder,
    }


TEST = ["--exact", "linux_bench::run", "--ignored", "--nocapture"]


def check_preview_programs():
    """Without the sandbox both builds would share one font cache in the home folder."""
    for program in ("pdftoppm", "soffice"):
        if not shutil.which(program):
            sys.exit(f"{program} is not in PATH")
        print(f"{program}: {Path(shutil.which(program)).resolve()}", file=sys.stderr)
    sandboxed = ["bwrap", "--unshare-all", "--ro-bind", "/", "/", "--proc", "/proc"]
    subprocess.run([*sandboxed, "true"], check=True)


def make_data(work, make):
    # Programs of the run before may still be ending.
    for _ in range(100):
        shutil.rmtree(work, ignore_errors=True)
        if not work.exists():
            break
        time.sleep(0.05)
    (work / "home").mkdir(parents=True)
    (work / "data").mkdir()
    return make(work / "data")


def count_calls(trace):
    """System calls by name between the two marks of `sample` in linux_bench.rs."""
    calls = Counter()
    counting = False
    for line in trace.read_text(errors="replace").splitlines():
        if "/vela-bench-end" in line:
            break
        call = re.match(r"\d+ +(\w+)\(", line)
        if counting and call:
            calls[call[1]] += 1
        counting = counting or "/vela-bench-start" in line
    return calls


def run_once(name, binary, work, strace=False):
    benchmark, make, used_up = BENCHMARKS[name]
    marker = work / "folder.txt"
    if used_up or not marker.exists():
        folder = make_data(work, make)
        marker.write_text(folder)
    folder = marker.read_text()
    trace = work / "strace.txt"
    if "preview" in benchmark:
        command = [str(binary), *TEST]
        variables = environment(work, name, folder)
        inside = trace
    else:
        command = sandbox(work, binary, name, folder) + TEST
        variables = None
        inside = Path("/bench") / trace.name
    if strace:
        at = command.index(TEST[0]) - 1
        command[at:at] = [shutil.which("strace"), "-f", "-qq", "-o", str(inside)]
    done = subprocess.run(command, env=variables, capture_output=True, text=True)
    line = next((line for line in done.stdout.splitlines() if line.startswith("BENCH ")), None)
    if line is None:
        sys.exit(f"{name} failed:\n{done.stdout}\n{done.stderr}")
    result = json.loads(line.removeprefix("BENCH "))
    if strace:
        result["calls"] = count_calls(trace)
    return result


def p95(values):
    return sorted(values)[math.ceil(0.95 * len(values)) - 1]


def run(before, after, names):
    binaries = {"before": Path(before).resolve(), "after": Path(after).resolve()}
    base = Path(os.environ.get("BENCH_DIR", tempfile.gettempdir()))
    report = []
    names = names or list(BENCHMARKS)
    if not shutil.which("strace"):
        sys.exit("strace is not in PATH")
    if any("preview" in name for name in names):
        check_preview_programs()
    if "pdf-preview-system" in names:
        if not SYSTEM_POPPLER.exists():
            sys.exit(f"pdf-preview-system needs {SYSTEM_POPPLER}")
        print(f"pdf-preview-system: {SYSTEM_POPPLER.resolve()}", file=sys.stderr)
    with tempfile.TemporaryDirectory(prefix="vela-bench-", dir=base) as folder:
        for name in names:
            work = Path(folder) / name
            times = {"before": [], "after": []}
            digests = set()
            for binary in binaries.values():
                run_once(name, binary, work)  # Fills the file cache.
            for index in range(RUNS):
                for side in ("before", "after") if index % 2 == 0 else ("after", "before"):
                    result = run_once(name, binaries[side], work)
                    times[side].append(result["ms"])
                    digests.add(result["digest"])
            entry = {"name": name, "runs": RUNS}
            for side, values in times.items():
                traced = run_once(name, binaries[side], work, strace=True)
                digests.add(traced["digest"])
                entry[side] = {
                    "median_ms": round(statistics.median(values), 2),
                    "p95_ms": round(p95(values), 2),
                    "syscalls": traced["calls"].total(),
                    "top": dict(traced["calls"].most_common(8)),
                }
            entry["same_result"] = len(digests) == 1
            saved = 1 - statistics.median(times["after"]) / statistics.median(times["before"])
            entry["saved_percent"] = round(saved * 100, 1)
            report.append(entry)
            print(json.dumps(entry), flush=True)
            shutil.rmtree(work)
    if not all(entry["same_result"] for entry in report):
        sys.exit("The two builds returned different results.")


def build(commit, binary):
    with tempfile.TemporaryDirectory(prefix="vela-bench-source-") as source:
        archive = subprocess.run(
            ["git", "-C", str(ROOT), "archive", commit], capture_output=True, check=True
        )
        subprocess.run(["tar", "x", "-C", source], input=archive.stdout, check=True)
        # The app includes the built page; the benchmarks do not use it.
        write(Path(source) / "dist/index.html", "<!doctype html>")
        done = subprocess.run(
            ["cargo", "test", "--release", "--locked", "--no-run", "--lib", "-p", "vela"]
            + ["--message-format=json"],
            cwd=Path(source) / "src-tauri",
            env={
                **os.environ,
                "CARGO_PROFILE_RELEASE_LTO": "off",
                "CARGO_PROFILE_RELEASE_CODEGEN_UNITS": "16",
            },
            stdout=subprocess.PIPE,
            text=True,
            check=True,
        )
    messages = [json.loads(line) for line in done.stdout.splitlines() if line.startswith("{")]
    built = [message for message in messages if message.get("executable")]
    shutil.copy(built[-1]["executable"], binary)


if __name__ == "__main__":
    if len(sys.argv) >= 4 and sys.argv[1] == "build":
        build(sys.argv[2], sys.argv[3])
    elif len(sys.argv) >= 4 and sys.argv[1] == "run":
        run(sys.argv[2], sys.argv[3], sys.argv[4:])
    else:
        sys.exit(__doc__)
