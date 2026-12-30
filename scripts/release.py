"""Promote a successful main build without rebuilding the app or replacing a release."""
import argparse
from concurrent.futures import ThreadPoolExecutor
import fcntl
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import time
from tempfile import TemporaryDirectory
from zipfile import ZipFile

from scripts import patches, updaters, version
from scripts.updaters import output
from scripts.version import REPO, URL, MANIFEST
from tools.ci import public_release, release_manifest, release_verify
from tools.ci.public_release import sha256

FEED = f"https://api.github.com/repos/{REPO}/releases?per_page=30"
MARKER = "<!-- hyvel-android-v1:"


def git(*args):
    return output("git", *args)


def gh(*args):
    return output("gh", *args, env=dict(os.environ, GH_REPO=REPO))


def refs():
    lines = git("ls-remote", URL, "refs/heads/main", "refs/tags/v*").splitlines()
    return {ref: commit for commit, ref in map(str.split, lines)}


def tag_commit(remote, tag):
    ref = f"refs/tags/{tag}"
    return remote.get(ref + "^{}", remote.get(ref))


def fetch(commits):
    missing = [sha for sha in commits if subprocess.run(
        ["git", "cat-file", "-e", sha + "^{commit}"], stderr=subprocess.DEVNULL).returncode]
    if missing:
        git("fetch", "--no-tags", "--no-write-fetch-head", URL, *missing)


def at(sha):
    return version.read(git("show", f"{sha}:{MANIFEST}"))


def updater_refs(remote, current, sha, feed):
    previous = next((r["tag_name"] for r in feed if not r["draft"] and r["tag_name"] != current.tag), None)
    if not previous or not re.fullmatch(r"v[0-9]+\.[0-9]+\.[0-9]+-alpha", previous):
        raise SystemExit("Cannot identify the previous public release")
    builds = {tag: tag_commit(remote, tag) for tag in (updaters.JAVA, updaters.BLOOD, previous)}
    if not all(builds.values()):
        raise SystemExit("Missing public updater tag")
    fetch(builds.values())
    current.follows(at(builds[previous]))
    builds[current.tag] = sha
    return builds


def ci_run(sha, event="push", patience=0):
    until = time.monotonic() + patience
    while True:
        runs = json.loads(gh("run", "list", "--workflow", "ci.yml", "--event", event, *(["--branch", "main"] if event == "push" else []),
                             "--commit", sha, "--limit", "1", "--json", "databaseId,conclusion"))
        if runs:
            return runs[0]
        if time.monotonic() >= until:
            raise SystemExit(f"CI has not registered the {event} of {sha}. Rerun to resume")
        time.sleep(2)


def setting(name):
    value = os.getenv(name)
    if not value:
        raise SystemExit(f"Set {name} outside the repository")
    return value


def inspect(unsigned, current, sha):
    tools = Path(os.environ["ANDROID_HOME"]) / "build-tools/36.0.0"
    badging = output(tools / "aapt2", "dump", "badging", unsigned).splitlines()[0]
    if not badging.startswith(f"package: name='{public_release.PACKAGE}' versionCode='{current.code}' versionName='{current.name}'"):
        raise SystemExit("Unsigned APK differs from the release manifest")
    key = os.getenv("HYVEL_GIPHY_API_KEY") or Path(setting("HYVEL_GIPHY_KEY_FILE")).read_text().strip()
    if not re.fullmatch("[a-zA-Z0-9_-]{8,128}", key):
        raise SystemExit("Invalid GIPHY key")
    notes = subprocess.check_output(["git", "show", f"{sha}:{current.notes}"])
    if not notes.strip() or MARKER.encode() in notes:
        raise SystemExit("Expected release notes without a signature")
    with ZipFile(unsigned) as apk:
        if not any(key.encode() in apk.read(name) for name in apk.namelist() if re.fullmatch(r"classes\d*\.dex", name)):
            raise SystemExit("GIPHY key missing from the CI build")
        if apk.read("assets/release.md") != notes:
            raise SystemExit("Bundled notes differ from the tested commit")
    return notes.decode()


def credentials():
    return [setting(name) for name in ("HYVEL_RELEASE_KEYSTORE", "HYVEL_RELEASE_ALIAS", "HYVEL_RELEASE_PASSWORD_FILE")]


