#!/usr/bin/env bash
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"

need gh "Install the GitHub CLI."
TAG="v$(app_version)"
REPO="${DROVER_REPO:-e-xode/drover}"

gh release view "$TAG" -R "$REPO" --json isDraft -q .isDraft | grep -qx true \
  || fail "no draft release $TAG on $REPO. The tag workflow creates it; never upload to a published release."

VERSION="$(app_version)"
STAGING="$(mktemp -d)"
trap 'rm -rf "$STAGING"' EXIT

for platform in linux android; do
  [ -f "$ARTIFACTS/$platform/SHA256SUMS" ] || continue
  (cd "$ARTIFACTS/$platform" && sha256sum --check --quiet SHA256SUMS) || fail "checksums of $platform do not match the files."
  : > "$STAGING/SHA256SUMS-$platform"
  while read -r sum name; do
    name="${name#\*}"
    case "$name" in
      *-testkey.*) echo "skipped (test key): $name"; continue ;;
      *.aab) echo "skipped (app bundle, for Google Play only): $name"; continue ;;
      *"$VERSION"*) ;;
      *) echo "skipped (not version $VERSION): $name"; continue ;;
    esac
    printf '%s  %s\n' "$sum" "$name" >> "$STAGING/SHA256SUMS-$platform"
    gh release upload "$TAG" -R "$REPO" --clobber "$ARTIFACTS/$platform/$name"
  done < "$ARTIFACTS/$platform/SHA256SUMS"
  if [ -s "$STAGING/SHA256SUMS-$platform" ]; then
    gh release upload "$TAG" -R "$REPO" --clobber "$STAGING/SHA256SUMS-$platform"
  fi
done

gh release view "$TAG" -R "$REPO" --json isDraft -q .isDraft | grep -qx true || fail "release $TAG is no longer a draft."
gh release view "$TAG" -R "$REPO" --json isDraft,assets -q '{draft: .isDraft, assets: [.assets[].name]}'
