#!/usr/bin/env bash
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"

REPOSITORY="${DROVER_GITHUB_REPOSITORY:-e-xode/drover}"
KEYS="${DROVER_KEYS_DIR:-$HOME/.config/drover}"
LINUX_BACKUP="$KEYS/linux-repository-key.asc"
LINUX_PUBLIC_KEY="$ROOT/packaging/linux/drover-archive-key.asc"
LINUX_VALIDITY="${DROVER_REPOSITORY_KEY_VALIDITY:-5y}"
ANDROID_KEYSTORE="${DROVER_ANDROID_KEYSTORE:-$KEYS/android-release.jks}"
ANDROID_PASSWORD_FILE="${DROVER_ANDROID_KEYSTORE_PASSWORD_FILE:-$KEYS/android-release.password}"
AUR_KEY="$KEYS/aur-ssh-key"
AUR_PACKAGE=drover-bin

PARTS=("$@")
[ "${#PARTS[@]}" -gt 0 ] || PARTS=(linux android)
for part in "${PARTS[@]}"; do
  case "$part" in
    linux|android|aur) ;;
    *) fail "usage: $0 [linux] [android] [aur] (linux and android when none is named)" ;;
  esac
done

need gh "Install the GitHub CLI and sign in as an administrator of $REPOSITORY."
gh auth status >/dev/null 2>&1 || fail "gh is not signed in."
umask 077
mkdir -p "$KEYS"
chmod 700 "$KEYS"

has_secret() {
  gh secret list -R "$REPOSITORY" --json name -q '.[].name' | grep -qx "$1"
}

primary_fingerprints() {
  awk -F: -v kind="$1" '$1 == kind { primary = 1 } $1 == "fpr" && primary { print $10; primary = 0 }'
}

linux_key() {
  need gpg "Install gnupg."
  local keyring fingerprint pages
  keyring="$(mktemp -d "${XDG_RUNTIME_DIR:-/dev/shm}/drover-keyring.XXXXXX")"
  trap "GNUPGHOME='$keyring' gpgconf --kill all >/dev/null 2>&1 || true; rm -rf '$keyring'" EXIT
  export GNUPGHOME="$keyring"

  if [ -e "$LINUX_BACKUP" ]; then
    say "Linux repository: using the key already kept at $LINUX_BACKUP"
    gpg --batch --quiet --import "$LINUX_BACKUP"
  else
    ! has_secret LINUX_REPOSITORY_KEY || fail "$REPOSITORY already holds LINUX_REPOSITORY_KEY and $LINUX_BACKUP is missing. A new key would be refused by every computer that trusts the current one: put the backup back, or delete the secret yourself first."
    [ ! -e "$LINUX_PUBLIC_KEY" ] || fail "$LINUX_PUBLIC_KEY exists and $LINUX_BACKUP is missing: a new key would replace the one users trust."
    say "Linux repository: creating the signing key"
    gpg --batch --quiet --pinentry-mode loopback --passphrase '' \
      --quick-generate-key "Drover Linux packages (https://github.com/e-xode/drover)" rsa4096 sign "$LINUX_VALIDITY"
  fi

  fingerprint="$(gpg --batch --with-colons --list-secret-keys | primary_fingerprints sec)"
  [[ "$fingerprint" =~ ^[0-9A-F]{40}$ ]] || fail "expected one signing key, found: ${fingerprint:-none}."
  if [ -e "$LINUX_PUBLIC_KEY" ]; then
    [ "$(gpg --batch --with-colons --show-keys "$LINUX_PUBLIC_KEY" | primary_fingerprints pub)" = "$fingerprint" ] \
      || fail "$LINUX_PUBLIC_KEY is another key than the one of $LINUX_BACKUP."
  fi
  if [ ! -e "$LINUX_BACKUP" ]; then
    gpg --batch --quiet --pinentry-mode loopback --passphrase '' --armor --output "$LINUX_BACKUP" --export-secret-keys "$fingerprint"
    chmod 600 "$LINUX_BACKUP"
  fi
  (umask 022; gpg --batch --quiet --yes --armor --output "$LINUX_PUBLIC_KEY" --export "$fingerprint")

  gpg --batch --quiet --pinentry-mode loopback --passphrase '' --armor --export-secret-keys "$fingerprint" \
    | gh secret set LINUX_REPOSITORY_KEY -R "$REPOSITORY"

  if pages="$(gh api "repos/$REPOSITORY/pages" -q .build_type 2>/dev/null)"; then
    [ "$pages" = "workflow" ] || fail "GitHub Pages of $REPOSITORY already publishes a branch. Nothing was changed there: switch it to GitHub Actions yourself if that site may be replaced."
  else
    gh api -X POST "repos/$REPOSITORY/pages" -f build_type=workflow >/dev/null
  fi
  gh variable set LINUX_REPOSITORY_KEY_FINGERPRINT -R "$REPOSITORY" --body "$fingerprint"
  LINUX_DONE="key $fingerprint, backup $LINUX_BACKUP, public key $LINUX_PUBLIC_KEY (to commit), GitHub Pages on"
}

