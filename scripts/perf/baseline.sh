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
large = home / "fixture"
if not large.exists():
    temporary = home / "fixture-building"
    temporary.mkdir(exist_ok=True)
    for i in range(110_000):
        (temporary / f"file_{i:06d}.txt").touch()
    temporary.rename(large)
PY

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