def sign(unsigned, signed, folder):
    tools = Path(os.environ["ANDROID_HOME"]) / "build-tools/36.0.0"
    store, alias, password = credentials()
    aligned = folder / "aligned.apk"
    part = folder / "signed.apk"
    subprocess.run([tools / "zipalign", "-f", "-P", "16", "4", unsigned, aligned], check=True)
    subprocess.run([tools / "apksigner", "sign", "--v1-signing-enabled", "false", "--v4-signing-enabled", "false",
                    "--ks", store, "--ks-key-alias", alias, "--ks-pass", "file:" + password,
                    "--out", part, aligned], check=True)
    aligned.unlink()
    part.replace(signed)


def prepare(folder, current, sha, run, publish_only, feed):
    candidate = folder / "ci"
    assets = folder / "assets"
    assets.mkdir(exist_ok=True)
    signed = assets / current.apk
    notes = folder / "notes.md"
    if publish_only and not (signed.exists() and notes.exists()):
        raise SystemExit(f"Prepare {current.tag} first")
    source = release_verify.source(REPO, run, current.tag, sha, sha)
    release_verify.download(source, candidate, keep=True)
    release_manifest.write(candidate)
    unsigned = candidate / public_release.UNSIGNED
    text = inspect(unsigned, current, sha)
    if not signed.exists():
        sign(unsigned, signed, folder)
    manifest = public_release.public_manifest(candidate, signed, folder / "signer.der")
    extra = patches.prepare(signed, feed, current, download)
    public_release.write(signed, manifest, extra)
    if not notes.exists():
        body = subprocess.check_output(["java", "tools/ci/SignUpdate.java", signed, *credentials()])
        part = folder / "notes.part"
        part.write_bytes(body)
        part.replace(notes)
    body = notes.read_text()
    if body.count(MARKER) != 1 or not re.fullmatch(re.escape(text + "\n" + MARKER) + r"[A-Za-z0-9+/]+=* -->\n", body):
        raise SystemExit("Expected the bundled notes and exactly one signed notice")
    if {a.name for a in assets.iterdir()} != {current.apk, "manifest.json", "SHA256SUMS", *extra}:
        raise SystemExit("Unexpected release assets")
    subprocess.run(["sha256sum", "--check", "SHA256SUMS"], cwd=assets, check=True)


def entry(folder, current):
    assets = [{"name": a.name, "size": a.stat().st_size, "digest": "sha256:" + sha256(a),
               "state": "uploaded", "browser_download_url": f"{URL}/releases/download/{current.tag}/{a.name}"}
              for a in sorted((folder / "assets").iterdir())]
    return {"draft": False, "prerelease": True, "tag_name": current.tag,
            "body": (folder / "notes.md").read_text(), "assets": assets}


def simulate(folder, current, feed):
    path = folder / "simulated.json"
    previous = [r for r in feed if not r["draft"] and r["tag_name"] != current.tag]
    path.write_text(json.dumps([entry(folder, current), *previous[:29]], ensure_ascii=False))
    return path


def ensure_tag(current, sha):
    remote = refs()
    if remote["refs/heads/main"] != sha:
        raise SystemExit("Main moved during preparation. Check the new version before retrying")
    existing = tag_commit(remote, current.tag)
    if existing is not None:
        if existing != sha:
            raise SystemExit(f"Remote {current.tag} points at a different commit")
        return
    ref = "refs/tags/" + current.tag
    if not git("tag", "--list", current.tag):
        git("tag", "-a", current.tag, sha, "-m", "Hyvel " + current.name)
    if git("rev-parse", ref + "^{commit}") != sha:
        raise SystemExit(f"Local {current.tag} points at a different commit")
    git("push", push_url(), f"{ref}:{ref}")


def push_url():
    for remote in git("remote").splitlines():
        urls = git("remote", "get-url", "--push", "--all", remote).splitlines()
        if len(urls) == 1 and urls[0].removesuffix(".git") in (URL, f"git@github.com:{REPO}"):
            return urls[0]
    raise SystemExit(f"Add a Git remote for {REPO}")


def view(tag):
    return json.loads(gh("release", "view", tag, "--json", "tagName,isDraft,isPrerelease,name,body,assets"))


