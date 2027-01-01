# Google Play

What the repository holds for Google Play, and the steps that only the owner of the developer
account can do. Nothing here publishes by itself: the workflow `play` is started by hand, does
nothing until the Google identity below exists, and only asks Google to validate unless `commit` is
ticked.

## What is in the repository

| What | Where |
| --- | --- |
| Android App Bundle, `drover-<version>-<abi>.aab`, beside the `.apk` | `./scripts/build-android.sh`, job `android` of the workflow `installers`; signed with the release key by the job `android signed` on a version tag |
| Target API level (36) and the ban on system backup, applied to the generated project and checked on the package | `scripts/android-harden.mjs`, `scripts/build-android.sh` |
| Store listing: title, descriptions, release notes, icon, feature graphic, per language | `store/google-play/listings/<language>/` |
| Default language and public website of the listing | `store/google-play/details.json` |
| Privacy policy, public page | `docs/privacy.md` |
| Privacy policy, in the application | the first screen (creation or unlocking of the key), `src/components/PrivacyDialog.vue` |
| Sending a bundle and the listing to the internal test track | `scripts/play-publish.mjs`, workflow `play` |

The unit tests read `store/google-play` and fail when a text is longer than Google Play allows
(title 30, short description 80, full description 4000, release notes 500 characters) or when an
image is not what it asks for (icon: 512 x 512 PNG with transparency, 1024 KB at most; feature
graphic: 1024 x 500 PNG without transparency). Phone screenshots are optional there: when a
language has a folder `phone-screenshots/`, it must hold 2 to 8 PNG files, sent in the order of
their names.

A bundle whose name ends in `-testkey` was signed with a throw-away key: `play-publish.mjs`
refuses it. The package (`.apk`) and the app bundle of a version tag are signed with the release
key by the workflow; the package goes to the GitHub release, the bundle stays an artifact of the
run.

## Why API level 36

