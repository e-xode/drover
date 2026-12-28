#!/usr/bin/env bash
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"
run_in_container_without_cargo build-linux
take_build_lock "$@"

BUNDLES="${DROVER_LINUX_BUNDLES:-deb,appimage,rpm}"

need node "Node 24 is required (see .nvmrc)."
need cargo "Install Rust with rustup (user level)."
need pkg-config "See docs/building.md for the system packages."
pkg-config --exists webkit2gtk-4.1 || fail "webkit2gtk-4.1 development files are missing. See docs/building.md."
require_free_gb "${DROVER_MIN_FREE_GB:-8}"
clean_before_release
require_locked
LOCK_BEFORE="$(lock_checksum)"
build_engine
add_windows_engine
check_carried_engines

cd "$ROOT"
say "Installing front-end dependencies"
npm ci --no-audit --no-fund

say "Building Drover $(app_version) for Linux ($BUNDLES)"
with_disk_guard env APPIMAGE_EXTRACT_AND_RUN=1 NO_STRIP=true npx tauri build --bundles "$BUNDLES" --features "$(engine_features)"

TARGET_DIR="${CARGO_TARGET_DIR:-$ROOT/target}"
require_windows_engine_in "$TARGET_DIR/release/drover"
fresh_artifacts linux
find "$TARGET_DIR/release/bundle" -maxdepth 2 -type f \( -name "*_$(app_version)_*.deb" -o -name "*_$(app_version)_*.AppImage" -o -name "*-$(app_version)-1.*.rpm" \) -exec cp -v {} "$ARTIFACTS/linux/" \;
write_checksums linux
[ "$(lock_checksum)" = "$LOCK_BEFORE" ] || fail "the build changed Cargo.lock."

if [ "${DROVER_KEEP_TARGET:-0}" != "1" ]; then
  say "Removing the build directory"
  rm -rf "$TARGET_DIR/release"
  remove_engine_build
fi
report_disk
