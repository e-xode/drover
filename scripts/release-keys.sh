#!/usr/bin/env bash
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"

REPOSITORY="${DROVER_GITHUB_REPOSITORY:-e-xode/drover}"
KEYS="${DROVER_KEYS_DIR:-$HOME/.config/drover}"
LINUX_BACKUP="$KEYS/linux-repository-key.asc.gpg"
LINUX_PUBLIC_KEY="$ROOT/packaging/linux/drover-archive-key.asc"
LINUX_VALIDITY="${DROVER_REPOSITORY_KEY_VALIDITY:-5y}"
ANDROID_KEYSTORE="${DROVER_ANDROID_KEYSTORE:-$KEYS/android-release.jks}"
ANDROID_PASSWORD_FILE="${DROVER_ANDROID_KEYSTORE_PASSWORD_FILE:-$KEYS/android-release.password}"
AUR_KEY="$KEYS/aur-ssh-key"
AUR_PACKAGE=drover-bin
PASSPHRASE_LENGTH=12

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

ENVIRONMENTS="$(gh api --paginate "repos/$REPOSITORY/environments" -q '.environments[].name')" \
  || fail "the environments of $REPOSITORY could not be listed: nothing was created or changed."
VARIABLES="$(gh variable list -R "$REPOSITORY" --json name,value -q '.[] | [.name, .value] | @tsv')" \
  || fail "the variables of $REPOSITORY could not be listed: nothing was created or changed."

has_environment() {
  grep -qxF -- "$1" <<< "$ENVIRONMENTS"
}

variable() {
  awk -F'\t' -v name="$1" '$1 == name { print $2 }' <<< "$VARIABLES"
}

has_secret() {
  local names
  has_environment "$1" || return 1
  names="$(gh secret list -R "$REPOSITORY" --env "$1" --json name -q '.[].name')" \
    || fail "the secrets of the environment $1 could not be listed: nothing was created or changed."
  grep -qxF -- "$2" <<< "$names"
}

environment_for() {
  local name="$1" pattern="$2" kind="$3" custom rules
  if ! has_environment "$name"; then
    gh api -X PUT "repos/$REPOSITORY/environments/$name" --input - >/dev/null \
      <<< '{"deployment_branch_policy":{"protected_branches":false,"custom_branch_policies":true}}'
    ENVIRONMENTS="$ENVIRONMENTS"$'\n'"$name"
  fi
  custom="$(gh api "repos/$REPOSITORY/environments/$name" -q '.deployment_branch_policy.custom_branch_policies')" \
    || fail "the environment $name could not be read."
  [ "$custom" = "true" ] || fail "the environment $name does not limit the branches and tags that may use it: nothing was stored in it."
  rules="$(gh api "repos/$REPOSITORY/environments/$name/deployment-branch-policies" -q '.branch_policies[] | [.name, .type] | @tsv')" \
    || fail "the rules of the environment $name could not be read."
  if [ -z "$rules" ]; then
    gh api -X POST "repos/$REPOSITORY/environments/$name/deployment-branch-policies" -f "name=$pattern" -f "type=$kind" >/dev/null
    rules="$pattern"$'\t'"$kind"
  fi
  [ "$rules" = "$pattern"$'\t'"$kind" ] || fail "the environment $name allows something else than the $kind $pattern: nothing was stored in it."
}

immutable_releases() {
  local enabled
  enabled="$(gh api "repos/$REPOSITORY/immutable-releases" -q .enabled)" \
    || fail "whether the releases of $REPOSITORY are immutable could not be read."
  [ "$enabled" = "true" ] || gh api -X PUT "repos/$REPOSITORY/immutable-releases" >/dev/null
}

read_passphrase() {
  local prompt="$1" answer
  if [ -n "${DROVER_PASSPHRASE_FD:-}" ]; then
    IFS= read -r answer <&"$DROVER_PASSPHRASE_FD" || fail "no passphrase on the descriptor $DROVER_PASSPHRASE_FD."
  else
    [ -r /dev/tty ] || fail "no terminal to type the passphrase of the backup in."
    IFS= read -r -s -p "$prompt" answer < /dev/tty
    printf '\n' > /dev/tty
  fi
  REPLY="$answer"
}

primary_fingerprints() {
  awk -F: -v kind="$1" '$1 == kind { primary = 1 } $1 == "fpr" && primary { print $10; primary = 0 }'
}

with_passphrase() {
  gpg --batch --quiet --pinentry-mode loopback --passphrase-fd 3 "$@" 3< <(printf '%s' "$PASSPHRASE")
}

