# Building

What a release holds is built by GitHub Actions: a version tag builds the Windows installer, the
Linux packages and, when the Android release key is there, the Android package, and publishes
them. The scripts of this repository build the Linux and Android
packages on the development server, for testing; they are the same everywhere, CI calls them too.

| Target | Where | Command | Output |
| --- | --- | --- | --- |
| Windows (NSIS `-setup.exe`) | GitHub Actions | workflow `installers` (tag `v*`, or by hand) | workflow artifact; the release, on a tag |
| Linux (`.deb`, `.rpm`) | GitHub Actions | workflow `installers` (tag `v*`, or by hand) | workflow artifact; the release, on a tag |
| Linux, for testing | development server | `./scripts/build-linux.sh` | `artifacts/linux/` |
| Android (`.apk`, arm64), signed with the release key | GitHub Actions | workflow `installers` (tag `v*`) | the release |
| Android app bundle (`.aab`, arm64) for Google Play, signed with the release key | GitHub Actions | workflow `installers` (tag `v*`) | workflow artifact `drover-play-<version>`, 90 days |
| Android (`.apk` and `.aab`, arm64), for testing | development server, or the workflow by hand | `./scripts/build-android.sh` | `artifacts/android/`, workflow artifact |
| iOS application in the simulator: in development | GitHub Actions, macOS | workflow `ios-simulator` (by hand) | workflow artifact `drover-ios-simulator-<version>` (screen captures and logs), 7 days |
| iOS application for a device, and TestFlight: in development | GitHub Actions, macOS | workflow `app-store` (by hand, from `main`) | workflow artifact `drover-ios-archive-<version>-<build number>` (not signed), 7 days; the signed build goes to TestFlight only |
| Captures of the screens on a simulated Android phone, from a debug x86_64 package that is never released | GitHub Actions | workflow `ios-simulator` (by hand, `phone: android`) | workflow artifact `drover-android-emulator-<version>` (screen captures and logs), 7 days |

## Releases

A tag `vX.Y.Z` pushed on a commit of `main` publishes the GitHub Release of that version, with no
other step. The run is named `release vX.Y.Z`. Not tried yet: the first tag pushed after this
change is the first run of the job that publishes.

- **Before anything is built**, the job `version` fails unless the tag is `v` followed by the
  version of the tree (`X.Y.Z`, nothing after it), the commit is on `main`, no published release
  carries the tag, and `CHANGELOG.md` has one dated, non-empty section `## [X.Y.Z] - YYYY-MM-DD`.
  That section, written by `scripts/release-notes.mjs`, becomes the text of the release.
- **What is published**: five files, `Drover_<version>_x64-setup.exe`, signed;
  `Drover_<version>_amd64.deb`; `Drover-<version>-1.x86_64.rpm`; `SHA256SUMS-windows` and
  `SHA256SUMS-linux`. With the Android release key, seven: also `Drover_<version>_arm64.apk` and
  `SHA256SUMS-android`. Nothing else, and nothing built on the development server. There is no
  AppImage from 0.16.0 on.
- **How**: the job `publish` is the only one that may write to the repository, and it runs no code
  of the repository. It takes the files of the same run, compares them with the checksums the
  jobs that built them announced, fills a draft release, reads back the name, size and SHA-256 of
  each file from GitHub, checks that the tag still names the commit that was built, and only then
  makes the release public.
- **Android in a release, only with the release key.** When the repository holds the variable
  `ANDROID_RELEASE_CERTIFICATE_SHA256` (set with the two secrets by `./scripts/release-keys.sh`),
  a tag builds the Android package, and the job `android signed` signs it: it takes the package
  whose SHA-256 the build announced, compiles nothing, signs it with the release key, and fails
  unless the result is signed by the certificate of that variable alone and is
  `net.e_xode.drover` at the version of the tag. `publish` then takes that file only. The build of
  a tag restores no cache, like the signed Windows jobs. Without the variable no Android job runs
  on a tag and the release holds five files; a package signed with a test key is never
  published. When an Android job fails, the release is still published, with its five files and
  a red run: that version has no Android package, since a published release is never changed,
  and the next one brings it. A run by hand builds a package and an app bundle signed with a
  test key, for testing only. On a tag, the same job then signs the app bundle for Google Play
  with the release key, under the same checks, and keeps it as the artifact
  `drover-play-<version>` of the run, never in the release: [google-play.md](google-play.md). If
  that step fails, the release is not affected and the artifact is missing. Not tried yet: the first
  tag is the first signing of an app bundle with the release key.
