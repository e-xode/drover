#!/usr/bin/env bash
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"
take_build_lock "$@"

OUTPUT="${1:-}"
[ -n "$OUTPUT" ] || fail "usage: scripts/build-windows-ssh-test.sh <folder for the test program>"
need cargo "Install Rust with rustup (user level)."
need gcc "The SSH library compiles C code."
carries_windows_engine || fail "DROVER_WINDOWS_ENGINE_DIR is not set: the test installs the Windows session engine."
require_free_gb "${DROVER_MIN_FREE_GB:-8}"
require_locked
build_engine
add_windows_engine

cd "$ROOT"
say "Building the Windows SSH test as a static Linux program ($ENGINE_TARGET)"
MESSAGES="$(mktemp)"
CC_x86_64_unknown_linux_musl=gcc with_disk_guard cargo test --locked --release --no-run --message-format=json \
  -p drover-core --features "$(engine_features)" --test windows_ssh --target "$ENGINE_TARGET" > "$MESSAGES"
BUILT="$(node -e '
  const lines = require("node:fs").readFileSync(process.argv[1], "utf8").split("\n").filter((line) => line.startsWith("{"))
  const tests = lines.map((line) => JSON.parse(line)).filter((message) => message.reason === "compiler-artifact" && message.profile.test && message.executable)
  process.stdout.write(tests.map((message) => message.executable).join("\n"))
' "$MESSAGES")"
rm -f "$MESSAGES"
[ -n "$BUILT" ] && [ -f "$BUILT" ] || fail "the test program was not built."
file -b "$BUILT" | grep -Eq 'statically linked|static-pie linked' || fail "the test program is not a static binary."
mkdir -p "$OUTPUT"
cp -- "$BUILT" "$OUTPUT/windows-ssh-test"
(cd "$OUTPUT" && sha256sum -- windows-ssh-test)
