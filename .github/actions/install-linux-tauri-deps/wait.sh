#!/usr/bin/env bash
# Wait for install.sh, show its output and fail if it failed.
set -euo pipefail

status_file="$RUNNER_TEMP/linux-deps.status"
# shellcheck disable=SC2016
if ! timeout 600 bash -c 'until [[ -s $1 ]]; do sleep 0.5; done' _ "$status_file"; then
  cat "$RUNNER_TEMP/linux-deps.log"
  echo "::error::Installing the Linux dependencies took too long"
  exit 1
fi
cat "$RUNNER_TEMP/linux-deps.log"
exit "$(cat "$status_file")"
