#!/usr/bin/env bash
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"

KEYSTORE="${DROVER_ANDROID_KEYSTORE:-$HOME/.config/drover/android-release.jks}"
PASSWORD_FILE="${DROVER_ANDROID_KEYSTORE_PASSWORD_FILE:-$HOME/.config/drover/android-release.password}"

[ -n "${JAVA_HOME:-}" ] || fail "JAVA_HOME is not set."
[ ! -e "$KEYSTORE" ] || fail "$KEYSTORE already exists. Replacing it would force every phone to reinstall the application."

umask 077
mkdir -p "$(dirname "$KEYSTORE")"
head -c 32 /dev/urandom | base64 | tr -d '\n' > "$PASSWORD_FILE"
"$JAVA_HOME/bin/keytool" -genkeypair -keystore "$KEYSTORE" -storepass:file "$PASSWORD_FILE" -keypass:file "$PASSWORD_FILE" \
  -alias "${DROVER_ANDROID_KEY_ALIAS:-drover}" -keyalg RSA -keysize 4096 -validity 10000 -dname "CN=Drover"
say "Release key created at $KEYSTORE. Back it up: without it, updates cannot be installed over the current application."
