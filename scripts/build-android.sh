#!/usr/bin/env bash
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"
take_build_lock "$@"

ABI_TARGET="${DROVER_ANDROID_TARGET:-aarch64}"
KEYSTORE="${DROVER_ANDROID_KEYSTORE:-$HOME/.config/drover/android-release.jks}"
KEYSTORE_PASSWORD_FILE="${DROVER_ANDROID_KEYSTORE_PASSWORD_FILE:-$HOME/.config/drover/android-release.password}"
KEY_ALIAS="${DROVER_ANDROID_KEY_ALIAS:-drover}"
TARGET_SDK=36
PACKAGE=net.e_xode.drover.test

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
[ -x "$JAVA_HOME/bin/jarsigner" ] || fail "jarsigner not found in the JDK."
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
add_windows_engine
check_carried_engines

say "Installing front-end dependencies"
npm ci --no-audit --no-fund

if [ ! -d src-tauri/gen/android ]; then
  say "Generating the Android project"
  CI=true npx tauri android init --skip-targets-install
  npx tauri icon src-tauri/icons/icon.png
  git checkout -- src-tauri/icons 2>/dev/null || true
fi

cp -r src-tauri/icons/android/. src-tauri/gen/android/app/src/main/res/

DETECTOR_DIR="${CARGO_TARGET_DIR:-$ROOT/target}/keyword"
"$ROOT/scripts/fetch-keyword.sh" "$DETECTOR_DIR"
node scripts/android-harden.mjs "$TARGET_SDK" "$DETECTOR_DIR"

say "Building Drover $(app_version) for Android ($ABI_TARGET)"
with_disk_guard env CI=true npx tauri android build --apk --aab --target "$ABI_TARGET" --features "$(engine_features)"

UNSIGNED="$(find src-tauri/gen/android/app/build/outputs/apk -name '*release*.apk' | head -1)"
[ -n "$UNSIGNED" ] || fail "no APK was produced."
UNSIGNED_BUNDLE="$(find src-tauri/gen/android/app/build/outputs/bundle -name '*release*.aab' | head -1)"
[ -n "$UNSIGNED_BUNDLE" ] || fail "no app bundle was produced."
fresh_artifacts android
NAME="$ARTIFACTS/android/drover-$(app_version)-$ABI_TARGET"
ALIGNED="$ARTIFACTS/android/aligned.apk"
"$BUILD_TOOLS/zipalign" -f 4 "$UNSIGNED" "$ALIGNED"

TEST_KEY_DIR=""
if [ -f "$KEYSTORE" ] && [ -f "$KEYSTORE_PASSWORD_FILE" ]; then
  say "Signing with the release key"
else
  say "No release key at $KEYSTORE: signing with a throw-away test key (not for distribution)"
  NAME="$NAME-testkey"
  TEST_KEY_DIR="$(mktemp -d)"
  KEYSTORE="$TEST_KEY_DIR/test.jks"
  KEYSTORE_PASSWORD_FILE="$TEST_KEY_DIR/password"
  KEY_ALIAS=drover
  printf 'drover-test' > "$KEYSTORE_PASSWORD_FILE"
  "$JAVA_HOME/bin/keytool" -genkeypair -keystore "$KEYSTORE" -storepass:file "$KEYSTORE_PASSWORD_FILE" \
    -keypass:file "$KEYSTORE_PASSWORD_FILE" -alias "$KEY_ALIAS" -keyalg RSA -keysize 2048 -validity 30 \
    -dname "CN=Drover test build" >/dev/null 2>&1
fi
OUTPUT="$NAME.apk"
BUNDLE="$NAME.aab"
"$BUILD_TOOLS/apksigner" sign --ks "$KEYSTORE" --ks-key-alias "$KEY_ALIAS" \
  --ks-pass "file:$KEYSTORE_PASSWORD_FILE" --out "$OUTPUT" "$ALIGNED"
SIGNING="$("$JAVA_HOME/bin/jarsigner" -keystore "$KEYSTORE" -storepass:file "$KEYSTORE_PASSWORD_FILE" \
  -keypass:file "$KEYSTORE_PASSWORD_FILE" -sigalg SHA256withRSA -digestalg SHA-256 \
  -signedjar "$BUNDLE" "$UNSIGNED_BUNDLE" "$KEY_ALIAS" 2>&1)" || { echo "$SIGNING" >&2; fail "jarsigner could not sign the app bundle."; }
[ -z "$TEST_KEY_DIR" ] || rm -rf "$TEST_KEY_DIR"
rm -f "$ALIGNED" "$OUTPUT.idsig"
"$BUILD_TOOLS/apksigner" verify --print-certs "$OUTPUT" | head -3
"$JAVA_HOME/bin/jarsigner" -verify "$BUNDLE" | grep -q 'jar verified' || fail "the app bundle is not signed."