linux_key() {
  need gpg "Install gnupg."
  local keyring fingerprint pages known again
  known="$(variable LINUX_REPOSITORY_KEY_FINGERPRINT)"
  keyring="$(mktemp -d "${XDG_RUNTIME_DIR:-/dev/shm}/drover-keyring.XXXXXX")"
  trap "GNUPGHOME='$keyring' gpgconf --kill all >/dev/null 2>&1 || true; rm -rf '$keyring'" EXIT
  export GNUPGHOME="$keyring"

  if [ -e "$LINUX_BACKUP" ]; then
    say "Linux repository: using the key already kept at $LINUX_BACKUP"
    read_passphrase "Passphrase of that backup: "
    PASSPHRASE="$REPLY"
    with_passphrase --decrypt "$LINUX_BACKUP" 2>/dev/null | gpg --batch --quiet --import 2>/dev/null \
      || fail "$LINUX_BACKUP could not be opened with that passphrase."
  else
    ! has_secret linux-repository LINUX_REPOSITORY_KEY || fail "$REPOSITORY already holds LINUX_REPOSITORY_KEY and $LINUX_BACKUP is missing. A new key would be refused by every computer that trusts the current one: put the backup back, or delete the secret yourself first."
    [ -z "$known" ] || fail "$REPOSITORY already names the key $known and $LINUX_BACKUP is missing: a new key would replace the one users trust."
    [ ! -e "$LINUX_PUBLIC_KEY" ] || fail "$LINUX_PUBLIC_KEY exists and $LINUX_BACKUP is missing: a new key would replace the one users trust."
    say "Linux repository: creating the signing key"
    read_passphrase "Choose a passphrase for the backup of this key ($PASSPHRASE_LENGTH characters or more): "
    PASSPHRASE="$REPLY"
    [ "${#PASSPHRASE}" -ge "$PASSPHRASE_LENGTH" ] || fail "the passphrase is shorter than $PASSPHRASE_LENGTH characters: nothing was created."
    read_passphrase "The same passphrase again: "
    again="$REPLY"
    [ "$again" = "$PASSPHRASE" ] || fail "the two passphrases differ: nothing was created."
    gpg --batch --quiet --pinentry-mode loopback --passphrase '' \
      --quick-generate-key "Drover Linux packages (https://github.com/e-xode/drover)" rsa4096 sign "$LINUX_VALIDITY" 2>/dev/null
  fi

  fingerprint="$(gpg --batch --with-colons --list-secret-keys | primary_fingerprints sec)"
  [[ "$fingerprint" =~ ^[0-9A-F]{40}$ ]] || fail "expected one signing key, found: ${fingerprint:-none}."
  [ -z "$known" ] || [ "$known" = "$fingerprint" ] || fail "$REPOSITORY names the key $known, and $LINUX_BACKUP holds $fingerprint: nothing was changed."
  if [ -e "$LINUX_PUBLIC_KEY" ]; then
    [ "$(gpg --batch --with-colons --show-keys "$LINUX_PUBLIC_KEY" | primary_fingerprints pub)" = "$fingerprint" ] \
      || fail "$LINUX_PUBLIC_KEY is another key than the one of $LINUX_BACKUP."
  fi
  if [ ! -e "$LINUX_BACKUP" ]; then
    gpg --batch --quiet --pinentry-mode loopback --passphrase '' --armor --export-secret-keys "$fingerprint" \
      | with_passphrase --symmetric --cipher-algo AES256 --s2k-digest-algo SHA512 --output "$LINUX_BACKUP"
    chmod 600 "$LINUX_BACKUP"
    [ "$(with_passphrase --decrypt "$LINUX_BACKUP" 2>/dev/null | gpg --batch --with-colons --show-keys 2>/dev/null | primary_fingerprints sec)" = "$fingerprint" ] \
      || fail "the backup $LINUX_BACKUP does not open again: remove it and start over. Nothing was sent to GitHub."
  fi
  (umask 022; gpg --batch --quiet --yes --armor --output "$LINUX_PUBLIC_KEY" --export "$fingerprint")

  immutable_releases
  environment_for linux-repository main branch
  gpg --batch --quiet --pinentry-mode loopback --passphrase '' --armor --export-secret-keys "$fingerprint" \
    | gh secret set LINUX_REPOSITORY_KEY -R "$REPOSITORY" --env linux-repository

  if pages="$(gh api "repos/$REPOSITORY/pages" -q .build_type 2>/dev/null)"; then
    [ "$pages" = "workflow" ] || fail "GitHub Pages of $REPOSITORY already publishes a branch. Nothing was changed there: switch it to GitHub Actions yourself if that site may be replaced."
  else
    gh api -X POST "repos/$REPOSITORY/pages" -f build_type=workflow >/dev/null
  fi
  gh variable set LINUX_REPOSITORY_KEY_FINGERPRINT -R "$REPOSITORY" --body "$fingerprint"
  LINUX_DONE="key $fingerprint, backup $LINUX_BACKUP (opens with your passphrase only), public key $LINUX_PUBLIC_KEY (to commit), GitHub Pages on"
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
  local certificate known
  known="$(variable ANDROID_RELEASE_CERTIFICATE_SHA256)"
  if [ -e "$ANDROID_KEYSTORE" ]; then
    say "Android: using the key already kept at $ANDROID_KEYSTORE"
  else
    ! has_secret android-release ANDROID_RELEASE_KEYSTORE || fail "$REPOSITORY already holds ANDROID_RELEASE_KEYSTORE and $ANDROID_KEYSTORE is missing. A new key could not update the applications signed by the current one: put the keystore back, or delete the secret yourself first."
    [ -z "$known" ] || fail "$REPOSITORY already names the certificate $known and $ANDROID_KEYSTORE is missing: a new key could not update the applications signed by the current one."
    DROVER_ANDROID_KEYSTORE="$ANDROID_KEYSTORE" DROVER_ANDROID_KEYSTORE_PASSWORD_FILE="$ANDROID_PASSWORD_FILE" \
      "$ROOT/scripts/android-keystore.sh"
  fi
  [ -f "$ANDROID_PASSWORD_FILE" ] || fail "$ANDROID_PASSWORD_FILE is missing."
  certificate="$(android_certificate)"
  [[ "$certificate" =~ ^[0-9a-f]{64}$ ]] || fail "the certificate of $ANDROID_KEYSTORE could not be read (a keystore in Java's own format needs keytool on the PATH)."
  [ -z "$known" ] || [ "$known" = "$certificate" ] || fail "$REPOSITORY names the certificate $known, and $ANDROID_KEYSTORE holds $certificate: nothing was changed. Releases signed by one cannot be updated by the other."

  immutable_releases
  environment_for android-release 'v*' tag
  base64 -w0 "$ANDROID_KEYSTORE" | gh secret set ANDROID_RELEASE_KEYSTORE -R "$REPOSITORY" --env android-release
  gh secret set ANDROID_RELEASE_KEYSTORE_PASSWORD -R "$REPOSITORY" --env android-release < "$ANDROID_PASSWORD_FILE"
  gh variable set ANDROID_RELEASE_CERTIFICATE_SHA256 -R "$REPOSITORY" --body "$certificate"
  ANDROID_DONE="certificate SHA-256 $certificate, keystore $ANDROID_KEYSTORE"
}