android_certificate() {
  local certificate=""
  certificate="$(openssl pkcs12 -in "$ANDROID_KEYSTORE" -passin "file:$ANDROID_PASSWORD_FILE" -nokeys 2>/dev/null \
    | openssl x509 -noout -fingerprint -sha256 2>/dev/null | sed 's/^.*=//; s/://g')" || certificate=""
  if [ -z "$certificate" ] && command -v keytool >/dev/null 2>&1; then
    certificate="$(keytool -list -v -keystore "$ANDROID_KEYSTORE" -storepass:file "$ANDROID_PASSWORD_FILE" 2>/dev/null \
      | sed -n 's/^[[:space:]]*SHA256: //p' | head -1 | tr -d ':')" || certificate=""
  fi
  printf '%s' "$certificate" | tr 'A-F' 'a-f'
}

android_key() {
  need openssl "Install openssl."
  local certificate
  if [ -e "$ANDROID_KEYSTORE" ]; then
    say "Android: using the key already kept at $ANDROID_KEYSTORE"
  else
    ! has_secret ANDROID_RELEASE_KEYSTORE || fail "$REPOSITORY already holds ANDROID_RELEASE_KEYSTORE and $ANDROID_KEYSTORE is missing. A new key could not update the applications signed by the current one: put the keystore back, or delete the secret yourself first."
    DROVER_ANDROID_KEYSTORE="$ANDROID_KEYSTORE" DROVER_ANDROID_KEYSTORE_PASSWORD_FILE="$ANDROID_PASSWORD_FILE" \
      "$ROOT/scripts/android-keystore.sh"
  fi
  [ -f "$ANDROID_PASSWORD_FILE" ] || fail "$ANDROID_PASSWORD_FILE is missing."
  certificate="$(android_certificate)"
  [[ "$certificate" =~ ^[0-9a-f]{64}$ ]] || fail "the certificate of $ANDROID_KEYSTORE could not be read (a keystore in Java's own format needs keytool on the PATH)."

  base64 -w0 "$ANDROID_KEYSTORE" | gh secret set ANDROID_RELEASE_KEYSTORE -R "$REPOSITORY"
  gh secret set ANDROID_RELEASE_KEYSTORE_PASSWORD -R "$REPOSITORY" < "$ANDROID_PASSWORD_FILE"
  gh variable set ANDROID_RELEASE_CERTIFICATE_SHA256 -R "$REPOSITORY" --body "$certificate"
  ANDROID_DONE="certificate SHA-256 $certificate, keystore $ANDROID_KEYSTORE"
}

aur_key() {
  need ssh-keygen "Install the OpenSSH client."
  if [ -e "$AUR_KEY" ]; then
    say "AUR: using the key already kept at $AUR_KEY"
  else
    ! has_secret AUR_SSH_KEY || fail "$REPOSITORY already holds AUR_SSH_KEY and $AUR_KEY is missing: delete the secret yourself first, then paste the new public key in the AUR account."
    say "AUR: creating the SSH key that publishes $AUR_PACKAGE"
    ssh-keygen -q -t ed25519 -N '' -C "drover release to the AUR" -f "$AUR_KEY"
  fi
  [ -f "$AUR_KEY.pub" ] || ssh-keygen -y -f "$AUR_KEY" > "$AUR_KEY.pub"
  gh secret set AUR_SSH_KEY -R "$REPOSITORY" < "$AUR_KEY"
  gh variable set AUR_PACKAGE -R "$REPOSITORY" --body "$AUR_PACKAGE"
  AUR_DONE="$(cat "$AUR_KEY.pub")"
}

LINUX_DONE=""
ANDROID_DONE=""
AUR_DONE=""
for part in "${PARTS[@]}"; do
  "${part}_key"
done

say "Done for $REPOSITORY. Copy $KEYS somewhere safe outside this server."
[ -z "$LINUX_DONE" ] || printf 'Linux repository: %s.\n' "$LINUX_DONE"
[ -z "$ANDROID_DONE" ] || printf 'Android: %s.\n' "$ANDROID_DONE"
[ -z "$AUR_DONE" ] || printf 'AUR: paste this public key in the "SSH Public Key" field of My Account on aur.archlinux.org:\n%s\n' "$AUR_DONE"