def compare(release, current, folder, draft):
    if (release["tagName"] != current.tag or release["isDraft"] is not draft or not release["isPrerelease"]
            or release["name"] != f"Hyvel {current.name} for Android"
            or release["body"].strip() != (folder / "notes.md").read_text().strip()):
        raise SystemExit("GitHub release metadata or signed notice differs")
    remaining = {a.name: a for a in (folder / "assets").iterdir()}
    if len({a["name"] for a in release["assets"]}) != len(release["assets"]):
        raise SystemExit("Duplicate release asset")
    for asset in release["assets"]:
        if (draft and asset["name"] in remaining and asset["state"] == "starter"
                and asset["size"] == 0 and not asset.get("digest")):
            continue
        file = remaining.pop(asset["name"], None)
        if (not file or asset["state"] != "uploaded" or asset["size"] != file.stat().st_size
                or asset["digest"] != "sha256:" + sha256(file)):
            raise SystemExit(f"Unexpected or mismatched GitHub asset {asset['name']}")
    return list(remaining.values())


def publish(folder, current):
    tag = current.tag
    releases = json.loads(gh("release", "list", "--limit", "100", "--json", "tagName"))
    if not any(r["tagName"] == tag for r in releases):
        gh("release", "create", tag, "--verify-tag", "--draft", "--prerelease",
           "--title", f"Hyvel {current.name} for Android", "--notes-file", folder / "notes.md",
           *sorted((folder / "assets").iterdir()))
    release = view(tag)
    if release["isDraft"]:
        missing = compare(release, current, folder, True)
        if missing:
            for asset in release["assets"]:
                if asset["state"] == "starter":
                    gh("api", "--method", "DELETE", f"repos/{REPO}/releases/assets/{int(asset['apiUrl'].rsplit('/', 1)[1])}")
            gh("release", "upload", tag, *missing)
            if compare(view(tag), current, folder, True):
                raise SystemExit("Draft is still incomplete")
        gh("release", "edit", tag, "--draft=false", "--prerelease")
        release = view(tag)
    if compare(release, current, folder, False):
        raise SystemExit("Published release is incomplete")


def download(url, dest):
    subprocess.run(["curl", "-fsSL", "--retry", "3", "--retry-all-errors", "--proto", "=https", "-A", "Hyvel",
                    "-H", "Cache-Control: no-cache", "-o", dest, url], check=True)


def check_feed(folder, current, actual):
    expected = entry(folder, current)
    assets = expected.pop("assets")
    if any(actual.get(key) != value for key, value in expected.items()):
        raise SystemExit("Public feed differs from the simulated release. Rerun release:ship")
    present = {a["name"]: a for a in actual["assets"]}
    if (len(actual["assets"]) != len(assets)
            or any(present.get(a["name"], {}).get(k) != v for a in assets for k, v in a.items())):
        raise SystemExit("Public feed assets differ from the simulated release")


def consumer(folder, current, builds):
    dest = folder / "consumer"
    dest.mkdir(exist_ok=True)
    feed = dest / "feed.json"

    def asset(file):
        target = dest / file.name
        download(f"{URL}/releases/download/{current.tag}/{file.name}", target)
        if target.read_bytes() != file.read_bytes():
            raise SystemExit(f"Public download differs for {file.name}")

    with ThreadPoolExecutor(4) as pool:
        downloads = [pool.submit(asset, f) for f in (folder / "assets").iterdir()]
        until = time.monotonic() + 90
        while True:
            download(FEED, feed)
            public = json.loads(feed.read_bytes())
            if public and public[0]["tag_name"] == current.tag or time.monotonic() >= until:
                break
            time.sleep(3)
        if not public:
            raise SystemExit("Empty public feed")
        check_feed(folder, current, public[0])
        updaters.check({k: v for k, v in builds.items() if k != current.tag},
                       feed, folder / "signer.der", current.apk, current.code)
        for task in downloads:
            task.result()


def cache_dir():
    return Path(os.environ.get("XDG_CACHE_HOME") or Path.home() / ".cache") / "hyvel/updaters"


