# Build Hyvel

On Linux x86-64 with a CPU from 2013 or later, install [Mise](https://mise.jdx.dev).
Set `ANDROID_HOME` if you already have an SDK. Setup installs
[Blood](https://blood-lang.org), Java and system packages, and the Android step
accepts Google’s SDK licences.

```sh
mise trust
mise run setup
mise run setup:android
mise run release
```

The APK is `blood/android/out/hyvel-<version>-<build>.apk`. Install it with
`adb install -r`. It is signed with a key made for tests. For one that you keep
for upgrades, run `mise run keystore` once before building, or point
`HYVEL_SIGNING_PROPERTIES` at your existing dev-signing.properties.

`mise run beside` builds a second app in seconds that you can install beside
Hyvel. [How the APKs are made](blood/android/README.md) and
[how the code is laid out](blood/AGENTS.md) have the rest.

## GIF search

The offline pack needs no setup. To include GIPHY search in a distribution,
provide a dedicated Android API key through `HYVEL_GIPHY_API_KEY` at build
time. It can be recovered from the APK. Keep it out of source control and use
a separate key for each distribution. The official main push build reads
the repository secret of the same name. Pull requests use the keyless path.

## Changes

Run `mise run check` and open a PR against main. While you work, `blood test
<package>` in `blood/` answers in seconds. Report which devices you tested.

The app up to 0.7, in `crates/` and `android/`, isn’t shipped any more and goes
soon. Only its version in `android/app/build.gradle`, its assets and its notices
are still used. `mise tasks` marks what belongs to it.

Use synthetic fixtures. Keep keys, recordings, personal vocabulary and logs
out of Git. Contributions use the [MIT licence](LICENSE). Record compatible
third-party sources and terms in [the notices generator](tools/licenses/gen.py).

## Public prerelease

Commit `releases/<versionName>.md` with each version bump. Use `##` headings,
paragraphs, `-` bullets, `**bold**` and `code` spans. The build bundles these
notes in the APK. An `## Install` section shows only on GitHub. Leave out the
signature.

Tag the successful main push commit. Set `RELEASE_REPOSITORY=notes-supply/hyvel`,
`RELEASE_CI_RUN` and `RELEASE_TAG` in the environment. Run
`mise run release:verify` and `mise run release:manifest`.

Sign `.reports/release/apks/app-release-unsigned.apk` offline with the public
alpha key. Keep the key and passwords outside Git and Actions. Use a fresh
directory and name the APK `hyvel-<versionName>-<versionCode>.apk`.

```sh
mise run release:public "$apk"
mise run release:notice "$apk" "$keystore" "$alias" "$password_file" > "$notes"
```

Use `$notes` as the GitHub release body. It contains the notes from the APK
followed by the signed update notice.

The [public release check](tools/ci/public_release.py) verifies the certificate,
version, alignment and payload. If you reuse the workflow draft, remove
`app-release-unsigned.apk` and its `manifest.json` and replace the title and
notes. Upload only the signed APK and its generated `SHA256SUMS` and
`manifest.json`. Check all three digests and keep the signed HTML comment
in the notes exactly once before publishing.
