#!/usr/bin/env bash
# Run Vela in a private Xvfb, D-Bus session and XDG profile.
#   PERF_DISPLAY=:178 vela-perf.sh start <unique-binary> <profile-dir> <home-dir> [args...]
#   PERF_DISPLAY=:178 vela-perf.sh ui <unique-binary> <profile-dir> <home-dir>
#   vela-perf.sh open <profile-dir> <path>
#   vela-perf.sh screenshot <profile-dir> <output.xwd>
#   vela-perf.sh stop <profile-dir>
# Run from nix-shell, or set PERF_RUNTIME_ENV to a file exporting its runtime environment.
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)

profile_env() {
  local profile=$1 fixture_home=$2 display=$3
  mkdir -p "$profile"/{config,data,cache,state,run}
  chmod 700 "$profile/run"
  if [[ -n ${PERF_RUNTIME_ENV:-} ]]; then
    # shellcheck source=/dev/null
    . "$PERF_RUNTIME_ENV"
  fi
  export DISPLAY=$display GDK_BACKEND=x11 HOME=$fixture_home
  export XDG_CONFIG_HOME=$profile/config XDG_DATA_HOME=$profile/data XDG_CACHE_HOME=$profile/cache
  export XDG_STATE_HOME=$profile/state XDG_RUNTIME_DIR=$profile/run
  unset WAYLAND_DISPLAY WAYLAND_SOCKET HYPRLAND_INSTANCE_SIGNATURE DBUS_SESSION_BUS_ADDRESS
}

xwd_path() {
  command -v xwd || printf '%s/bin/xwd\n' "$(nix-build '<nixpkgs>' -A xwd --no-out-link)"
}

stop() {
  local profile=$1
  if [[ -s "$profile/paint.pid" ]]; then
    kill "$(cat "$profile/paint.pid")" 2>/dev/null || true
    rm -f "$profile/paint.pid"
  fi
  if [[ -s "$profile/session.pid" ]]; then
    kill -- "-$(cat "$profile/session.pid")" 2>/dev/null || true
    rm -f "$profile/session.pid"
  fi
  if [[ -s "$profile/xvfb.pid" ]]; then
    kill "$(cat "$profile/xvfb.pid")" 2>/dev/null || true
    rm -f "$profile/xvfb.pid"
  fi
}

start_xvfb() {
  local profile=$1 fixture_home=$2 display=${PERF_DISPLAY:?Set PERF_DISPLAY to an unused display, for example :178}
  if [[ ! $display =~ ^:([2-9]|[1-9][0-9]+)$ || -e /tmp/.X11-unix/X${display#:} || -e /tmp/.X${display#:}-lock ]]; then
    echo "Display must be an unused private X server: $display" >&2
    exit 1
  fi
  profile_env "$profile" "$fixture_home" "$display"
  printf '%s\n' "$fixture_home" >"$profile/home"
  printf '%s\n' "$display" >"$profile/display"
  trap 'stop "$profile"' EXIT
  # No -displayfd: it can pick display :0 of the desktop session when that has a stale lock.
  setsid Xvfb "$display" -screen 0 1600x1000x24 -noreset -nolisten tcp >"$profile/xvfb.log" 2>&1 &
  echo $! >"$profile/xvfb.pid"
  for _ in $(seq 100); do
    [[ -S /tmp/.X11-unix/X${display#:} ]] && break
    kill -0 "$(cat "$profile/xvfb.pid")"
    sleep 0.05
  done
  [[ -S /tmp/.X11-unix/X${display#:} ]]
}

case $1 in
  start)
    bin=$(realpath "$2") profile=$(realpath "$3") fixture_home=$(realpath "$4")
    shift 4
    start_xvfb "$profile" "$fixture_home"
    xwd=$(xwd_path)
    PATH="$(dirname "$xwd"):$PATH" python3 "$HERE/procstat.py" paint "$DISPLAY" 60 >"$profile/paint.txt" &
    echo $! >"$profile/paint.pid"
    # shellcheck disable=SC2016
    setsid dbus-run-session -- bash -c 'echo "$DBUS_SESSION_BUS_ADDRESS" >"$0/bus"; exec "$@"' "$profile" "$bin" "$@" \
      >"$profile/app.log" 2>&1 &
    echo $! >"$profile/session.pid"
    for _ in $(seq 100); do
      app=$(pgrep -P "$(cat "$profile/session.pid")" -f -- "$bin" || true)
      [[ -n "$app" ]] && break
      sleep 0.05
    done
    [[ -n "$app" ]]
    echo "$app" >"$profile/app.pid"
    echo "$profile/app.pid"
    trap - EXIT
    ;;
  ui)
    # Time UI actions through WebDriver (needs tauri-driver and WebKitWebDriver).
    bin=$(realpath "$2") profile=$(realpath "$3") fixture_home=$(realpath "$4")
    # Find the driver before start_xvfb points HOME at the fixture.
    export PERF_TAURI_DRIVER=${PERF_TAURI_DRIVER:-$(command -v tauri-driver || echo "$HOME/.cargo/bin/tauri-driver")}
    # A fresh profile scans only the fixture, as in baseline.sh; a prepared one keeps its settings.
    settings=$profile/data/io.github.svenbuild.Vela/user-data/user-settings.json
    if [[ ! -s $settings ]]; then
      mkdir -p "$(dirname "$settings")"
      python3 -c 'import json, sys; json.dump({"globalSearch.selectedDriveRoots": [sys.argv[2]]}, open(sys.argv[1], "w"))' "$settings" "$fixture_home"
    fi
    start_xvfb "$profile" "$fixture_home"
    if ! dbus-run-session -- node "$HERE/ui-probe.mjs" "$bin" "$fixture_home" "$profile" 2>"$profile/ui.log"; then
      tail -n 20 "$profile/ui.log" >&2
      exit 1
    fi
    ;;
  open)
    profile=$2 path=$3
    profile_env "$profile" "$(cat "$profile/home")" "$(cat "$profile/display")"
    DBUS_SESSION_BUS_ADDRESS=$(cat "$profile/bus") "$(readlink "/proc/$(cat "$profile/app.pid")/exe")" "$path" >/dev/null 2>&1 &
    ;;
  screenshot)
    profile=$2
    kill -0 "$(cat "$profile/xvfb.pid")"
    "$(xwd_path)" -root -silent -display "$(cat "$profile/display")" -out "$3"
    ;;
  stop)
    stop "$2"
    ;;
  *)
    exit 2
    ;;
esac
