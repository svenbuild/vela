#!/usr/bin/env bash
# Checks that Vela starts the same app as xdg-open on Hyprland and Sway, and how much sooner.
# The first test uses stub apps in a private home, the next two only read the apps and default apps
# of this computer. No real app starts. Needs xdg-utils 1.2.1.
# Usage: scripts/perf/open-file.sh [compare|time]
set -euo pipefail
cd "$(dirname "$0")/../../src-tauri"
cargo test --lib --no-run
test=(cargo test --lib -- --ignored --exact --nocapture)
name=open_with::linux::fast_open::tests
export RAYON_NUM_THREADS=4
# Every test in a process of its own, the first one changes the environment.
if [ "${1:-compare}" = compare ]; then
  jobs=()
  for check in starts_the_same_app_as_xdg_open finds_the_same_app_as_xdg_open_on_this_computer \
    finds_the_same_default_apps_as_xdg_mime_on_this_computer; do
    "${test[@]}" "$name::$check" &
    jobs+=($!)
  done
  for job in "${jobs[@]}"; do wait "$job"; done
else
  "${test[@]}" "$name::time_until_the_app_runs"
fi