- **After the release is public**, the job `linux repository and AUR` asks two other workflows to
  run on `main`: `linux-repository` rebuilds the apt, dnf and pacman repositories of
  [install.md](install.md) from the last three releases and publishes them on GitHub Pages; `aur`
  updates the package `drover-bin` of the AUR. Both take a file of a release only when the
  release was written by the release workflow and the file uploaded by it, with the SHA-256
  GitHub recorded for it. Each is asked only when its variable exists
  (`LINUX_REPOSITORY_KEY_FINGERPRINT`, `AUR_PACKAGE`), each can be run by hand, and a failure
  there changes nothing in the release. Neither has run yet.

When a release run fails:

- A fault that is not in the sources (a runner, the network, the signing service): re-run the
  failed jobs of the same run. The application to sign is kept one day, the engine files, the
  installers and the release notes seven days; past that, re-run all the jobs. `publish` takes up
  the draft it left, and refuses a draft that someone else wrote or that holds another file: delete
  that draft, then re-run.
- A fault in the sources: fix it on `main` and release a new patch version. A tag is never moved
  or pushed again, and a published release is never changed: `publish` refuses a tag that no
  longer names the commit it built, and a tag that already has a published release.

A run by hand is named `test build <branch>`, with `Windows UNSIGNED, not for release` when its
`sign` switch is off. It publishes nothing: its installers are workflow artifacts.

## Build options

- `DROVER_BUILD_LOCK=<lock file>` makes a build wait for that lock.
- A build refuses to start under `DROVER_MIN_FREE_GB` (default 8) of free space, and stops if it
  falls below while it runs.
- A build of a commit that carries a `v*` tag is a release: it first removes the build directories,
  and in the container route the Cargo volumes and the tool images, which are built again.
- Release build directories are deleted at the end unless `DROVER_KEEP_TARGET=1`.

- A build that does not get the lock within an hour (`DROVER_LOCK_WAIT`, in seconds) ends with
  exit code 75. The scripts take the lock themselves: do not wrap them in `flock` as well.

## The session engine inside the installers

Every installer carries Drover's session engine for Linux servers (`crates/drover-engine`), built
from the same commit as a static binary (`x86_64-unknown-linux-musl`):

- `build-linux.sh`, `build-android.sh` and `check.sh` build it first (`build_engine` in
  `scripts/lib.sh`), refuse a binary that is not static, write its SHA-256 beside it and point
  `DROVER_ENGINE_DIR` at the two files;
- the application is then compiled with the Cargo feature `bundled-engine`, which reads the binary
  and its checksum at compile time and fails when either is missing or malformed. No file is
  added to the packages: the engine lives inside the executable, and the application installs it
  on a machine when the user asks;
- `check.sh` compiles the core with the feature and tests that the bundled bytes have the SHA-256
  written beside them;
- for Windows, the `engine` job of the `installers` workflow runs `./scripts/build-engine.sh` and
  the `windows` job takes that binary from the same run and compares it with the checksum the
  `engine` job announced;
- without the feature (`npm run tauri dev`, a plain `cargo build`), nothing is bundled and the
  application answers `engine_not_bundled` when asked for its engine.

The Windows application also carries the session engine for Windows (`x86_64-pc-windows-msvc`),
with a second Cargo feature, `bundled-windows-engine`, which reads
`drover-engine-windows-x86_64.exe` and its checksum from the same `DROVER_ENGINE_DIR` and fails
unless the file is a Windows x86_64 program. Only the `installers` workflow builds it:

- `engine-windows` compiles it on a Windows runner with the C runtime linked in, so that it starts
  on a PC without the Visual C++ runtime, and announces its SHA-256;
- `engine-windows-sign`, when the installer is to be signed, takes that file, checks it against the
  announced checksum, signs it as the application is signed (see Windows below), fails unless the
  certificate names E-XODE, and announces the SHA-256 of the signed file;
- `windows` takes the signed engine when the installer is to be signed and the unsigned one
  otherwise, hashes the file and compares it with the checksum announced for it, checks the signature again before a
  build that will be signed, and only then compiles the application around both engines. An
  unsigned engine can only end in an artifact named `-unsigned`.

