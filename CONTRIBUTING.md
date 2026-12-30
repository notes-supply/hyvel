# Build Hyvel

On Linux x86-64 with a CPU from 2013 or later, install [Mise](https://mise.jdx.dev)
and the newest [Blood](https://blood-lang.org) with its own installer. If you
have Blood, run `blood update`. Set `ANDROID_HOME` if you already have an SDK.
Setup installs Java and system packages, and the Android step accepts Google’s
SDK licences.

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

`mise run typing:gate` measures how well Hyvel types, in seconds. Run it when you
change what is corrected, offered or read from a tap.

What the app has besides code is in `data/`: typing models, dictionaries, emoji
and GIFs. The version is in `blood/android/AndroidManifest.xml`.

Use synthetic fixtures. Keep keys, recordings, personal vocabulary and logs
out of Git. Contributions use the [MIT licence](LICENSE). Record compatible
third-party sources and terms in [the notices](THIRD_PARTY_NOTICES.md), and in
[those of the app](blood/android/notices.py) if it ships.

## Public prerelease

On a topic branch up to date with public main, run the following from the root.

```sh
mise run version 0.9.0
```

This advances the build in `blood/android/AndroidManifest.xml` and starts
`releases/0.9.0-alpha.md` with the install instructions for that APK. Write
the changes above `## Install`. Use `##` headings, paragraphs, `-` bullets,
`**bold**` and code spans. The app bundles the notes and hides the install
section. Leave out the signature.

The maintainer needs a Git remote for `notes-supply/hyvel`, GitHub CLI access
to its checks, artifacts and releases, and the build tools from setup. Set
`HYVEL_RELEASE_KEYSTORE`, `HYVEL_RELEASE_ALIAS` and
`HYVEL_RELEASE_PASSWORD_FILE` for the established public signing identity.
Set `HYVEL_GIPHY_KEY_FILE` or `HYVEL_GIPHY_API_KEY` to check the Android
client key in CI's APK. Keep those files and signing credentials outside
Git and Actions. Only the GIPHY client key goes into the main build.

Review the whole checkout first. This commits all changes, including
new files that Git does not ignore.

```sh
mise run ship "Describe the finished change"
```

This runs `blood/tools/commit.sh`, pushes the topic branch and opens a PR
with the changes from the notes. It waits until Codex has reviewed that
commit and CI is green, checks all review threads, and requests a squash
merge of the checked head. If CI fails, a review needs attention or the
branch falls behind, resolve that on the same branch and rerun the
command. If Codex cannot review, for example because its limit is used
up, merge the PR yourself and rerun it. After the merge it watches the
main push and promotes only that commit. While CI runs it compiles the
updaters of old versions and this one in parallel. The first run needs
the dependencies of those releases, including the old Gradle wrapper.
The compiled classes and libraries are shared under
`${XDG_CACHE_HOME:-$HOME/.cache}/hyvel/updaters`.

### From green main

```sh
mise run release:ship
```

This also works in two steps, `mise run release:ship prepare` and
`mise run release:ship publish`. Both use `.reports/releases/vVERSION`.
For a rehearsal, `mise run release:ship dry-run DIRECTORY` runs preparation
with a read-only filesystem outside that directory using Bubblewrap.
Preparation makes no tag or GitHub changes. To replay both feeds from a
published release folder without signing or publishing, run
`mise run release:ship check DIRECTORY`.

Preparation verifies the main push, archive digest, package, version,
client key and bundled notes. It signs that APK offline and checks the
public certificate, payload and Android budgets. It downloads the last
three public APKs into the release folder and checks their GitHub digests.
It uses pip and a hash-pinned Linux wheel of bsdiff4 with the project Python.
Each `from-BUILD.patch` needs the corresponding APK. `full.patch` needs
none. Preparation applies all four with Android’s Java decoder and compares
the results byte for byte with the signed APK. The manifest and SHA256SUMS
cover that APK and all four patches.

The signed update notice and files are offered to the real updaters on a
simulated feed. Publication checks the tag, creates a draft and checks all
seven assets and the notice before publishing. It downloads the public files for byte comparison and
runs the installed updaters again on GitHub’s public feed.

After a disconnect, rerun the command in the same checkout. It rechecks
existing artifacts, fills missing draft uploads and verifies a release
that already went public. It stops on a conflicting tag, changed files
or a different draft. The optional Actions workflow creates an unsigned
candidate for inspection. Discard its unsigned draft before using this
command for the same tag.
