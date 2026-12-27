#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
ARTIFACTS="$ROOT/artifacts"
ENGINE_TARGET=x86_64-unknown-linux-musl
ENGINE_FILE=drover-engine-linux-x86_64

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
    exec flock -w "${DROVER_LOCK_WAIT:-3600}" -E 75 "$DROVER_BUILD_LOCK" "$0" "$@"
  fi
}

run_in_container_without_cargo() {
  if [ -z "${DROVER_IN_CONTAINER:-}" ] && ! command -v cargo >/dev/null 2>&1; then
    exec "$ROOT/scripts/in-container.sh" "$1"
  fi
}

lock_checksum() {
  sha256sum "$ROOT/Cargo.lock" | cut -d' ' -f1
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

with_disk_guard() {
  local wanted="${DROVER_MIN_FREE_GB:-8}"
  local pid status=0
  setsid "$@" &
  pid=$!
  trap 'kill -TERM -- "-$pid" 2>/dev/null; exit 143' HUP INT TERM
  while kill -0 "$pid" 2>/dev/null; do
    if [ "$(free_gb)" -lt "$wanted" ]; then
      kill -KILL -- "-$pid" 2>/dev/null || true
      wait "$pid" || true
      fail "stopped: less than ${wanted} GB free during the build."
    fi
    sleep 2
  done
  wait "$pid" || status=$?
  trap - HUP INT TERM
  return "$status"
}

is_release() {
  [ -n "$(git -C "$ROOT" tag --points-at HEAD 'v*' 2>/dev/null)" ]
}

clean_before_release() {
  if is_release; then
    say "Release build: removing earlier build directories"
    rm -rf "${CARGO_TARGET_DIR:-$ROOT/target}" "$ROOT/src-tauri/gen/android"
  fi
}

report_disk() {
  say "Disk after the build: $(free_gb) GB free"
}

app_version() {
  node -p "require('$ROOT/package.json').version"
}

require_locked() {
  (cd "$ROOT" && cargo metadata --locked --format-version 1 >/dev/null) \
    || fail "Cargo.lock does not match the manifests. Update it in a commit of its own."
}

build_engine() {
  local target_dir="${CARGO_TARGET_DIR:-$ROOT/target}"
  local built="$target_dir/$ENGINE_TARGET/release/drover-engine"
  need file "It tells whether the session engine is a static binary."
  if command -v rustup >/dev/null 2>&1 && ! rustup target list --installed | grep -qx "$ENGINE_TARGET"; then
    rustup target add "$ENGINE_TARGET"
  fi
  say "Building the session engine ($ENGINE_TARGET)"
  (cd "$ROOT" && with_disk_guard cargo build --locked --release -p drover-engine --target "$ENGINE_TARGET")
  file -b "$built" | grep -Eq 'statically linked|static-pie linked' || fail "the session engine is not a static binary."
  export DROVER_ENGINE_DIR="$target_dir/engine"
  rm -rf "${DROVER_ENGINE_DIR:?}"
  mkdir -p "$DROVER_ENGINE_DIR"
  cp "$built" "$DROVER_ENGINE_DIR/$ENGINE_FILE"
  (cd "$DROVER_ENGINE_DIR" && sha256sum -- "$ENGINE_FILE" > "$ENGINE_FILE.sha256" && cat "$ENGINE_FILE.sha256")
  echo "$(stat -c %s "$DROVER_ENGINE_DIR/$ENGINE_FILE") bytes"
}

remove_engine_build() {
  local target_dir="${CARGO_TARGET_DIR:-$ROOT/target}"
  rm -rf "$target_dir/$ENGINE_TARGET/release" "$target_dir/engine"
}

fresh_artifacts() {
  rm -rf "${ARTIFACTS:?}/$1"
  mkdir -p "$ARTIFACTS/$1"
}

write_checksums() {
  local directory="$ARTIFACTS/$1"
  local list
  list="$(mktemp)"
  (cd "$directory" && find . -maxdepth 1 -type f ! -name SHA256SUMS -printf '%f\0' | sort -z | xargs -0 sha256sum --) > "$list"
  [ -s "$list" ] || fail "no installer was produced."
  mv "$list" "$directory/SHA256SUMS"
  chmod 644 "$directory/SHA256SUMS"
  cat "$directory/SHA256SUMS"
}
