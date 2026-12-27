#!/usr/bin/env bash
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"
take_build_lock "$@"

ABI_TARGET="${DROVER_ANDROID_TARGET:-aarch64}"
KEYSTORE="${DROVER_ANDROID_KEYSTORE:-$HOME/.config/drover/android-release.jks}"
KEYSTORE_PASSWORD_FILE="${DROVER_ANDROID_KEYSTORE_PASSWORD_FILE:-$HOME/.config/drover/android-release.password}"
KEY_ALIAS="${DROVER_ANDROID_KEY_ALIAS:-drover}"

need node "Node 24 is required (see .nvmrc)."
need cargo "Install Rust with rustup (user level)."
[ -n "${JAVA_HOME:-}" ] || fail "JAVA_HOME is not set (JDK 17 or later)."
[ -n "${ANDROID_HOME:-}" ] || fail "ANDROID_HOME is not set (Android SDK)."
if [ -z "${NDK_HOME:-}" ]; then
  NDK_HOME="$(find "$ANDROID_HOME/ndk" -mindepth 1 -maxdepth 1 -type d 2>/dev/null | sort -V | tail -1)"
  [ -n "$NDK_HOME" ] || fail "No NDK under $ANDROID_HOME/ndk. See docs/building.md."
  export NDK_HOME
fi
BUILD_TOOLS="$(find "$ANDROID_HOME/build-tools" -mindepth 1 -maxdepth 1 -type d | sort -V | tail -1)"
[ -x "$BUILD_TOOLS/apksigner" ] || fail "apksigner not found in the Android build-tools."
require_free_gb "${DROVER_MIN_FREE_GB:-8}"
clean_before_release
require_locked

cd "$ROOT"
case "$ABI_TARGET" in
  aarch64) RUST_TARGET=aarch64-linux-android ;;
  armv7) RUST_TARGET=armv7-linux-androideabi ;;
  x86_64) RUST_TARGET=x86_64-linux-android ;;
  i686) RUST_TARGET=i686-linux-android ;;
  *) fail "unknown Android target $ABI_TARGET" ;;
esac
rustup target add "$RUST_TARGET"
build_engine

say "Installing front-end dependencies"
npm ci --no-audit --no-fund

if [ ! -d src-tauri/gen/android ]; then
  say "Generating the Android project"
  CI=true npx tauri android init --skip-targets-install
  npx tauri icon src-tauri/icons/icon.png
  git checkout -- src-tauri/icons 2>/dev/null || true
fi

node scripts/android-harden.mjs

say "Building Drover $(app_version) for Android ($ABI_TARGET)"
with_disk_guard env CI=true npx tauri android build --apk --target "$ABI_TARGET" --features bundled-engine

UNSIGNED="$(find src-tauri/gen/android/app/build/outputs/apk -name '*release*.apk' | head -1)"
[ -n "$UNSIGNED" ] || fail "no APK was produced."
fresh_artifacts android
OUTPUT="$ARTIFACTS/android/drover-$(app_version)-$ABI_TARGET.apk"
ALIGNED="$ARTIFACTS/android/aligned.apk"
"$BUILD_TOOLS/zipalign" -f 4 "$UNSIGNED" "$ALIGNED"

if [ -f "$KEYSTORE" ] && [ -f "$KEYSTORE_PASSWORD_FILE" ]; then
  say "Signing with the release key"
  "$BUILD_TOOLS/apksigner" sign --ks "$KEYSTORE" --ks-key-alias "$KEY_ALIAS" \
    --ks-pass "file:$KEYSTORE_PASSWORD_FILE" --out "$OUTPUT" "$ALIGNED"
else
  say "No release key at $KEYSTORE: signing with a throw-away test key (not for distribution)"
  OUTPUT="${OUTPUT%.apk}-testkey.apk"
  TEST_KEY="$(mktemp -d)/test.jks"
  "$JAVA_HOME/bin/keytool" -genkeypair -keystore "$TEST_KEY" -storepass drover-test -keypass drover-test \
    -alias drover -keyalg RSA -keysize 2048 -validity 30 -dname "CN=Drover test build" >/dev/null 2>&1
  "$BUILD_TOOLS/apksigner" sign --ks "$TEST_KEY" --ks-key-alias drover --ks-pass pass:drover-test \
    --out "$OUTPUT" "$ALIGNED"
  rm -rf "$(dirname "$TEST_KEY")"
fi
rm -f "$ALIGNED" "$OUTPUT.idsig"
"$BUILD_TOOLS/apksigner" verify --print-certs "$OUTPUT" | head -3

say "Checking that the package refuses system backup and device transfer"
MANIFEST_DUMP="$("$BUILD_TOOLS/aapt2" dump xmltree --file AndroidManifest.xml "$OUTPUT")"
echo "$MANIFEST_DUMP" | grep -E 'android:allowBackup\(0x[0-9a-f]+\)=false' || fail "the package allows system backup."
echo "$MANIFEST_DUMP" | grep -E 'android:fullBackupContent\(0x[0-9a-f]+\)=false' || fail "the package has no full-backup exclusion."
echo "$MANIFEST_DUMP" | grep -E 'android:dataExtractionRules\(0x[0-9a-f]+\)=@0x[0-9a-f]+' || fail "the package has no data extraction rules."
"$BUILD_TOOLS/aapt2" dump resources "$OUTPUT" | grep -m1 'xml/data_extraction_rules' || fail "the data extraction rules are not in the package."

write_checksums android
git -C "$ROOT" diff --quiet -- Cargo.lock || fail "the build changed Cargo.lock."

if [ "${DROVER_KEEP_TARGET:-0}" != "1" ]; then
  say "Removing the build directories"
  rm -rf "${CARGO_TARGET_DIR:-$ROOT/target}/$RUST_TARGET" src-tauri/gen/android/app/build src-tauri/gen/android/.gradle
  remove_engine_build
fi
report_disk
