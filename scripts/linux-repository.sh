#!/usr/bin/env bash
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"

[ "$#" = 2 ] || fail "usage: $0 <folder of .deb and .rpm files> <folder to write the site into>"
PACKAGES="$(cd "$1" && pwd)"
SITE="$2"
URL="${DROVER_REPOSITORY_URL:-https://e-xode.github.io/drover}"
PUBLIC_KEY="${DROVER_REPOSITORY_PUBLIC_KEY:-$ROOT/packaging/linux/drover-archive-key.asc}"
KEY="${DROVER_REPOSITORY_KEY_FINGERPRINT:-}"

need gpg "Install gnupg."
need dpkg-deb "Install dpkg."
need apt-ftparchive "Install apt-utils."
need createrepo_c "Install createrepo-c."
need rpmsign "Install rpm."
need bsdtar "Install libarchive-tools."
need zstd "Install zstd."

fingerprints_of() {
  gpg --batch --with-colons --show-keys "$1" | awk -F: '$1 == "pub" { primary = 1 } $1 == "fpr" && primary { print $10; primary = 0 }'
}

[[ "$KEY" =~ ^[0-9A-F]{40}$ ]] || fail "DROVER_REPOSITORY_KEY_FINGERPRINT must be the 40 hexadecimal characters of the signing key."
[[ "$URL" =~ ^https?://[A-Za-z0-9./_:-]+$ ]] || fail "DROVER_REPOSITORY_URL must be an http or https address without a query."
[ -f "$PUBLIC_KEY" ] || fail "$PUBLIC_KEY is missing: scripts/linux-repository-key.sh writes it."
[ "$(fingerprints_of "$PUBLIC_KEY")" = "$KEY" ] || fail "$PUBLIC_KEY is not the key $KEY alone."
gpg --batch --list-secret-keys "$KEY" >/dev/null 2>&1 || fail "the key $KEY is not in the keyring: nothing is signed."
[ ! -e "$SITE" ] || [ -z "$(ls -A "$SITE")" ] || fail "$SITE is not empty."
mkdir -p "$SITE"
SITE="$(cd "$SITE" && pwd)"

shopt -s nullglob
debs=("$PACKAGES"/*.deb)
rpms=("$PACKAGES"/*.rpm)
[ "${#debs[@]}" -gt 0 ] && [ "${#rpms[@]}" -gt 0 ] || fail "$PACKAGES must hold at least one .deb and one .rpm."

sign() {
  gpg --batch --yes --local-user "$KEY" --digest-algo SHA512 "$@"
}

say "apt repository"
POOL="$SITE/apt/pool/main/d/drover"
DIST="$SITE/apt/dists/stable"
mkdir -p "$POOL" "$DIST/main/binary-amd64"
for deb in "${debs[@]}"; do
  [ "$(dpkg-deb -f "$deb" Package Architecture | cut -d' ' -f2 | paste -sd' ')" = "drover amd64" ] || fail "$deb is not drover for amd64."
  cp -- "$deb" "$POOL/"
done
(cd "$SITE/apt" && apt-ftparchive --arch amd64 packages pool > dists/stable/main/binary-amd64/Packages)
gzip --keep --no-name -9 "$DIST/main/binary-amd64/Packages"
apt-ftparchive \
  -o APT::FTPArchive::Release::Origin=Drover \
  -o APT::FTPArchive::Release::Label=Drover \
  -o APT::FTPArchive::Release::Suite=stable \
  -o APT::FTPArchive::Release::Codename=stable \
  -o APT::FTPArchive::Release::Architectures=amd64 \
  -o APT::FTPArchive::Release::Components=main \
  release "$DIST" > "$SITE/Release"
mv "$SITE/Release" "$DIST/Release"
sign --clearsign --output "$DIST/InRelease" "$DIST/Release"
sign --armor --detach-sign --output "$DIST/Release.gpg" "$DIST/Release"

say "dnf repository"
mkdir -p "$SITE/rpm"
for rpm in "${rpms[@]}"; do
  [ "$(rpm -qp --nosignature --qf '%{NAME} %{ARCH}' "$rpm")" = "drover x86_64" ] || fail "$rpm is not drover for x86_64."
  cp -- "$rpm" "$SITE/rpm/"
  rpmsign --addsign --define "__gpg $(command -v gpg)" --define "_gpg_name $KEY" --define "_gpg_digest_algo sha512" "$SITE/rpm/$(basename "$rpm")" >/dev/null
done
createrepo_c --quiet --no-database "$SITE/rpm"
sign --armor --detach-sign --output "$SITE/rpm/repodata/repomd.xml.asc" "$SITE/rpm/repodata/repomd.xml"

say "pacman repository"
NEWEST="$(printf '%s\n' "${debs[@]}" | sort -V | tail -1)"
VERSION="$(dpkg-deb -f "$NEWEST" Version)"
[[ "$VERSION" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || fail "$NEWEST has no version of the form X.Y.Z."
DESCRIPTION="$(dpkg-deb -f "$NEWEST" Description | head -1)"
PACKAGE="drover-bin-$VERSION-1-x86_64.pkg.tar.zst"
BUILT="$(stat -c %Y "$NEWEST")"
STAGE="$(mktemp -d)"
mkdir -p "$SITE/arch" "$STAGE/root" "$STAGE/db/drover-bin-$VERSION-1"
dpkg-deb --fsys-tarfile "$NEWEST" | tar -x -C "$STAGE/root" --no-same-owner
install -Dm644 "$ROOT/LICENSE" "$STAGE/root/usr/share/licenses/drover-bin/LICENSE"
INSTALLED="$(find "$STAGE/root" -type f -printf '%s\n' | awk '{ total += $1 } END { print total }')"
cat > "$STAGE/root/.PKGINFO" <<PKGINFO
pkgname = drover-bin
pkgbase = drover-bin
pkgver = $VERSION-1
pkgdesc = $DESCRIPTION
url = https://github.com/e-xode/drover
builddate = $BUILT
packager = Drover release <https://github.com/e-xode/drover>
size = $INSTALLED
arch = x86_64
license = MIT
conflict = drover
provides = drover
depend = webkit2gtk-4.1
depend = gtk3
optdepend = org.freedesktop.secrets: keep the keys in the system keychain
PKGINFO
(
  cd "$STAGE/root"
  LANG=C bsdtar -czf .MTREE --format=mtree --uid 0 --gid 0 \
    --options='!all,use-set,type,uid,gid,mode,time,size,md5,sha256,link' .PKGINFO usr
  LANG=C bsdtar --no-fflags --uid 0 --gid 0 --uname root --gname root -cf - .MTREE .PKGINFO usr
) | zstd -19 -T0 -q > "$SITE/arch/$PACKAGE"
sign --detach-sign --output "$SITE/arch/$PACKAGE.sig" "$SITE/arch/$PACKAGE"
printf '%%%s%%\n%s\n\n' \
  FILENAME "$PACKAGE" \
  NAME drover-bin \
  BASE drover-bin \
  VERSION "$VERSION-1" \
  DESC "$DESCRIPTION" \
  CSIZE "$(stat -c %s "$SITE/arch/$PACKAGE")" \
  ISIZE "$INSTALLED" \
  SHA256SUM "$(sha256sum -- "$SITE/arch/$PACKAGE" | cut -d' ' -f1)" \
  URL https://github.com/e-xode/drover \
  LICENSE MIT \
  ARCH x86_64 \
  BUILDDATE "$BUILT" \
  PACKAGER "Drover release <https://github.com/e-xode/drover>" \
  PROVIDES drover \
  CONFLICTS drover \
  DEPENDS $'webkit2gtk-4.1\ngtk3' \
  OPTDEPENDS "org.freedesktop.secrets: keep the keys in the system keychain" \
  > "$STAGE/db/drover-bin-$VERSION-1/desc"
(cd "$STAGE/db" && LANG=C bsdtar -czf "$SITE/arch/drover.db" --uid 0 --gid 0 --uname root --gname root "drover-bin-$VERSION-1")
sign --detach-sign --output "$SITE/arch/drover.db.sig" "$SITE/arch/drover.db"
rm -rf "$STAGE"

say "Key, repository file and front page"
cp -- "$PUBLIC_KEY" "$SITE/drover.asc"
gpg --batch --yes --dearmor --output "$SITE/drover.gpg" "$PUBLIC_KEY"
touch "$SITE/.nojekyll"
cat > "$SITE/drover.repo" <<REPO
[drover]
name=Drover
baseurl=$URL/rpm
enabled=1
gpgcheck=1
repo_gpgcheck=1
gpgkey=$URL/drover.asc
REPO
cat > "$SITE/index.html" <<PAGE
<!doctype html>
<html lang="en">
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Drover packages for Linux</title>
<style>body{font:16px/1.5 system-ui,sans-serif;max-width:46rem;margin:3rem auto;padding:0 1rem}pre{background:#f3f3f3;padding:1rem;overflow:auto}</style>
<h1>Drover packages for Linux</h1>
<p>The apt and dnf repositories of <a href="https://github.com/e-xode/drover">Drover</a>, x86_64. They hold the packages of the <a href="https://github.com/e-xode/drover/releases">releases</a>, signed with the key <a href="drover.asc">drover.asc</a>:</p>
<pre>$(sed -E 's/.{4}/& /g; s/ $//' <<< "$KEY")</pre>
<h2>Debian, Ubuntu and their relatives</h2>
<pre>sudo install -d -m 0755 /etc/apt/keyrings
curl -fsSL $URL/drover.gpg | sudo tee /etc/apt/keyrings/drover.gpg > /dev/null
echo "deb [arch=amd64 signed-by=/etc/apt/keyrings/drover.gpg] $URL/apt stable main" | sudo tee /etc/apt/sources.list.d/drover.list
sudo apt update
sudo apt install drover</pre>
<h2>Fedora and its relatives</h2>
<pre>sudo curl -fsSLo /etc/yum.repos.d/drover.repo $URL/drover.repo
sudo dnf install drover</pre>
<h2>Arch Linux and its relatives</h2>
<p>This is Drover's own pacman repository, not the AUR.</p>
<pre>curl -fsSLO $URL/drover.asc
sudo pacman-key --add drover.asc
sudo pacman-key --lsign-key $KEY
printf '[drover]\nServer = $URL/arch\n' | sudo tee -a /etc/pacman.conf
sudo pacman -Sy drover-bin</pre>
PAGE

say "Reading the signatures back with the public key alone"
CHECK="$(mktemp -d)"
trap 'rm -rf "$CHECK"' EXIT
chmod 700 "$CHECK"
gpg --batch --quiet --homedir "$CHECK" --import "$SITE/drover.asc"
read_back() {
  gpg --batch --quiet --homedir "$CHECK" --trust-model always --verify "$@" 2>/dev/null || fail "the signature of $1 does not verify."
}
read_back "$DIST/InRelease"
read_back "$DIST/Release.gpg" "$DIST/Release"
read_back "$SITE/rpm/repodata/repomd.xml.asc" "$SITE/rpm/repodata/repomd.xml"
read_back "$SITE/arch/$PACKAGE.sig" "$SITE/arch/$PACKAGE"
read_back "$SITE/arch/drover.db.sig" "$SITE/arch/drover.db"
(cd "$SITE" && find . -type f | LC_ALL=C sort)