The same feature makes the Windows application carry the console host of Microsoft that the
Windows engine runs its tabs in: `conpty.dll` and `OpenConsole.exe` (x64) of the NuGet package
`Microsoft.Windows.Console.ConPTY`, under the MIT licence, listed in `THIRD_PARTY_NOTICES.txt`.
No binary of it is in the repository:

- `scripts/fetch-conpty.ps1 -Folder <DROVER_ENGINE_DIR>` downloads the one version it names from
  nuget.org, compares the SHA-256 of the package and of each of the two files with the values
  written in the script, and refuses a file whose signature is not a valid one of Microsoft
  Corporation. The `windows` job runs it before it compiles the application, and the
  `engine windows` workflow before its second run of the tests;
- the two files are carried and installed as Microsoft signed them: no job signs them again;
- the core holds the same two SHA-256 (`engine_bundle::CONSOLE_FILES`), the engine too
  (`windows_text::CONSOLE_FILES`); tests compare the three places, and the `windows` job tests
  that the bytes the application carries have these digests;
- a new version of the package is a change of the version and of the three digests in the script,
  of the two digests in the core and in the engine, of the notice, and of `windows_cli::NEEDED`
  so that the click replaces the files on machines that have the old ones.

The Linux and Android packages carry the Windows engine and the two console files too, when the
build is given them. Nothing of them can be made on Linux, so two variables name what another
machine made:

- `DROVER_WINDOWS_ENGINE_DIR`, a folder that holds `drover-engine-windows-x86_64.exe`,
  `conpty.dll` and `OpenConsole.exe`;
- `DROVER_WINDOWS_ENGINE_SHA256`, the SHA-256 that engine must have.

`build-linux.sh` and `build-android.sh` (`add_windows_engine` in `scripts/lib.sh`) refuse an
engine with another digest, copy the three files beside the Linux engine, run the `engine_bundle`
tests, which compare the console files with their pinned digests, build with the feature
`bundled-windows-engine` and then look for the digest in the application they built (in
`libdrover_lib.so` of the Android package). `in-container.sh build-linux` copies the folder into
its container. Without the folder the scripts build as before and say so: such a build refuses a
Windows machine. On a tagged commit they stop instead.

In the `installers` workflow the `engine windows` job builds the engine and fetches the console
files on Windows, `engine windows signed` signs the engine, and the `linux` and `android` jobs
download them and compare the engine with the digest that job announced; the `publish` job looks
for that digest in the application of the `.deb`. A run that does not sign names its Linux and
Android artifacts `-unsigned`, like the Windows one. For an Android bundle built outside the
workflow, download `drover-engine-windows-<version>` and `drover-console-<version>` from the run
of the tag, where they are kept seven days, and give the digest written in the summary of that
run. `check.sh` never fetches the console host and needs none of these files.

The Rust target is added with `rustup target add x86_64-unknown-linux-musl` when it is missing.

## Without a toolchain: the container route

`./scripts/check.sh` and `./scripts/build-linux.sh` need Rust, a C compiler and the WebKit
development files. Where `cargo` is not installed, they hand over to `scripts/in-container.sh`,
which needs only Docker, without root:

- it builds the tool image described by `scripts/container/Dockerfile` (Rust stable with clippy,
  rustfmt and the musl target, Node 24, Tauri's system packages) on the first run;
- it copies the tracked and untracked files of the working tree into a container (nothing is
  mounted, so the tree is never written by the container), runs the same script there, and for a
  Linux build copies the installers back to `artifacts/linux/` and checks their checksums;
- for the check, the throw-away SSH server of `tests/sshd` runs as a second container that shares
  its network with the first; the key the test authorises lives in a volume deleted at the end;
- two volumes keep the Cargo registry and the build directory between runs
  (`drover-cargo-registry`, `drover-cargo-target`). `./scripts/in-container.sh clean` removes
  them and the two images.

`./scripts/in-container.sh notices` writes `THIRD_PARTY_NOTICES.txt` again after a dependency
change. The installers carry this file, and `check.sh` fails when it is out of date. A package
that ships no licence text needs one in `scripts/licences/`, named in
`scripts/third-party-notices.mjs`.

Android has no container route yet: it needs the JDK and the Android SDK below, or the
`installers` workflow.

`./scripts/in-container.sh fmt` formats the Rust code in place, for a machine without `cargo`.

## Prerequisites for building without a container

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
| SDK platform, build-tools, platform-tools | `sdkmanager "platforms;android-37" "build-tools;36.0.0" "platform-tools"` (Tauri compiles against API 37; the package targets 36) | 140 MB download for API 36, not measured for 37 |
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
directory). Otherwise it signs with a throw-away test key and names the files `*-testkey.apk` and
`*-testkey.aab`: the package installs, but the next build cannot update it in place, and neither
file ever goes to Google Play or to a GitHub release. The bundle is signed with `jarsigner`, the
package with `apksigner`, both with the same key.

