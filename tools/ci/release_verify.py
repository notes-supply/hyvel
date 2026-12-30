"""Read-only origin checks for promoting an existing CI artifact."""
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import zipfile

from tools.ci import sharing_check


def source(repo, run, tag, sha, main):
    if (not re.fullmatch(r"[\w.-]+/[\w.-]+", repo) or not re.fullmatch("[0-9]+", run)
            or not re.fullmatch(r"v\d+\.\d+\.\d+(?:-[\w.]+)?", tag)):
        raise SystemExit("Invalid release coordinates")

    def api(path):
        return json.loads(subprocess.check_output(["gh", "api", f"repos/{repo}/{path}"]))

    candidate = api(f"actions/runs/{run}")
    if (candidate["path"] != ".github/workflows/ci.yml" or candidate["head_branch"] != "main"
            or candidate["event"] != "push" or candidate["conclusion"] != "success"
            or candidate["head_repository"]["full_name"] != repo):
        raise SystemExit("Only successful main push CI runs from this repository can be promoted")
    if sha != candidate["head_sha"]:
        raise SystemExit("Release differs from the tested commit")
    subprocess.run(["git", "merge-base", "--is-ancestor", sha, main], check=True)
    artifacts = api(f"actions/runs/{run}/artifacts")["artifacts"]
    matches = [a for a in artifacts if a["name"] == "unsigned-apks" and not a["expired"]]
    if len(matches) != 1 or not re.fullmatch("sha256:[a-f0-9]{64}", matches[0].get("digest") or ""):
        raise SystemExit("Expected one unexpired unsigned-apks artifact with an immutable digest")
    apk = matches[0]
    return {"repository": repo, "run": run, "tag": tag, "commit": sha,
            "artifact_id": apk["id"], "artifact_digest": apk["digest"]}


def download(verified, out, keep=False):
    repo, run, sha = (verified[k] for k in ("repository", "run", "commit"))
    out.mkdir(parents=True, exist_ok=True)
    archive = out / "source-artifact.zip"
    if not keep or not archive.exists():
        part = out / "source-artifact.part"
        with part.open("wb") as stream:
            subprocess.run(["gh", "api", f'repos/{repo}/actions/artifacts/{verified["artifact_id"]}/zip'],
                           stdout=stream, check=True)
        part.replace(archive)
    with archive.open("rb") as stream:
        digest = hashlib.file_digest(stream, "sha256").hexdigest()
    if "sha256:" + digest != verified["artifact_digest"]:
        archive.unlink()
        raise SystemExit("Source artifact archive digest mismatch")
    with zipfile.ZipFile(archive) as zipped:
        if zipped.namelist() != ["app-release-unsigned.apk"]:
            raise SystemExit("Unexpected source artifact entries")
        zipped.extractall(out / "apks")
    if not keep:
        archive.unlink()
    (out / "source.json").write_text(json.dumps(verified, indent=2) + "\n")
    (out / "notes.md").write_text(f"Unsigned development artifacts from verified CI run {run}, commit `{sha}`.\n\n"
        "Sign offline with the existing development identity before installing. "
        "This is not a production release or a new signing identity.\n")
    print(f"Verified {repo} {verified['tag']} at {sha}, artifact {verified['artifact_id']}")
    sharing_check.report(sha)


if __name__ == "__main__":
    tag = os.environ["RELEASE_TAG"]
    sha = subprocess.check_output(["git", "rev-parse", "--verify", f"refs/tags/{tag}^{{commit}}"], text=True).strip()
    download(source(os.environ["RELEASE_REPOSITORY"], os.environ["RELEASE_CI_RUN"], tag, sha, "origin/main"),
             Path(".reports/release"))
