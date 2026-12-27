#!/usr/bin/env bash
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"
take_build_lock "$@"

BUNDLES="${DROVER_LINUX_BUNDLES:-deb,appimage}"

need node "Node 24 is required (see .nvmrc)."
need cargo "Install Rust with rustup (user level)."
need pkg-config "See docs/building.md for the system packages."
pkg-config --exists webkit2gtk-4.1 || fail "webkit2gtk-4.1 development files are missing. See docs/building.md."
require_free_gb "${DROVER_MIN_FREE_GB:-8}"

cd "$ROOT"
say "Installing front-end dependencies"
npm ci --no-audit --no-fund

say "Building Drover $(app_version) for Linux ($BUNDLES)"
APPIMAGE_EXTRACT_AND_RUN=1 NO_STRIP=true npx tauri build --bundles "$BUNDLES"

TARGET_DIR="${CARGO_TARGET_DIR:-$ROOT/target}"
mkdir -p "$ARTIFACTS/linux"
find "$TARGET_DIR/release/bundle" -maxdepth 2 -type f \( -name '*.deb' -o -name '*.AppImage' \) -exec cp -v {} "$ARTIFACTS/linux/" \;
ls "$ARTIFACTS/linux" | grep -q . || fail "no installer was produced."
(cd "$ARTIFACTS/linux" && sha256sum -- * > SHA256SUMS && cat SHA256SUMS)

if [ "${DROVER_KEEP_TARGET:-0}" != "1" ]; then
  say "Removing the build directory"
  rm -rf "$TARGET_DIR/release"
fi
report_disk
