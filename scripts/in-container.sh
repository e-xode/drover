#!/usr/bin/env bash
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"

MODE="${1:-}"
case "$MODE" in
  check|build-linux|fmt|notices|clean) ;;
  *) fail "usage: scripts/in-container.sh check|build-linux|fmt|notices|clean" ;;
esac

need docker "The container route needs Docker, without sudo."

TOOLS_IMAGE="drover-toolchain:$(sha256sum "$ROOT/scripts/container/Dockerfile" | cut -c1-12)"
SSHD_IMAGE=drover-test-sshd
REGISTRY_VOLUME=drover-cargo-registry
TARGET_VOLUME=drover-cargo-target
RUN_ID="drover-$MODE-$$"
SSHD="$RUN_ID-sshd"
KEYS_VOLUME="$RUN_ID-keys"

clean_caches() {
  docker volume rm -f "$REGISTRY_VOLUME" "$TARGET_VOLUME" >/dev/null
  docker images --format '{{.Repository}}:{{.Tag}}' | { grep -E '^(drover-toolchain|drover-test-sshd):' || true; } | xargs -r docker rmi >/dev/null
}

if [ "$MODE" = "clean" ]; then
  clean_caches
  report_disk
  exit 0
fi

take_build_lock "$@"
require_free_gb "${DROVER_MIN_FREE_GB:-8}"

cleanup() {
  docker rm -f "$RUN_ID" "$SSHD" >/dev/null 2>&1 || true
  docker volume rm -f "$KEYS_VOLUME" >/dev/null 2>&1 || true
}
trap cleanup EXIT

BUILD_OPTIONS=()
if [ "$MODE" = "build-linux" ] && is_release; then
  say "Release build: starting from clean caches"
  clean_caches
  BUILD_OPTIONS=(--pull --no-cache)
fi

if ! docker image inspect "$TOOLS_IMAGE" >/dev/null 2>&1; then
  say "Building the tool image $TOOLS_IMAGE (first run only)"
  with_disk_guard docker build -q "${BUILD_OPTIONS[@]}" -t "$TOOLS_IMAGE" "$ROOT/scripts/container" >/dev/null
fi

NETWORK=()
declare -A BEFORE_FORMAT=()
if [ "$MODE" = "fmt" ]; then
  while IFS= read -r file; do
    BEFORE_FORMAT["$file"]="$(sha256sum < "$ROOT/$file")"
  done < <(cd "$ROOT" && git ls-files --cached --others --exclude-standard '*.rs')
fi
if [ "$MODE" = "check" ]; then
  docker build -q -t "$SSHD_IMAGE" "$ROOT/tests/sshd" >/dev/null
  docker volume create "$KEYS_VOLUME" >/dev/null
  docker run -d --name "$SSHD" -v "$KEYS_VOLUME:/keys" "$SSHD_IMAGE" >/dev/null
  docker exec "$SSHD" sh -c ': > /keys/authorized_keys && chmod 644 /keys/authorized_keys'
  NETWORK=(--network "container:$SSHD" -v "$KEYS_VOLUME:/keys"
    -e DROVER_TEST_SSH_HOST=127.0.0.1 -e DROVER_TEST_SSH_PORT=22 -e DROVER_TEST_SSH_USER=dev
    -e DROVER_TEST_AUTHORIZED_KEYS=/keys/authorized_keys)
  COMMAND="npm ci --no-audit --no-fund && ./scripts/check.sh"
elif [ "$MODE" = "fmt" ]; then
  COMMAND="cargo fmt --all"
elif [ "$MODE" = "notices" ]; then
  COMMAND="npm ci --no-audit --no-fund && node scripts/third-party-notices.mjs"
else
  COMMAND="./scripts/build-linux.sh"
fi

WINDOWS_ENGINE=()
if [ "$MODE" = "build-linux" ]; then
  if carries_windows_engine; then
    [ -d "$DROVER_WINDOWS_ENGINE_DIR" ] || fail "$DROVER_WINDOWS_ENGINE_DIR is not a folder."
    WINDOWS_ENGINE=(-e DROVER_WINDOWS_ENGINE_DIR=/windows-engine -e DROVER_WINDOWS_ENGINE_SHA256="${DROVER_WINDOWS_ENGINE_SHA256:-}")
  else
    ! is_release || fail "a release carries the Windows session engine: DROVER_WINDOWS_ENGINE_DIR is not set."
  fi
fi

say "Running '$MODE' in a container: this server has no Rust toolchain"
docker create --name "$RUN_ID" "${NETWORK[@]}" \
  -v "$REGISTRY_VOLUME:/usr/local/cargo/registry" -v "$TARGET_VOLUME:/target" \
  -e DROVER_MIN_FREE_GB="${DROVER_MIN_FREE_GB:-8}" -e DROVER_KEEP_TARGET="${DROVER_KEEP_TARGET:-0}" -e DROVER_LINUX_BUNDLES="${DROVER_LINUX_BUNDLES:-deb,appimage,rpm}" "${WINDOWS_ENGINE[@]}" \
  "$TOOLS_IMAGE" bash -c "$COMMAND" >/dev/null
(cd "$ROOT" && git ls-files -z --cached --others --exclude-standard | tar --null --ignore-failed-read -T - -cf -) \
  | docker cp - "$RUN_ID:/build"
if [ "${#WINDOWS_ENGINE[@]}" -gt 0 ]; then
  (cd "$DROVER_WINDOWS_ENGINE_DIR" && tar -cf - --transform 's,^,windows-engine/,' -- "$WINDOWS_ENGINE_FILE" "${WINDOWS_CONSOLE_FILES[@]}") \
    | docker cp - "$RUN_ID:/"
fi

STATUS=0
with_disk_guard docker start -a "$RUN_ID" || STATUS=$?

if [ "$STATUS" -eq 0 ] && [ "$MODE" = "fmt" ]; then
  FORMATTED="$(mktemp)"
  for file in "${!BEFORE_FORMAT[@]}"; do
    docker cp "$RUN_ID:/build/$file" "$FORMATTED"
    cmp -s "$FORMATTED" "$ROOT/$file" && continue
    [ "$(sha256sum < "$ROOT/$file")" = "${BEFORE_FORMAT[$file]}" ] ||
      fail "$file changed while it was being formatted: run fmt again"
    cat "$FORMATTED" > "$ROOT/$file"
    say "Formatted $file"
  done
  rm -f "$FORMATTED"
fi

if [ "$STATUS" -eq 0 ] && [ "$MODE" = "notices" ]; then
  docker cp "$RUN_ID:/build/THIRD_PARTY_NOTICES.txt" "$ROOT/THIRD_PARTY_NOTICES.txt"
fi

if [ "$STATUS" -eq 0 ] && [ "$MODE" = "build-linux" ]; then
  fresh_artifacts linux
  docker cp "$RUN_ID:/build/artifacts/linux/." "$ARTIFACTS/linux/"
  (cd "$ARTIFACTS/linux" && sha256sum --check --quiet SHA256SUMS)
  say "Installers copied to $ARTIFACTS/linux"
fi
report_disk
exit "$STATUS"
