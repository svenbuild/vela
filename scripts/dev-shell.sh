#!/usr/bin/env bash
# Runs a command in the dev shell of shell.nix. nix-shell needs 5 to 10 seconds to start, every time.
# This keeps the finished environment and starts in about 0.2 seconds, for all worktrees.
# A change of shell.nix, nix/deps.nix or the nixpkgs channel makes a new one.
# Usage: scripts/dev-shell.sh cargo test
#        scripts/dev-shell.sh bash -c 'npm run ts && cd src-tauri && cargo test'
set -euo pipefail
[ $# -gt 0 ] || { echo "usage: scripts/dev-shell.sh <command...>" >&2; exit 2; }
root="$(cd "$(dirname "$0")/.." && pwd)"
nixpkgs="$(readlink -f "$(nix-instantiate --find-file nixpkgs)")"
key="$(cat "$root/shell.nix" "$root/nix/deps.nix" - <<<"$nixpkgs" | sha256sum | cut -c1-16)"
cache="${XDG_CACHE_HOME:-$HOME/.cache}/vela-dev-shell"
env="$cache/$key.sh"
if [ ! -s "$env" ]; then
  mkdir -p "$cache"
  # The profile keeps the packages from being removed by nix-collect-garbage.
  # Nix writes the current folder into the environment, so it must not be a worktree.
  cd "$cache"
  nix --extra-experimental-features nix-command print-dev-env -f "$root/shell.nix" --profile "$cache/$key" >"$env.$$"
  mv "$env.$$" "$env"
  cd "$OLDPWD"
fi
set +eu
tmp="${TMPDIR:-/tmp}"
pixbuf="${GDK_PIXBUF_MODULE_FILE:-}"
source "$env" >/dev/null
# As in nix-shell, the image loaders of the system win, if it has some.
[ -z "$pixbuf" ] || export GDK_PIXBUF_MODULE_FILE="$pixbuf"
# The environment brings a new empty temp folder for every start, which nobody would remove.
rmdir "$NIX_BUILD_TOP" 2>/dev/null
export IN_NIX_SHELL=impure TMPDIR="$tmp" TMP="$tmp" TEMP="$tmp" TEMPDIR="$tmp" NIX_BUILD_TOP="$tmp"
exec "$@"
