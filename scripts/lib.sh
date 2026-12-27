#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
ARTIFACTS="$ROOT/artifacts"

say() {
  printf '\n== %s\n' "$*"
}

fail() {
  printf 'error: %s\n' "$*" >&2
  exit 1
}

need() {
  command -v "$1" >/dev/null 2>&1 || fail "$1 is missing. $2"
}

take_build_lock() {
  if [ -n "${DROVER_BUILD_LOCK:-}" ] && [ -z "${DROVER_LOCK_HELD:-}" ]; then
    need flock "Install util-linux."
    export DROVER_LOCK_HELD=1
    exec flock "$DROVER_BUILD_LOCK" "$0" "$@"
  fi
}

free_gb() {
  df -BG --output=avail "$ROOT" | tail -1 | tr -dc '0-9'
}

require_free_gb() {
  local wanted="$1"
  local available
  available="$(free_gb)"
  [ "$available" -ge "$wanted" ] || fail "only ${available} GB free, ${wanted} GB wanted before this build."
}

report_disk() {
  say "Disk after the build: $(free_gb) GB free"
}

app_version() {
  node -p "require('$ROOT/package.json').version"
}
