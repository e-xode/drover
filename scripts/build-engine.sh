#!/usr/bin/env bash
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"
take_build_lock "$@"

need cargo "Install Rust with rustup (user level)."
require_free_gb "${DROVER_MIN_FREE_GB:-8}"
require_locked
LOCK_BEFORE="$(lock_checksum)"
build_engine
[ "$(lock_checksum)" = "$LOCK_BEFORE" ] || fail "the build changed Cargo.lock."
