#!/usr/bin/env bash
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"

KEYSTORE="${DROVER_ANDROID_KEYSTORE:-$HOME/.config/drover/android-release.jks}"
PASSWORD_FILE="${DROVER_ANDROID_KEYSTORE_PASSWORD_FILE:-$HOME/.config/drover/android-release.password}"
KEY_ALIAS="${DROVER_ANDROID_KEY_ALIAS:-drover}"

need openssl "Install openssl."
[ ! -e "$KEYSTORE" ] || fail "$KEYSTORE already exists. Replacing it would force every phone to reinstall the application."
[ ! -e "$PASSWORD_FILE" ] || fail "$PASSWORD_FILE exists without its keystore: nothing is created over it."

umask 077
mkdir -p "$(dirname "$KEYSTORE")" "$(dirname "$PASSWORD_FILE")"
head -c 32 /dev/urandom | base64 | tr -d '\n' > "$PASSWORD_FILE"
openssl req -x509 -newkey rsa:4096 -sha256 -days 10000 -noenc -subj "/CN=Drover/O=E-XODE" -keyout /dev/stdout -out /dev/stdout 2>/dev/null \
  | openssl pkcs12 -export -name "$KEY_ALIAS" -passout "file:$PASSWORD_FILE" -out "$KEYSTORE"
[ -s "$KEYSTORE" ] || fail "no keystore was written."
say "Release key created at $KEYSTORE. Back it up: without it, updates cannot be installed over the current application."
