#!/usr/bin/env bash
# From nix-shell, set PERF_DISPLAY to an unused X display and run:
#   scripts/perf/baseline.sh <release-binary> <work-dir>
set -euo pipefail

HERE=$(cd "$(dirname "$0")" && pwd)
PERF="$HERE/vela-perf.sh"
STAT=(python3 "$HERE/procstat.py")
mkdir -p "$2"
work_dir=$(realpath "$2")
run_dir=$(mktemp -d "$work_dir/run.XXXXXX")
bin="$run_dir/vela-perf-${run_dir##*.}"
cp "$1" "$bin"

home_dir="$work_dir/tree/home"
settings=data/io.github.svenbuild.Vela/user-data/user-settings.json
status=data/io.github.svenbuild.Vela/global-search/status.json
fresh="$run_dir/fresh"
existing="$run_dir/existing"
profile=
trap 'if [[ -n "$profile" ]]; then "$PERF" stop "$profile"; fi; rm -f "$bin"' EXIT

python3 - "$home_dir" <<'PY'
from pathlib import Path
import sys

home = Path(sys.argv[1])
for name in ("Documents", "Downloads", "Desktop", "Pictures", "Music", "Videos"):
    (home / name).mkdir(parents=True, exist_ok=True)
for name, count in (("fixture", 110_000), ("fixture10k", 10_000)):
    folder = home / name
    if not folder.exists():
        temporary = home / f"{name}-building"
        temporary.mkdir(exist_ok=True)
        for i in range(count):
            (temporary / f"file_{i:06d}.txt").touch()
        temporary.rename(folder)
# An everyday folder: 20 subfolders and 180 small files of mixed types.
projects = home / "Projects"
if not projects.exists():
    temporary = home / "Projects-building"
    temporary.mkdir(exist_ok=True)
    for i in range(20):
        sub = temporary / f"folder_{i:02d}"
        sub.mkdir(exist_ok=True)
        for j in range(5):
            (sub / f"note_{j}.txt").write_text("note\n")
    extensions = ("txt", "md", "rs", "ts", "json", "toml", "csv", "log", "sh")
    for i in range(180):
        (temporary / f"item_{i:03d}.{extensions[i % len(extensions)]}").write_text("x" * (i * 37))
    temporary.rename(projects)
PY
# PERF_MEDIA=<dir>: 600 copies of its JPEGs go to Photos, its MP4 files to Videos.
if [[ -n ${PERF_MEDIA:-} && ! -d $home_dir/Photos ]]; then
  mapfile -t photos < <(find "$PERF_MEDIA" -maxdepth 1 \( -iname '*.jpg' -o -iname '*.jpeg' \) | sort)
  mkdir -p "$home_dir/Photos-building" "$home_dir/Videos"
  if (( ${#photos[@]} > 0 )); then
    for i in $(seq 0 599); do
      cp "${photos[i % ${#photos[@]}]}" "$(printf '%s/Photos-building/photo_%03d.jpg' "$home_dir" "$i")"
    done
  fi
  mv "$home_dir/Photos-building" "$home_dir/Photos"
  find "$PERF_MEDIA" -maxdepth 1 -iname '*.mp4' -exec cp {} "$home_dir/Videos/" \;
fi

# Seed only the scan boundary. Each other setting uses the app's defaults.
mkdir -p "$(dirname "$fresh/$settings")"
python3 - "$fresh/$settings" "$home_dir" <<'PY'
import json
import sys

with open(sys.argv[1], "w") as settings:
    json.dump({"globalSearch.selectedDriveRoots": [sys.argv[2]]}, settings)
PY

echo "Results in $run_dir"
echo "== Fresh profile"
profile=$fresh
"$PERF" start "$bin" "$profile" "$home_dir"
app=$(cat "$profile/app.pid")
"${STAT[@]}" startup "$app" 60
echo "First paint: $(cat "$profile/paint.txt") s"
if ! python3 - "$fresh/$status" "$home_dir" <<'PY'
import json
from pathlib import Path
import sys
import time

status = Path(sys.argv[1])
expected_roots = [sys.argv[2]]
deadline = time.monotonic() + 40
previous = {}
while time.monotonic() < deadline:
    if status.exists():
        data = json.loads(status.read_text())
        if data != previous:
            print(json.dumps(data), flush=True)
            previous = data
        roots = data["indexed_drive_roots"]
        if roots and roots != expected_roots:
            sys.exit("Index contains an unexpected root")
        if roots == expected_roots and data["last_scan_outcome"] == "completed":
            break
    time.sleep(1)
else:
    sys.exit("No completed scan of the test root")
PY
then
    "$PERF" stop "$profile"
    profile=
    rm -rf "$fresh"
    exit 1
fi
"$PERF" stop "$profile"

echo "== Existing profile, open Documents"
profile=$existing
mkdir "$profile"
cp -a "$fresh/data" "$fresh/config" "$profile/"
"$PERF" start "$bin" "$profile" "$home_dir" "$home_dir/Documents"
app=$(cat "$profile/app.pid")
sleep 10
"${STAT[@]}" mem "$app"
"${STAT[@]}" idle "$app" 60
echo "First paint: $(cat "$profile/paint.txt") s"
"$PERF" screenshot "$profile" "$run_dir/existing.xwd"
