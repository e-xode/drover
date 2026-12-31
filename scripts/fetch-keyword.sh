#!/usr/bin/env bash
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"

DETECTOR_DIR="${1:-${CARGO_TARGET_DIR:-$ROOT/target}/keyword}"

fetch() {
  local name="$1" expected="$2" address="$3"
  local file="$DETECTOR_DIR/$name"
  if [ -f "$file" ] && [ "$(sha256sum -- "$file" | cut -d' ' -f1)" = "$expected" ]; then
    return 0
  fi
  rm -f -- "$file" "$file.part"
  curl --fail --silent --show-error --location --proto '=https' --retry 5 --retry-all-errors --connect-timeout 30 --max-time 600 --output "$file.part" "$address"
  [ "$(sha256sum -- "$file.part" | cut -d' ' -f1)" = "$expected" ] || fail "$name does not have its pinned SHA-256."
  mv -- "$file.part" "$file"
}

need curl "It downloads the keyword detector."
mkdir -p "$DETECTOR_DIR"
say "Fetching the keyword detector and its French model"
fetch vosk-android.aar ab2f8b91ac8051561aa325546b35fed9a68b36b8121bac5c6fb927525c4adfad \
  https://repo1.maven.org/maven2/com/alphacephei/vosk-android/0.3.75/vosk-android-0.3.75.aar
fetch jna.aar 7f053e3ec99e14dd71259c82c1c8a02738d64a13c31226b2acc170f3060951e0 \
  https://repo1.maven.org/maven2/net/java/dev/jna/jna/5.18.1/jna-5.18.1.aar
fetch keyword-model.zip cabf6180e177eb9b3a9a9d43a437bd5e549f3a7d09525e5d69a3fed787be12ad \
  https://alphacephei.com/vosk/models/vosk-model-small-fr-0.22.zip