`./scripts/android-keystore.sh` creates the release keystore once, with `openssl` (a PKCS #12
file, which the Android tools and the JDK read under that name). Keep a copy somewhere safe:
without it, an update cannot be installed over the application already on a phone. The keystore
and its password never enter the repository. `./scripts/release-keys.sh` (below) gives them to
GitHub as two secrets, for the job that signs the package and the app bundle of a release.

## iOS build for the App Store

The workflow `app-store` is run by hand, from `main` only, with the number of a successful
`installers` run: that run supplies the session engines and the console files, and fixes the commit
that is built. That commit must be on `main`, for the run of a tag and for a run by hand alike: a
branch is not built. The run needs the Windows installer ticked (that is what builds the Linux
engine file) and its files still kept, seven days. Its commit must hold the privacy manifest
`src-tauri/ios/PrivacyInfo.xcprivacy` and the icons `src-tauri/ios/AppIcon`, and a run older than the
workflow is refused.

Apple refuses an application icon with transparency, and the icon of the other systems has
transparent rounded corners: `src-tauri/ios/AppIcon` holds the iPhone's own icons, the same drawing
on a full square, copied into the generated project before the build. A change of the drawing is
made there too.

The engines are not trusted for the checksum file that comes with them. The job `engine digests` of
`installers` needs the jobs that run code of the repository, runs none itself, and records the
SHA-256 that the jobs which built the engines announced (artifact
`drover-engine-digests-<version>`, seven days); `app-store` compares each engine it downloads with
that record.

Its input `stage` says how far it goes:

| `stage` | What happens |
| --- | --- |
| `build` (default) | the job `build` archives the application for a device, not signed; no secret is read and nothing is sent to Apple |
| `validate` | then the job `testflight` signs that archive for the App Store and has Apple validate it; nothing goes to TestFlight |
| `upload` | then `testflight` sends the validated build to TestFlight and reads its processing status |

**Both `validate` and `upload` change the Apple account of the team.** Each signs with
`xcodebuild -allowProvisioningUpdates`, which may create or update a certificate and a
provisioning profile there, `validate` included.

**The job `build`** runs `tauri ios build --archive-only --no-sign`, adds the privacy manifest and
fails unless the archive holds one application, `net.e-xode.drover` at the version of the tree, with
the run number of the workflow and its attempt (`<run number>.<attempt>`) as build number, for
iPhoneOS on arm64, carrying both engines. Xcode runs cargo without the environment of the workflow,
so the job writes `DROVER_ENGINE_DIR` into an untracked `.cargo/config.toml`. A run by hand of
`installers` whose Windows engine is not signed can be built, and the summary says so; it is refused
for `validate` and `upload`.

**The job `testflight`** checks out nothing and runs nothing of the repository: only Xcode and the
tools of the system. It takes the archive of the same run, compares its SHA-256 with the one `build`
announced and looks for both engine digests in the application. One step then holds the key: it
exports the IPA with `xcodebuild -exportArchive` (automatic signing, no certificate or profile
stored), and before anything is sent fails unless the application is signed with an Apple
Distribution certificate of the team, its profile is for `<team>.net.e-xode.drover`, forbids
debugging and lists no device, and the version and build number are those of the build. It also
fails if the application holds anything that runs besides its executable (`PlugIns`, `Extensions`,
`Watch`, a framework, a library, another bundle of code or a link), or if the signature grants an
entitlement other than `application-identifier`, `com.apple.developer.team-identifier`,
`get-task-allow` (false), `beta-reports-active` and `keychain-access-groups` under the team's own
prefix; the keys granted are printed in the log. The IPA is not published; its SHA-256 is in the summary of the run. The build is marked for internal TestFlight
testing only (`testFlightInternalTestingOnly`): it cannot be given to external testers or submitted
to the App Store. `altool` may end without an error after a failure, so the job also requires its
success message.

