# Installing Drover

## Platforms

| | Package | State |
| --- | --- | --- |
| Windows | installer | Tried, except what 0.10.0 adds there: this computer and a Windows PC over SSH. Released installers are code-signed. |
| Linux | `.deb`, `.AppImage`, `.rpm` | Built; little tried so far. |
| Android | `.apk` (arm64) | An early version was built; not yet tried on a phone. Keys open with the phone's screen lock (Android 11 or later). |

There is no macOS version.

## Download

Each version, from 0.10.1 on, is published on the
[releases page](https://github.com/e-xode/drover/releases) with these files:

| File | For |
| --- | --- |
| `Drover_<version>_x64-setup.exe` | Windows x86_64, installer signed by E-XODE |
| `Drover_<version>_amd64.deb` | Debian, Ubuntu and their relatives, x86_64, not signed |
| `Drover-<version>-1.x86_64.rpm` | Fedora and its relatives, x86_64, not signed |
| `Drover_<version>_amd64.AppImage` | other x86_64 Linux systems, not signed |
| `SHA256SUMS-windows`, `SHA256SUMS-linux` | the SHA-256 of the files above |

- **AppImage**: make the file executable before starting it,
  `chmod +x Drover_<version>_amd64.AppImage`.
- **rpm**: `sudo dnf install ./Drover-<version>-1.x86_64.rpm`.
- **Android** is not in the releases: [build the package](building.md) yourself.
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
  `.deb`, the `.rpm` and the AppImage carry no signature: their checksum is all there is to check.
