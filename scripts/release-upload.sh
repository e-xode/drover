#!/usr/bin/env bash
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"

need gh "Install the GitHub CLI."
TAG="v$(app_version)"
REPO="${DROVER_REPO:-e-xode/drover}"

gh release view "$TAG" -R "$REPO" --json isDraft -q .isDraft | grep -qx true \
  || fail "no draft release $TAG on $REPO. The tag workflow creates it; never upload to a published release."

for platform in linux android; do
  [ -d "$ARTIFACTS/$platform" ] || continue
  for file in "$ARTIFACTS/$platform"/*; do
    case "$file" in
      *-testkey.apk) echo "skipped (test key): $file" ;;
      */SHA256SUMS) cp "$file" "$ARTIFACTS/SHA256SUMS-$platform" && gh release upload "$TAG" -R "$REPO" --clobber "$ARTIFACTS/SHA256SUMS-$platform" ;;
      *) gh release upload "$TAG" -R "$REPO" --clobber "$file" ;;
    esac
  done
done
gh release view "$TAG" -R "$REPO" --json isDraft,assets -q '{draft: .isDraft, assets: [.assets[].name]}'