**Sending again.** Before the upload, the summary says `upload started` with the version and the
build number, and `altool` writes to the log as it goes. Each call to it is bounded (15 minutes to
validate, 30 to upload, 20 to read the processing status); a status that could not be read is said in
the summary and does not fail the run. After a run that stopped once the upload had started, look in
App Store Connect first: the build may be there. Re-running only the failed `testflight` job sends
the same archive with the same build number, which Apple refuses for a build it already holds. If
the build is not there, that re-run is fine; to send a new one, start a new run or re-run all jobs,
which gives a new build number.

**Who may send.** `testflight` runs in the GitHub environment `app-store`, restricted to `main`,
whose reviewer is the owner of the repository. Before approving, read the commit, the version and the
`installers` run in the summary of the job `source`, which runs no code of the repository, and only
the build number in the summary of `build`. The owner approves each run himself: a script, a
workflow or a coding session must not. This is a rule of the project, not something GitHub enforces:
a token of the reviewer's account could approve through the API. The environment holds the three secrets of an App Store Connect API key:
`APPLE_API_KEY_P8` (the content of the `.p8` file), `APPLE_API_KEY` (key identifier) and
`APPLE_API_ISSUER` (issuer identifier). Automatic signing needs a key that may manage certificates;
Tauri's documentation asks for the Admin role. The variable `APPLE_DEVELOPMENT_TEAM` names the team;
it is a public value, and it shows in the logs. The key is written to a file of the runner that only
that step reads, and removed when it ends.

On 2027-01-02, build 5.1 of version 0.34.0 was signed, validated and sent to TestFlight by this workflow. The
status read that follows an upload has not run since it asks by the delivery number.

## Release keys

`./scripts/release-keys.sh` is run once, by the owner of the repository, signed in to `gh` as an
administrator. It creates what is missing and never replaces a key that exists:

| Part | Key, kept under `~/.config/drover/` (mode 600) | In the repository on GitHub |
| --- | --- | --- |
| `linux` | `linux-repository-key.asc.gpg`, the GPG key (RSA 4096, five years) that signs the apt, dnf and pacman repositories, encrypted with a passphrase typed when the script runs | environment `linux-repository` (branch `main` only) with the secret `LINUX_REPOSITORY_KEY`; variable `LINUX_REPOSITORY_KEY_FINGERPRINT`; GitHub Pages published by workflows |
| `android` | `android-release.jks` and `android-release.password` | environment `android-release` (tags `v*` only) with the secrets `ANDROID_RELEASE_KEYSTORE` and `ANDROID_RELEASE_KEYSTORE_PASSWORD`; variable `ANDROID_RELEASE_CERTIFICATE_SHA256` |
| `aur` | `aur-ssh-key`, the SSH key of the AUR account | environment `aur` (branch `main` only) with the secret `AUR_SSH_KEY`; variable `AUR_PACKAGE` |

Without an argument it does `linux` and `android`; `./scripts/release-keys.sh aur` adds the third
later. A private key goes to `gh secret set` through its standard input: it is never printed, put
on a command line or written in the repository. The passphrase of the GPG backup is typed, twice
at creation, never shown and never an argument. Each secret lives in an environment that only
`main` or a version tag may use, so that a workflow changed on another branch cannot read it; who
may push a `v*` tag is a setting of the repository that the script does not touch. The script
also makes the releases of the repository immutable: a published release and its files can no
longer be changed. It stops before creating anything when GitHub cannot be asked what exists,
when a secret or a variable exists and the local key is missing, when a variable names another
key than the local one, and when an environment already allows something else. The `linux` part writes the public key to
`packaging/linux/drover-archive-key.asc`, which is to be committed: `linux-repository` refuses to
sign with a key that is not the one of that file and of the variable. The `aur` part prints the
public key to paste in the AUR account. A variable is what switches a job on: without it, a
release is what it was before.

`./scripts/linux-repository.sh <packages> <site>` builds the three repositories from a folder of
`.deb` and `.rpm` files with the key of the current GnuPG keyring; the workflow calls it. The host
keys of the AUR in `packaging/aur/known_hosts` were read from `aur.archlinux.org` on 2026-12-29.

