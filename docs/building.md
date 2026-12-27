# Building

Linux and Android packages are built on the development server with the scripts of this
repository; the Windows installer is built by GitHub Actions. The scripts are the same everywhere:
CI calls them too.

| Target | Where | Command | Output |
| --- | --- | --- | --- |
| Linux (`.deb`, `.AppImage`) | development server | `./scripts/build-linux.sh` | `artifacts/linux/` |
| Android (`.apk`, arm64) | development server | `./scripts/build-android.sh` | `artifacts/android/` |
| Windows (NSIS `-setup.exe`) | GitHub Actions | workflow `installers` (tag `v*`, or by hand) | workflow artifact, draft release |

A version tag builds Windows and creates a **draft** GitHub Release; `./scripts/release-upload.sh`
adds the Linux and Android files built on the server.

## Shared server

The disk is shared with production image builds.

- `DROVER_BUILD_LOCK=<path of the server's shared lock file>` makes a build wait for that lock.
- A build refuses to start under `DROVER_MIN_FREE_GB` (default 8) of free space.
- Release build directories are deleted at the end unless `DROVER_KEEP_TARGET=1`.

## Prerequisites on the development server

Needs root, once (Tauri's list for Debian and Ubuntu, <https://v2.tauri.app/start/prerequisites/>):

```bash
sudo apt update && sudo apt install -y libwebkit2gtk-4.1-dev build-essential curl wget file libxdo-dev libssl-dev libayatana-appindicator3-dev librsvg2-dev pkg-config
```

On Ubuntu 26.04 this is 305 packages, 195 MB to download, 795 MB installed (summed from the
package index on 2026-12-27). `build-essential` is needed by every Rust build, Android included.

User level, no root:

| What | How | Size |
| --- | --- | --- |
| Rust stable with clippy and rustfmt | `curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs \| sh -s -- -y --profile minimal -c clippy,rustfmt` | 645 MB measured |
| Android Rust target | `rustup target add aarch64-linux-android` (the script does it) | about 100 MB, not measured |
| JDK 17 | a Temurin archive unpacked under `~/.local/share/jdk-17`, `JAVA_HOME` pointing to it | about 320 MB unpacked, not measured |
| Android command-line tools | archive from <https://developer.android.com/studio#command-line-tools-only> under `~/Android/Sdk/cmdline-tools/latest`, `ANDROID_HOME=~/Android/Sdk` | 172 MB download |
| SDK platform, build-tools, platform-tools | `sdkmanager "platforms;android-36" "build-tools;36.0.0" "platform-tools"` | 140 MB download |
| NDK | `sdkmanager "ndk;28.2.13676358"` | 722 MB download, about 2.2 GB unpacked (not measured) |

Download sizes come from Google's repository index on 2026-12-27.

Build directories, deleted by the scripts after use:

| Build | Size |
| --- | --- |
| Linux, debug checks and release build together | 1.4 GB measured |
| Cargo registry cache | 0.3 GB measured |
| `node_modules` | 0.2 GB |
| Android (one ABI, Gradle caches included) | 3 to 4 GB, not measured |

## Android signing

`./scripts/build-android.sh` signs with the release keystore when it exists at
`~/.config/drover/android-release.jks` (password in `android-release.password`, mode 600, same
directory). Otherwise it signs with a throw-away test key and names the file `*-testkey.apk`: it
installs, but the next build cannot update it in place, and it is never uploaded to a release.

`./scripts/android-keystore.sh` creates the release keystore once. Keep a copy somewhere safe:
without it, an update cannot be installed over the application already on a phone. The keystore
and its password never enter the repository or GitHub.

The package is installed by opening the `.apk` on the phone (installation from this source has to
be allowed once). Nothing goes through a store.

The build disables Android's system backup and device-to-device transfer for the application
(`scripts/android-harden.mjs`, `src-tauri/android/data_extraction_rules.xml`), so that neither the
encrypted device key nor the list of machines leaves the phone, and it fails if the finished
package does not say so.

## Windows

The installer is not code-signed: Windows SmartScreen shows a warning at the first launch
("More info", then "Run anyway"). A certificate costs money and is not planned.

## GitHub Actions

Pull requests run `checks` on Linux only. `installers` runs on a tag (Windows only) or by hand,
with a switch per target. No schedule, no matrix, no macOS.