say "Checking that the package refuses system backup and device transfer"
MANIFEST_DUMP="$("$BUILD_TOOLS/aapt2" dump xmltree --file AndroidManifest.xml "$OUTPUT")"
echo "$MANIFEST_DUMP" | grep -E 'android:allowBackup\(0x[0-9a-f]+\)=false' || fail "the package allows system backup."
echo "$MANIFEST_DUMP" | grep -E 'android:fullBackupContent\(0x[0-9a-f]+\)=false' || fail "the package has no full-backup exclusion."
echo "$MANIFEST_DUMP" | grep -E 'android:dataExtractionRules\(0x[0-9a-f]+\)=@0x[0-9a-f]+' || fail "the package has no data extraction rules."
echo "$MANIFEST_DUMP" | grep -E 'android:windowSoftInputMode\(0x[0-9a-f]+\)=(\(type 0x11\))?(0x0*10|16)\b' || fail "the activity does not resize above the keyboard."
"$BUILD_TOOLS/aapt2" dump resources "$OUTPUT" | grep -m1 'xml/data_extraction_rules' || fail "the data extraction rules are not in the package."

say "Checking that the package carries the dictation plugin"
PLUGIN_FOUND="$(unzip -p "$OUTPUT" 'classes*.dex' | grep -a -c -F 'Lnet/e_xode/drover/DictationPlugin;' || true)"
[ "$PLUGIN_FOUND" -gt 0 ] || fail "the package does not carry the dictation plugin: it would not start."

say "Checking the permissions of the package"
BADGING="$("$BUILD_TOOLS/aapt2" dump badging "$OUTPUT")"
EXPECTED_PERMISSIONS="android.permission.INTERNET
android.permission.RECORD_AUDIO
android.permission.USE_BIOMETRIC
android.permission.USE_FINGERPRINT
$PACKAGE.DYNAMIC_RECEIVER_NOT_EXPORTED_PERMISSION"
FOUND_PERMISSIONS="$(sed -n "s/^uses-permission[^:]*: name='\([^']*\)'.*/\1/p" <<< "$BADGING" | LC_ALL=C sort -u)"
[ "$FOUND_PERMISSIONS" = "$EXPECTED_PERMISSIONS" ] || { echo "$FOUND_PERMISSIONS" >&2; fail "the package does not ask for exactly the expected permissions."; }
grep -q "^package: name='$PACKAGE' " <<< "$BADGING" || fail "the package is not named $PACKAGE."
grep -q "uses-feature-not-required: name='android.hardware.microphone'" <<< "$BADGING" || fail "the microphone is not optional."
grep -q 'android.speech.RecognitionService' <<< "$MANIFEST_DUMP" || fail "the package cannot see the speech service."

say "Checking that the package carries the keyword detector"
PACKED="$(unzip -Z1 "$OUTPUT")"
for library in libvosk.so libjnidispatch.so; do
  grep -qE "^lib/[^/]+/$library\$" <<< "$PACKED" || fail "the package does not carry $library."
done
[ "$(unzip -p "$OUTPUT" assets/keyword-model.zip | sha256sum | cut -d' ' -f1)" = "$(sha256sum < "$DETECTOR_DIR/keyword-model.zip" | cut -d' ' -f1)" ] \
  || fail "the package does not carry the pinned keyword model."
for class in 'Lorg/vosk/LibVosk;' 'Lcom/sun/jna/Pointer;'; do
  [ "$(unzip -p "$OUTPUT" 'classes*.dex' | grep -a -c -F "$class" || true)" -gt 0 ] || fail "the package has lost the class $class."
done

say "Checking that the package targets Android API $TARGET_SDK"
"$BUILD_TOOLS/aapt2" dump badging "$OUTPUT" | grep -x "targetSdkVersion:'$TARGET_SDK'" || fail "the package does not target API $TARGET_SDK."

if carries_windows_engine; then
  say "Checking that the package carries the Windows session engine"
  CARRIED="$(mktemp -d)"
  unzip -q -o "$OUTPUT" 'lib/*/libdrover_lib.so' -d "$CARRIED"
  LIBRARY="$(find "$CARRIED/lib" -name libdrover_lib.so | head -1)"
  [ -n "$LIBRARY" ] || fail "the package holds no libdrover_lib.so."
  require_windows_engine_in "$LIBRARY"
  rm -rf "$CARRIED"
fi

write_checksums android
git -C "$ROOT" diff --quiet -- Cargo.lock || fail "the build changed Cargo.lock."

if [ "${DROVER_KEEP_TARGET:-0}" != "1" ]; then
  say "Removing the build directories"
  rm -rf "${CARGO_TARGET_DIR:-$ROOT/target}/$RUST_TARGET" src-tauri/gen/android/app/build src-tauri/gen/android/.gradle
  remove_engine_build
fi
report_disk