The package is installed by opening the `.apk` on the phone (installation from this source has to
be allowed once). The application is also on Google Play: [google-play.md](google-play.md).

The build disables Android's system backup and device-to-device transfer for the application
(`scripts/android-harden.mjs`, `src-tauri/android/data_extraction_rules.xml`), so that neither the
encrypted device key nor the list of machines leaves the phone, and it fails if the finished
package does not say so. It also replaces the generated activity so that the application is resized
above the on-screen keyboard. The same script makes the package target API level 36, and the build
fails if it targets another.

It also copies the Kotlin files of dictation, of free listening and of the microphone read for the
user's own transcription service, and adds what dictation needs to the manifest: the
`RECORD_AUDIO` permission, the microphone declared optional, the right to see the phone's speech
service, and `MODIFY_AUDIO_SETTINGS`, for the call audio of a watched reading on the speaker. The build fails if the finished package asks for any permission other than the expected
ones, listed in `scripts/build-android.sh`.

## Windows

On a tag, `installers` signs the session engine for Windows, then the application that carries it,
its uninstaller and the installer with Azure Artifact Signing, through a short-lived GitHub
identity: no signing secret is stored. Signing is done by two jobs of their own, one for the engine
and one for the application: each takes a compiled file, compiles nothing, and only they may ask
for that identity. Each fails unless the certificate names E-XODE. A run by hand signs
too: its `sign` switch is on unless unticked, for a branch that Azure does not trust, and the
artifact is then named `drover-windows-<version>-unsigned`. SmartScreen may still warn until the signed application is known to it.

## The bottom bar against the phone keyboard

`npm run test:browser` builds the interface with preview data and drives it in a 390 by 800 touch
window: dictation, the send arrow, the Drover keys, and a window that shrinks and grows as it does
around a phone keyboard. It uses the Google Chrome of the machine, or the browser whose path is in
`DROVER_BROWSER`. It sees whether the application asks for the keyboard, not the keyboard itself:
how a phone's keyboard behaves is still only seen on a phone.

## GitHub Actions

Pull requests run `checks` on Linux only. It always runs the interface part
(`./scripts/check.sh front`) and walks the bottom bar in a phone-sized browser
(`npm run test:browser`). The Rust part (`check.sh core` and `check.sh engine`, side by side) is
left out only when every changed file is among those `scripts/check-scope.mjs` knows cannot reach
it: the interface, its tests and the documentation. The `checks` job that branch protection asks
for is the last one: it fails unless every part that had to run passed. On a push to `main`
everything runs.

Without `cargo`, `check.sh front` runs on the machine, while `check.sh core` and `check.sh engine`
run the whole check in the container. With `cargo`, `check.sh core` needs an interface already
built in `dist` (`npm run build`).

`installers` builds Windows and Linux on a version tag
(and Android with the release key), and by hand Windows, Linux and Android, where each target
can be switched off. Linux is built there in the same Debian container as on the server.
`linux-repository` and `aur` run after a release or by hand, on `main` only. `ios-simulator`
runs by hand. Its iPhone job runs on macOS: it builds the application for the iOS simulator, starts
the demonstration there and keeps screen captures. Its Android job runs on Linux: it builds the
debug package, starts it in an emulator and keeps screen captures. The other macOS jobs are those of
`app-store`, run by hand too, with no cache: [iOS build for the App Store](#ios-build-for-the-app-store).
No schedule, no matrix, no other macOS job. `ios-simulator` stores no Rust cache. At no pinned
version, `tauri ios init` installs the tools it needs with Homebrew, and the Android job takes the emulator, the system image and
platform-tools from Google's `sdkmanager`.

Its input `phone` picks the device. Both keep captures in English and in French, of the list of
sessions and of one session. `iphone` names them `ios-list-<lang>.png` and
`ios-session-<lang>.png`: `scripts/ios-tour.mjs` adds a tour to the built page, which chooses the
language, turns voice to text off in the demonstration, holds the state marks still and presses on at fixed times, and the
workflow captures at fixed times too, so look at each file before using it. The key screen
(`ios-keys-<lang>-not-for-publication.png`) is not for publication. `android` runs on Linux:
`scripts/android-captures.mjs` drives the debug package in an emulator through the web view's
debugging protocol, writes `android-keys-<lang>.png`, `android-list-<lang>.png` and
`android-session-<lang>.png`, and fails with the text of the page when a screen is not the expected
one.
