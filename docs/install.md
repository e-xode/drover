# Installing Drover

## Platforms

| | Package | State |
| --- | --- | --- |
| Windows | installer | Tried, except what 0.10.0 adds there: this computer and a Windows PC over SSH. Released installers are code-signed. |
| Linux | `.deb`, `.rpm`; from 0.16.0, repositories for apt, dnf and pacman | Built; little tried so far. |
| Android | `.apk` (arm64), in the releases from 0.16.0 | An early version was built; not yet tried on a phone. Uses a single key, created in the application. |

There is no macOS version.

## Download

Each version, from 0.10.1 on, is published on the
[releases page](https://github.com/e-xode/drover/releases) with these files:

| File | For |
| --- | --- |
| `Drover_<version>_x64-setup.exe` | Windows x86_64, installer signed by E-XODE |
| `Drover_<version>_amd64.deb` | Debian, Ubuntu and their relatives, x86_64 |
| `Drover-<version>-1.x86_64.rpm` | Fedora and its relatives, x86_64 |
| `Drover_<version>_arm64.apk` | Android, arm64, from 0.16.0, signed with Drover's release key |
| `SHA256SUMS-windows`, `SHA256SUMS-linux`, `SHA256SUMS-android` | the SHA-256 of the files above |

- **deb**: `sudo apt install ./Drover_<version>_amd64.deb`.
- **rpm**: `sudo dnf install ./Drover-<version>-1.x86_64.rpm`.
- **AppImage**: releases up to 0.15.0 carry one; later ones do not. Use a package or a repository
  below.
- **Android**: open the `.apk` on the phone and allow the installation from that source. A
  package of 0.15.0 or earlier was signed with a throw-away test key: Android refuses to install
  a release over it. Uninstall it first, which erases Drover's data on the phone, its key
  included: the machines then have to accept the new key.
- **To check a download**, put the checksum file in the same folder. On Linux, a line ending in
  `OK` for the file you took:

  ```bash
  sha256sum --check --ignore-missing SHA256SUMS-linux
  ```

  On Windows, in PowerShell, the value shown must be the one of `SHA256SUMS-windows`, whatever
  the case of its letters:

  ```powershell
  (Get-FileHash .\Drover_<version>_x64-setup.exe -Algorithm SHA256).Hash
  Get-Content .\SHA256SUMS-windows
  ```

  The checksums come from the same page as the files: they tell a damaged download, not a
  replaced release. The signature of the Windows installer names its publisher, E-XODE. The
  `.deb` and the `.rpm` of the releases page carry no signature: their checksum is all there is
  to check there. The repositories below are signed.

## Linux repositories: install once, then update with the system

> **Not live yet.** The commands of this section work once the repository is published at
> <https://e-xode.github.io/drover/>: that page then shows the fingerprint of the signing key. Until
> it answers, take the files of the releases page.

The repositories hold the packages of the last three releases, x86_64, and are rebuilt at each
release. Everything in them is signed with one key, `drover.asc`, also kept in the sources as
`packaging/linux/drover-archive-key.asc`: compare the two if you wish.

**Debian, Ubuntu, Mint and their relatives**

```bash
sudo install -d -m 0755 /etc/apt/keyrings
curl -fsSL https://e-xode.github.io/drover/drover.gpg | sudo tee /etc/apt/keyrings/drover.gpg > /dev/null
echo "deb [arch=amd64 signed-by=/etc/apt/keyrings/drover.gpg] https://e-xode.github.io/drover/apt stable main" | sudo tee /etc/apt/sources.list.d/drover.list
sudo apt update
sudo apt install drover
```

**Fedora and its relatives**

```bash
sudo curl -fsSLo /etc/yum.repos.d/drover.repo https://e-xode.github.io/drover/drover.repo
sudo dnf install drover
```

The packages there are the ones of the release, with a signature added; `dnf` checks it and the
signature of the repository.

**Arch Linux and its relatives**

This is Drover's own pacman repository, not the AUR. Replace `<fingerprint>` by the one shown on
<https://e-xode.github.io/drover/>:

```bash
curl -fsSLO https://e-xode.github.io/drover/drover.asc
sudo pacman-key --add drover.asc
sudo pacman-key --lsign-key <fingerprint>
printf '[drover]\nServer = https://e-xode.github.io/drover/arch\n' | sudo tee -a /etc/pacman.conf
sudo pacman -Sy drover-bin
```

The package `drover-bin` holds the files of the `.deb`, unchanged, and the licence.

**AUR.** Drover is not in the AUR yet: the registration of new AUR accounts was closed when this
was written (2026-12-29). The recipe that will be published there is on the same site, and builds
the same package from the `.deb` of the release:

```bash
mkdir drover-bin && cd drover-bin
curl -fsSLO https://e-xode.github.io/drover/aur/PKGBUILD
makepkg -si
```

Read a `PKGBUILD` before building it, as for any other.

**To remove the repository**: delete `/etc/apt/sources.list.d/drover.list` and
`/etc/apt/keyrings/drover.gpg`, or `/etc/yum.repos.d/drover.repo`, or the `[drover]` section of
`/etc/pacman.conf` (and `sudo pacman-key --delete <fingerprint>`).

Drover is not on Flathub or in the Snap Store: it starts your shell and your agents on this
computer, which the sandbox of both does not allow without an exception.
