"""Repository contracts that generic workflow/secret/link linters do not cover."""
import hashlib
import io
import json
import os
import re
import subprocess
import sys
import tempfile
import tomllib
import zipfile
from pathlib import Path

def require(condition, message):
    if not condition:
        raise SystemExit(message)


root = Path(__file__).resolve().parents[2]


def check():
    config = tomllib.loads((root / "mise.toml").read_text())
    require(config["tool_config"]["locked"], "Locked project tools required")
    typing = root / "data/typing"
    sums = {path.name: hashlib.sha256(path.read_bytes()).hexdigest() for path in typing.iterdir() if path.name != "SHA256SUMS"}
    require(sums == {name: digest for digest, name in map(str.split, (typing / "SHA256SUMS").read_text().splitlines())},
            "data/typing/SHA256SUMS has other files")
    for workflow in (root / ".github/workflows").glob("*.yml"):
        for action in re.findall(r"uses:\s*([^\s#]+)", workflow.read_text()):
            require(re.fullmatch(r"[\w./-]+@[0-9a-f]{40}", action), f"Unpinned action: {action}")
    private = subprocess.check_output(
        ["git", "ls-files", "--cached", "--ignored", "--exclude-from=.gitignore"], cwd=root, text=True
    )
    require(not private, f"Tracked files excluded by .gitignore:\n{private}")
    paths = subprocess.check_output(["git", "ls-files", "-z"], cwd=root).decode().split("\0")
    for relative in filter(None, paths):
        path = root / relative
        require(path.name not in {"Makefile", "justfile", "Justfile"}, relative)
        try:
            text = path.read_text()
        except UnicodeError:
            continue
        require(not re.search(r"discord(?:app)?\.com/channels/\d+/\d+", text), relative)
        require(not re.search(r"(?i)message[_ ]id[=: ]+\d{17,20}", text), relative)
        private = re.search(r"/home/(?!runner/)\w+/|/Users/\w+/|~/(?:work|worktrees|repos)/|~/\.local/share/hyvel", text)
        require(not private, f"{relative} names a folder of one computer: {private and private[0]}")
    print("Repository contracts passed")


def outside_app(paths):
    return all(
        ("/" not in name and name.endswith(".md"))
        or name in {"blood/AGENTS.md", "blood/android/README.md", "blood/edit/README.md",
                    ".github/workflows/release.yml", "tools/ci/public_release.py", "tools/ci/release_manifest.py",
                    "tools/ci/release_verify.py", "tools/ci/SignUpdate.java", "tools/ci/sharing_check.py"}
        or name.startswith(("docs/", "scripts/", "tests/ci/"))
        for name in paths
    )


def api(path):
    return json.loads(subprocess.check_output(
        ["gh", "api", f"repos/{os.environ['GITHUB_REPOSITORY']}/{path}"], timeout=10
    ))


def successful_runs(repo, event, sha):
    runs = api(f"actions/workflows/ci.yml/runs?event={event}&status=success&head_sha={sha}")
    for run in runs["workflow_runs"]:
        if (run["path"] == ".github/workflows/ci.yml" and run["event"] == event
                and run["conclusion"] == "success" and run["head_sha"] == sha
                and run["repository"]["id"] == repo and (run["head_repository"] or {}).get("id") == repo
                and (event != "push" or run["head_branch"] == "main")):
            yield run["id"]


def tested_build(repo, sha, tree, tag):
    for pr in api(f"commits/{sha}/pulls"):
        if (pr["merge_commit_sha"] != sha or not pr["merged_at"] or pr["base"]["ref"] != "main"
                or pr["base"]["repo"]["id"] != repo or (pr["head"]["repo"] or {}).get("id") != repo):
            continue
        head = pr["head"]["sha"]
        if api(f"git/commits/{head}")["tree"]["sha"] != tree:
            continue
        for run in successful_runs(repo, "pull_request", head):
            for artifact in api(f"actions/runs/{run}/artifacts")["artifacts"]:
                if (re.fullmatch(rf"native-{tree}-{re.escape(tag)}(-[a-f0-9]{{64}}){{2}}", artifact["name"])
                        and not artifact["expired"]
                        and re.fullmatch(r"sha256:[a-f0-9]{64}", artifact.get("digest") or "")):
                    return artifact
    return None


def git(*args):
    return subprocess.check_output(["git", *args], cwd=root).decode()