Since 2026-08-31 Google Play asks new applications to target Android 16 (API level 36) or higher
([target API level](https://developer.android.com/google/play/requirements/target-sdk)). An
application that targets API level 37 loses access to the local network unless it declares and
requests `ACCESS_LOCAL_NETWORK` at run time: a connection to a machine of the user's own network
then ends in a timeout
([local network permission](https://developer.android.com/privacy-and-security/local-network-permission)).
Below 37 that access comes with the Internet permission. Tauri's template targets 37 and Drover
asks for no such permission, so the build lowers the target to 36 and fails if the package says
otherwise. Moving to 37 means adding the permission, its request and its explanation on screen.

## System bars

Tauri draws the application under the status and navigation bars. The interface keeps clear of them
with the `safe-area-inset-*` values that the Android WebView gives to pages: from WebView 136 for a
full-screen WebView
([window insets in WebView](https://developer.android.com/develop/ui/views/layout/webapps/understand-window-insets)). The WebView keeps its height when the keyboard opens, so the
activity (`src-tauri/android/MainActivity.kt`) shrinks it by the keyboard's height.
On an older WebView these values are zero and the bars may cover the edges of the interface.

## Steps only the owner can do

In this order. Each is done once.

**Create the protected environment `google-play` (step 6, first point) before setting any `PLAY_*`
variable.** The variables are what switches the workflow on, and GitHub creates a missing
environment by itself, without any protection: with the variables set and no protected
environment, a run with `commit` would reach Google Play with nobody's approval. The workflow
guards against it: before a commit it reads the environment and stops unless it has a required
reviewer. That reading uses the read access to Actions the job already has; it has not been tried
on a real run, and when it cannot read the environment it stops too.

### 1. Create the application in Play Console

All apps > Create app. Package name `net.e_xode.drover`: it can never be changed. The Google Play
Developer API cannot create an application.

The name is the identifier of `src-tauri/tauri.conf.json`, `net.e-xode.drover`, with its hyphen
turned into an underscore: an Android package name takes no hyphen, and Tauri makes that
replacement when it generates the Android project. `scripts/play-publish.mjs` makes the same one
(`androidPackage`), so the name it sends is the one of the bundle.

### 2. The release key, the same on GitHub and on Google Play

With Play App Signing, Google holds the key that signs what phones receive
([Play App Signing](https://support.google.com/googleplay/android-developer/answer/9842756)).
Left to itself, Google generates that key, and a phone then refuses to update a Drover installed
from a GitHub release with the one of Google Play, and the other way round: the two are signed by
different keys. Android's documentation, read on 2026-12-29: "If you want to use the same signing
key across multiple stores, make sure to provide your own signing key when you configure Play App
Signing, instead of having Google generate one for you"
([Sign your app](https://developer.android.com/studio/publish/app-signing)).

So Drover has one release key, `~/.config/drover/android-release.jks`, created once by
`./scripts/release-keys.sh` (or `./scripts/android-keystore.sh` alone; see
[building](building.md), Android signing). It signs the package of every GitHub release, and it is
the key to give Google at the first upload (step 3). `./scripts/build-android.sh` signs
`drover-<version>-<abi>.apk` and `.aab` with it on the machine that holds it. Keep a copy of the
keystore and of its password file somewhere safe. They never enter the repository.

The workflow `installers` holds that key as a secret for one job, which signs the package and the
app bundle of a version tag and nothing else. The bundle of a run by hand is signed with a test
key, and `play-publish.mjs` refuses it.

### 3. First upload, by hand

The API only works on an application that already has a package
([edits](https://developers.google.com/android-publisher/edits)). In Play Console: Test and
release > Testing > Internal testing > Create new release. In the App signing section, before
anything is uploaded: Change app signing key, then one of the Export and upload options, and
follow what the console shows to send the key of `android-release.jks`, encrypted for Google by
the tool it gives. This choice is made once: after the first release Google's key cannot be
replaced by ours. Then upload `Drover_<version>_arm64.aab`, from the artifact
`drover-play-<version>` of the run `release v<version>` (command below), and save. The names of these options were read in Android's documentation on
2026-12-29, not in the console. Google suggests a separate upload key afterwards, which it can
replace if it is lost: not done here.

```bash
gh run download <run number> -R e-xode/drover -n drover-play-<version>
```

Before uploading, compare `sha256sum Drover_<version>_arm64.aab` with the value the job
`android signed` wrote in the summary of the run.

The bundle and the package of a version have the same version code, and with our key given to
Google they are signed alike: a phone that has the GitHub package should take a later version from
Google Play. Not tried.

### 4. A Google Cloud identity without a key file

The workflow proves who it is with the identity token GitHub gives to the run (workload identity
federation), and exchanges it for a short-lived token of a service account. No key is created,
downloaded or stored.

In a Google Cloud project of the organisation, with `gcloud` (replace `PROJECT_ID`; the pool,
provider and account names are free):

```bash
gcloud services enable androidpublisher.googleapis.com iamcredentials.googleapis.com sts.googleapis.com --project PROJECT_ID

gcloud iam service-accounts create drover-play --project PROJECT_ID --display-name "Drover, Google Play"

gcloud iam workload-identity-pools create github --project PROJECT_ID --location global

gcloud iam workload-identity-pools providers create-oidc drover --project PROJECT_ID \
    --location global --workload-identity-pool github \
    --issuer-uri "https://token.actions.githubusercontent.com/" \
    --attribute-mapping "google.subject=assertion.sub,attribute.repository_id=assertion.repository_id,attribute.workflow_ref=assertion.workflow_ref" \
    --attribute-condition "assertion.repository_id=='1513361877' && assertion.ref=='refs/heads/main' && assertion.environment=='google-play' && assertion.workflow_ref=='e-xode/drover/.github/workflows/play.yml@refs/heads/main'"

gcloud iam service-accounts add-iam-policy-binding drover-play@PROJECT_ID.iam.gserviceaccount.com --project PROJECT_ID \
    --role roles/iam.workloadIdentityUser \
    --member "principalSet://iam.googleapis.com/projects/PROJECT_NUMBER/locations/global/workloadIdentityPools/github/attribute.repository_id/1513361877"
```

`1513361877` is the identifier of the repository `e-xode/drover`
(`gh api repos/e-xode/drover -q .id`), `PROJECT_NUMBER` the number of the project
(`gcloud projects describe PROJECT_ID --format 'value(projectNumber)'`). The condition accepts only
the workflow `play` of the branch `main`, run in the environment `google-play`. The service account
needs no role in the project
([workload identity federation](https://docs.cloud.google.com/iam/docs/workload-identity-federation-with-deployment-pipelines)).

### 5. Invite the service account in Play Console

Users and permissions > Invite new users, with the address
`drover-play@PROJECT_ID.iam.gserviceaccount.com`. Give it access to Drover only, with the
permissions to release to testing tracks and to manage the store presence; nothing on production,
nothing financial ([getting started](https://developers.google.com/android-publisher/getting_started)).
The exact labels are those of the console.

### 6. In the GitHub repository

- **First**, Settings > Environments > New environment `google-play`: deployment branch `main`
  only, and yourself as required reviewer, so that each run waits for your approval.
- **Only then**, Settings > Secrets and variables > Actions > Variables (not secrets, they are
  identifiers):
  - `PLAY_WORKLOAD_IDENTITY_PROVIDER`:
    `projects/PROJECT_NUMBER/locations/global/workloadIdentityPools/github/providers/drover`
  - `PLAY_SERVICE_ACCOUNT`: `drover-play@PROJECT_ID.iam.gserviceaccount.com`

Without these two variables the job of the workflow `play` is skipped.

## Sending

From the machine that holds the upload key, after `./scripts/build-android.sh`, with a token that
lasts an hour and is stored nowhere:

```bash
PLAY_ACCESS_TOKEN="$(gcloud auth print-access-token \
    --impersonate-service-account drover-play@PROJECT_ID.iam.gserviceaccount.com \
    --scopes https://www.googleapis.com/auth/androidpublisher)" \
  node scripts/play-publish.mjs --aab artifacts/android/drover-<version>-aarch64.aab --listing
```

Your Google account needs the role *Service Account Token Creator* on that service account for
this. `--listing` is not limited to the internal track: once committed, it replaces the store listing of
the whole application (texts, icon, feature graphic, website), the one the public sees when the
application is published. Without `--commit`, Google validates the change and it is discarded. With `--commit` it is
kept: the release is created as a **draft** on the internal test track, to be rolled out from the
console; `--status completed` rolls it out to the internal testers at once. Users of the API report
that an application never published accepts draft releases only; Google's pages do not say.

From GitHub, the workflow `play` does the same with the bundle of the `installers` run of a
version tag; it refuses any other run:

```bash
gh workflow run play -R e-xode/drover -f run_id=<run number> -f listing=true
gh workflow run play -R e-xode/drover -f run_id=<run number> -f listing=true -f commit=true
```

Google's page on tracks names the track of internal tests `qa`
([tracks](https://developers.google.com/android-publisher/tracks)); tools that use the API call it
`internal`. The script asks for `internal` and takes `qa` when the application lists only that.

## What stays in Play Console

The script fills neither the declarations (privacy policy address, data safety, content rating,
target audience, advertising), nor the contact e-mail address, nor the testers' list, and the API
cannot publish an application the first time. The address to give for the privacy policy
is the public page of `docs/privacy.md`, or the same text on the publisher's website.

Since 0.19.0 Drover asks for the microphone, for dictation, and lets the phone's speech service take
the audio, which that service may send to its publisher (`docs/privacy.md`). Voice to text can also
send the audio, over HTTPS, to a server the user names. In free listening (Claude Code and OpenCode
tabs), the microphone stays open until the user stops it. With spoken replies, the text of Claude
Code's reply goes, over HTTPS, to a speech server the user names, or to the phone's text-to-speech
service, which may send it to its publisher. Revisit the data safety answers for all of this before a
submission.
