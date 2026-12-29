#!/usr/bin/env bash
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"

[ "$#" = 4 ] || fail "usage: $0 <version> <SHA-256 of the .deb> <SHA-256 of LICENSE> <folder to write PKGBUILD and .SRCINFO into>"
VERSION="$1"
DEB_SHA256="$2"
LICENCE_SHA256="$3"
OUTPUT="$4"
SITE=https://github.com/e-xode/drover
DESCRIPTION='Coding agents on your machines, from one window'
KEYCHAIN='org.freedesktop.secrets: keep the keys in the system keychain'

[[ "$VERSION" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || fail "version $VERSION is not of the form X.Y.Z."
[[ "$DEB_SHA256" =~ ^[0-9a-f]{64}$ ]] || fail "the checksum of the .deb is not a SHA-256."
[[ "$LICENCE_SHA256" =~ ^[0-9a-f]{64}$ ]] || fail "the checksum of LICENSE is not a SHA-256."
mkdir -p "$OUTPUT"

cat > "$OUTPUT/PKGBUILD" <<PKGBUILD
# Maintainer: E-XODE <$SITE/issues>
pkgname=drover-bin
pkgver=$VERSION
pkgrel=1
pkgdesc='$DESCRIPTION'
arch=('x86_64')
url='$SITE'
license=('MIT')
depends=('webkit2gtk-4.1' 'gtk3')
optdepends=('$KEYCHAIN')
provides=('drover')
conflicts=('drover')
options=('!strip' '!debug')
source=("$SITE/releases/download/v\${pkgver}/Drover_\${pkgver}_amd64.deb"
        "LICENSE-\${pkgver}::https://raw.githubusercontent.com/e-xode/drover/v\${pkgver}/LICENSE")
sha256sums=('$DEB_SHA256'
            '$LICENCE_SHA256')

package() {
  bsdtar -xf "\${srcdir}/data.tar.gz" -C "\${pkgdir}"
  install -Dm644 "\${srcdir}/LICENSE-\${pkgver}" "\${pkgdir}/usr/share/licenses/\${pkgname}/LICENSE"
}
PKGBUILD

{
  printf 'pkgbase = drover-bin\n'
  printf '\t%s\n' \
    "pkgdesc = $DESCRIPTION" \
    "pkgver = $VERSION" \
    "pkgrel = 1" \
    "url = $SITE" \
    "arch = x86_64" \
    "license = MIT" \
    "depends = webkit2gtk-4.1" \
    "depends = gtk3" \
    "optdepends = $KEYCHAIN" \
    "provides = drover" \
    "conflicts = drover" \
    "options = !strip" \
    "options = !debug" \
    "source = $SITE/releases/download/v$VERSION/Drover_${VERSION}_amd64.deb" \
    "source = LICENSE-$VERSION::https://raw.githubusercontent.com/e-xode/drover/v$VERSION/LICENSE" \
    "sha256sums = $DEB_SHA256" \
    "sha256sums = $LICENCE_SHA256"
  printf '\npkgname = drover-bin\n'
} > "$OUTPUT/.SRCINFO"