def plan(event, payload, sha, tree, tag):
    repo = payload["repository"]["id"]
    if f'refs/tags/{tag}"' not in (root / "blood/package.lock").read_text():
        return "all", None
    if event == "pull_request" and payload["pull_request"]["base"]["ref"] == "main":
        base = payload["pull_request"]["base"]["sha"]
        mode = "repository"
    elif event == "push" and payload["ref"] == "refs/heads/main":
        artifact = tested_build(repo, sha, tree, tag)
        if artifact:
            return "package", artifact
        base = payload["before"]
        mode = "package"
    else:
        return "all", None
    if base == git("rev-parse", "HEAD^1").strip():
        paths = git("diff", "--no-renames", "--name-only", "-z", base, "HEAD").split("\0")[:-1]
        if outside_app(paths) and any(successful_runs(repo, "push", base)):
            return mode, None
    return "all", None


def warm_tests(tag, lock):
    caches = api("actions/caches?ref=refs/heads/main&per_page=100")["actions_caches"]
    keys = [cache["key"] for cache in caches if cache["ref"] == "refs/heads/main"]
    return all(any(key.startswith(f"store-v2-{lane}-{tag}-{lock}-") for key in keys)
               for lane in ("Blood", "Robolectric"))


def choose_lanes():
    tag = subprocess.check_output(
        ["gh", "release", "view", "-R", "anomalyco/blood", "--json", "tagName", "--jq", ".tagName"], text=True
    ).strip()
    require(re.fullmatch(r"v\d+\.\d+\.\d+", tag), "Unexpected Blood release")
    tree = git("rev-parse", "HEAD^{tree}").strip()
    payload = json.loads(Path(os.environ["GITHUB_EVENT_PATH"]).read_text())
    try:
        mode, artifact = plan(os.environ["GITHUB_EVENT_NAME"], payload, os.environ["GITHUB_SHA"], tree, tag)
        if mode == "package" and not warm_tests(tag, os.environ["LOCK"]):
            print("Building the missing main test caches for future pull requests.")
            mode = "all"
    except (OSError, ValueError, KeyError, TypeError, subprocess.SubprocessError):
        print("Could not confirm previous checks. Running all lanes.")
        mode, artifact = "all", None
    print(f"CI for {tree} with Blood {tag}: {mode}")
    with open(os.environ["GITHUB_OUTPUT"], "a") as out:
        print(f"mode={mode}\ntag={tag}\ntree={tree}", file=out)
        if artifact:
            _, native, speech = artifact["name"].rsplit("-", 2)
            print(f"native={native}\nspeech={speech}", file=out)
            print(f"artifact={artifact['id']}\ndigest={artifact['digest']}", file=out)


def unpack_native(data, digest, cache, native, speech):
    require("sha256:" + hashlib.sha256(data).hexdigest() == digest, "Wrong native archive digest")
    require(all(re.fullmatch(r"[a-f0-9]{64}", key) for key in (native, speech)), "Unexpected library key")
    libraries = {
        f"native/{native}": [".sums", "libhyvel.so"],
        f"speech/{speech}": [".sums", "libspeech.so", "libtiny.so", "libwhistle.so"],
    }
    with zipfile.ZipFile(io.BytesIO(data)) as archive:
        expected = [f"{folder}/{name}" for folder, files in libraries.items() for name in files]
        require(sorted(archive.namelist()) == sorted(expected), "Unexpected native archive entries")
        for folder, files in libraries.items():
            path = cache / folder
            if path.exists():
                continue
            path.parent.mkdir(parents=True, exist_ok=True)
            with tempfile.TemporaryDirectory(dir=path.parent) as work:
                for name in files:
                    (Path(work) / name).write_bytes(archive.read(f"{folder}/{name}"))
                Path(work).rename(path)


def restore_native():
    data = subprocess.check_output([
        "gh", "api", f"repos/{os.environ['GITHUB_REPOSITORY']}/actions/artifacts/{os.environ['ARTIFACT']}/zip"
    ])
    unpack_native(data, os.environ["DIGEST"], Path.home() / ".cache/hyvel", os.environ["NATIVE"], os.environ["SPEECH"])


if __name__ == "__main__":
    if sys.argv[1:] == ["plan"]:
        choose_lanes()
    elif sys.argv[1:] == ["restore-native"]:
        restore_native()
    else:
        check()
