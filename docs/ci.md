# CI and releases

## One command surface

Mise owns commands and tool selection; Cargo/Gradle own dependency/build semantics.
Actions adds events, isolated runners, caches, artifacts and repository permissions.

`CI` runs on PRs, main pushes, merge groups and manual dispatches. There are three
independent lanes and one stable required **CI gate**:

- **Rust and repository:** host tests/lints, notices,
  workflow/security/docs/publication checks and Rust API documentation.
- **Android:** JVM tests, lint, native staging and the unsigned release APK,
  in one Gradle invocation. Before upload, `mise run apk:collect` checks
  16 KB alignment in the APK and each native library.
- **Performance:** fresh same-runner base/candidate instruction comparison.

There are no filename filters that can silently miss a cross-language dependency,
nor redundant branch-push CI on branches that already have PR runs. Concurrency
cancels superseded CI. The gate rejects failed, skipped or cancelled lanes.

## Cache ownership

- Mise caches installations, not application results. Tools and downloads are locked.
  Each lane has its own prefix so concurrent post-job saves cannot race and drop
  another lane's lazily installed tools.
- Rust-cache preserves reusable Cargo registry/build state with separate host,
  native and benchmark keys. First-party compilation remains Cargo's decision.
  Workspace-crate caching is enabled; Cargo still validates its fingerprints.
- Gradle uses its build cache and the official setup action's **basic** open-source
  cache provider; no commercial caching service or extra subscription.
- Only main push runs are configured to save shared caches. PR jobs restore them;
  GitHub also isolates PR cache scope from default-branch writers.
- No recording, key, vocabulary or signing directory is cached.
- APKs are already compressed: artifact upload uses compression level zero.
  Reports expire in 7 days; candidate APK/performance artifacts in 14 days.
- Standard Ubuntu runners are the initial measured baseline. No paid custom runner
  fleet or sticky disk service has been introduced.

Actions are pinned to current upstream release **commit SHAs**; their JavaScript
runtimes were checked (Node 24). Dependency/action upgrades require lane checks
and a deliberate lock update. Follow current upstream releases rather than
treating a SHA as proof an old major remains appropriate.

## Release promotion

The manually dispatched `Release` workflow accepts a CI run ID and existing tag.
Its read-only verify job requires a successful **main push** of this repository's
CI workflow, the exact tagged commit, a live immutable APK artifact and main ancestry.
It hashes the downloaded ZIP against GitHub’s immutable artifact digest, rejects
unexpected ZIP entries, verifies APK structure and creates a digest
manifest. It does not recompile.

Leave `publish_draft` off for **verification only**. Turning it on creates
an unsigned draft prerelease in the `releases` environment. That job checks
the bound manifest and APK hash without running application code or build
dependencies. Android cannot install the draft APK.

CI artifacts remain unsigned. For public alpha releases, a maintainer
signs the verified APK offline with the public alpha key. The certificate
SHA-256 fingerprint for build 96 and its updates is
`bcaeeaa36a3d9d416445f11020dd5e091655984360799a39af41d206797c8e7a`.
The private development key signs a separate series of builds. Both use
the same package name, so Android only accepts updates within each series.

Check the signature with `apksigner verify --print-certs` and compare the
certificate with the fingerprint above. Run `mise run apk:check "$apk"` on
the signed APK and compare every entry with the verified payload. Keep keys
outside Git and Actions.

`zipalign` checks where a library starts in the APK. Each ELF load segment
inside it also needs 16 KB alignment. Cargo links the keyboard separately
from the CMake speech build, so each build sets its own linker options.

In a clean release directory, put the signed APK alongside the verified
candidate's `manifest.json`, renamed to `ci-manifest.json`. Set `version` and
`build` from the APK's version name and code, and `cert` to the verified
SHA-256 fingerprint. Generate the public files with Bash and jq.

```bash
set -eu
apk="hyvel-${version}-${build}.apk"
sha256sum "$apk" > SHA256SUMS
jq -e --arg apk "$apk" --arg digest "$(cut -d' ' -f1 SHA256SUMS)" \
  --arg cert "$cert" --arg version "$version" --argjson build "$build" '
  select(.source.tag == ("v" + $version)) |
  {source, unsigned_files: .files, signing_certificate_sha256: $cert,
   files: {($apk): $digest}, package: "supply.notes.devkeyboard.dev",
   versionCode: $build, versionName: $version}' ci-manifest.json > manifest.json
```

From the repository root, sign the notice offline with the same RSA
key that signed the APK. Supply file paths only. The optional fifth
argument names a separate key password file if the passwords differ.

```bash
mise run release:notice "$release_dir/$apk" "$keystore" "$alias" "$store_password_file" >> "$release_dir/notes.md"
```

Keep the generated HTML comment in the GitHub release body, exactly
once, including when you edit the notes later. The tool checks the APK
signature, package, filename and signing certificate. It signs the UTF-8
string `Hyvel Android release v1\nsupply.notes.devkeyboard.dev\n<filename> <bytes> sha256:<lowercase hex>\n`
with SHA256withRSA. The app verifies the notice using the certificate
on the installed app before offering a newer build. The prose is outside
the signature. An intermediary can still withhold a release. The app
checks the downloaded APK separately before handing it to Android.

If using the workflow draft, remove `app-release-unsigned.apk` and the
unsigned `manifest.json`, then replace the unsigned title and notes.
Otherwise create a draft prerelease for the verified tag. Upload only
the signed APK, `SHA256SUMS` and the new `manifest.json`. Check the draft
asset names and digests against the local files before publishing.

The Android updater reads the 30 most recent public releases, including
prereleases. Keep the tag, APK name and actual package version in sync.
Hyvel looks for the highest build code and requires a complete upload at
the matching repository URL with a size and SHA-256 digest. If that entry
is incomplete or ambiguous, the check fails. Verify the public feed and
download after publication. Check that the release body still contains
the exact notice and that a previous updater build offers this version.

## Keeping sharing.sh current

`mise run sharing:check` compares the pinned public commit with upstream
`main`. Release verification also runs this check on the tagged source.
A change to the parser, languages or preview rules prompts a maintainer
to review the diff. A partial comparison or network failure also warns.
This advisory step never updates or executes upstream code.

Review the new revision, pin its full commit in `crates/core/Cargo.toml`
and update the root, performance and dictionary generator lockfiles
together. Run the link, clipboard and release checks before publishing.
The keyboard receives the new library inside the signed APK. It never
fetches preview rules or sends copied URLs to check for support.

No automatic installation, app-store deployment, GitHub Pages site or
credential upload is part of CI.

## Repository policy

`main` requires the stable CI gate, resolving review discussions, and no force
pushes/deletion. Normal work uses PRs.