aur_key() {
  need ssh-keygen "Install the OpenSSH client."
  if [ -e "$AUR_KEY" ]; then
    say "AUR: using the key already kept at $AUR_KEY"
  else
    ! has_secret aur AUR_SSH_KEY || fail "$REPOSITORY already holds AUR_SSH_KEY and $AUR_KEY is missing: delete the secret yourself first, then paste the new public key in the AUR account."
    say "AUR: creating the SSH key that publishes $AUR_PACKAGE"
    ssh-keygen -q -t ed25519 -N '' -C "drover release to the AUR" -f "$AUR_KEY"
  fi
  [ -f "$AUR_KEY.pub" ] || ssh-keygen -y -f "$AUR_KEY" > "$AUR_KEY.pub"
  immutable_releases
  environment_for aur main branch
  gh secret set AUR_SSH_KEY -R "$REPOSITORY" --env aur < "$AUR_KEY"
  gh variable set AUR_PACKAGE -R "$REPOSITORY" --body "$AUR_PACKAGE"
  AUR_DONE="$(cat "$AUR_KEY.pub")"
}

PASSPHRASE=""
LINUX_DONE=""
ANDROID_DONE=""
AUR_DONE=""
for part in "${PARTS[@]}"; do
  "${part}_key"
done

say "Done for $REPOSITORY."
[ -z "$LINUX_DONE" ] || printf 'Linux repository: %s.\n' "$LINUX_DONE"
[ -z "$ANDROID_DONE" ] || printf 'Android: %s.\n' "$ANDROID_DONE"
[ -z "$AUR_DONE" ] || printf 'AUR: paste this public key in the "SSH Public Key" field of My Account on aur.archlinux.org:\n%s\n' "$AUR_DONE"
printf '\n%s\n' \
  "These keys exist in two places only: the secrets of GitHub, which cannot be read back, and the folder $KEYS on this server." \
  "Copy that whole folder to a place outside this server now: if the server is lost without a copy, the Linux repositories need a new key that every user must accept again, and the Android application can never be updated in place."