def release(mode, root, expected=None):
    remote = refs()
    sha = remote["refs/heads/main"]
    if expected and sha != expected:
        raise SystemExit("Main moved beyond the merged commit")
    fetch([sha])
    current = at(sha)
    if tag_commit(remote, current.tag) not in (None, sha):
        raise SystemExit(f"{current.tag} already belongs to a different commit. Run mise run version X.Y.Z")
    folder = root / current.tag
    folder.mkdir(parents=True, exist_ok=True)
    cache = cache_dir()
    with (folder / "lock").open("a") as lock, ThreadPoolExecutor(2) as pool:
        fcntl.flock(lock, fcntl.LOCK_EX)
        feed_path = folder / "previous.json"
        previous = pool.submit(download, FEED, feed_path)
        job = ci_run(sha)
        if job["conclusion"] != "success":
            raise SystemExit(f"No green main push CI run for {sha}")
        run = str(job["databaseId"])
        print(f"{current.tag}, build {current.code}, {sha}, CI run {run}", flush=True)
        previous.result()
        feed = json.loads(feed_path.read_bytes())
        builds = pool.submit(updaters.compile_all, updater_refs(remote, current, sha, feed), cache)
        prepare(folder, current, sha, run, mode == "publish", feed)
        simulated = simulate(folder, current, feed)
        updaters.check(builds.result(), simulated, folder / "signer.der", current.apk, current.code)
        print(f"Prepared {folder}", flush=True)
        if mode == "prepare":
            return
        ensure_tag(current, sha)
        publish(folder, current)
        consumer(folder, current, builds.result())
        print(f"Checked {URL}/releases/tag/{current.tag}")


def check(folder):
    remote = refs()
    manifest = json.loads((folder / "assets/manifest.json").read_bytes())
    source = manifest["source"]
    sha = source["commit"]
    if source["repository"] != REPO or tag_commit(remote, source["tag"]) != sha:
        raise SystemExit("Expected a published Hyvel release at its recorded commit")
    fetch([sha])
    current = at(sha)
    assets = folder / "assets"
    apk = assets / current.apk
    simulated = folder / "simulated.json"
    feed = json.loads(simulated.read_bytes())
    names = {current.apk}
    if git("ls-tree", "--name-only", sha, "scripts/patches.py"):
        names.update(patches.bases(feed, current))
    if (current.tag != source["tag"] or {a.name for a in assets.iterdir()} != names | {"manifest.json", "SHA256SUMS"}
            or manifest["files"] != {name: sha256(assets / name) for name in names}):
        raise SystemExit("Published files differ from the release manifest")
    check_feed(folder, current, feed[0])
    real = folder / "consumer/feed.json"
    check_feed(folder, current, json.loads(real.read_bytes())[0])
    builds = updater_refs(remote, current, sha, feed)
    with TemporaryDirectory() as tmp:
        signer = Path(tmp) / "signer.der"
        signer.write_bytes(public_release.certificate(apk))
        compiled = updaters.compile_all(builds, cache_dir())
        updaters.check(compiled, simulated, signer, current.apk, current.code)
        del compiled[current.tag]
        updaters.check(compiled, real, signer, current.apk, current.code)


def sandbox(folder):
    return ["bwrap", "--ro-bind", "/", "/", "--dev", "/dev", "--proc", "/proc", "--tmpfs", "/tmp", "--bind", str(folder), str(folder)]


def dry_run(folder):
    folder = folder.resolve()
    folder.mkdir(parents=True, exist_ok=True)
    for name in ("tmp", "objects"):
        (folder / name).mkdir(exist_ok=True)
    env = dict(os.environ, TMPDIR=str(folder / "tmp"), XDG_CACHE_HOME=str(folder / "cache"),
               GRADLE_USER_HOME=str(folder / "gradle"), MISE_STATE_DIR=str(folder / "state"),
               MISE_CACHE_DIR=str(folder / "cache/mise"), GH_NO_UPDATE_NOTIFIER="1",
               GIT_OBJECT_DIRECTORY=str(folder / "objects"),
               GIT_ALTERNATE_OBJECT_DIRECTORIES=git("rev-parse", "--path-format=absolute", "--git-path", "objects"))
    os.execvpe("bwrap", [*sandbox(folder), sys.executable, "-B", "-m", "scripts.release", "prepare", str(folder)], env)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=["prepare", "publish", "ship", "dry-run", "check"], nargs="?", default="ship")
    parser.add_argument("folder", type=Path, nargs="?")
    args = parser.parse_args()
    if args.mode in ("dry-run", "check"):
        if not args.folder:
            parser.error(f"Use {args.mode} DIRECTORY")
        if args.mode == "check":
            return check(args.folder)
        dry_run(args.folder)
    release(args.mode, args.folder or Path(".reports/releases"))


if __name__ == "__main__":
    os.umask(0o077)
    main()
