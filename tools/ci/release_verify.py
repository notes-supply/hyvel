"""Read-only origin checks for promoting an existing CI artifact."""
import hashlib
import json
import os
import re
import subprocess
from pathlib import Path
import zipfile

import sharing_check

repo = os.environ["RELEASE_REPOSITORY"]
run = os.environ["RELEASE_CI_RUN"]
tag = os.environ["RELEASE_TAG"]
if not re.fullmatch(r"[\w.-]+/[\w.-]+", repo) or not run.isdecimal() or not re.fullmatch(r"v\d+\.\d+\.\d+(?:-[\w.]+)?", tag):
    raise SystemExit("Invalid release coordinates")

def api(path):
    return json.loads(subprocess.check_output(["gh", "api", f"repos/{repo}/{path}"], text=True))

candidate = api(f"actions/runs/{run}")
if (candidate["path"] != ".github/workflows/ci.yml" or candidate["head_branch"] != "main"
        or candidate["event"] != "push" or candidate["conclusion"] != "success"
        or candidate["head_repository"]["full_name"] != repo):
    raise SystemExit("Only successful main push CI runs from this repository can be promoted")
sha = subprocess.check_output(["git", "rev-parse", f"refs/tags/{tag}^{{commit}}"], text=True).strip()
if sha != candidate["head_sha"]:
    raise SystemExit("Tag differs from the tested commit")
subprocess.run(["git", "merge-base", "--is-ancestor", sha, "origin/main"], check=True)
artifacts = api(f"actions/runs/{run}/artifacts")["artifacts"]
apk, = [a for a in artifacts if a["name"] == "unsigned-apks" and not a["expired"]]
if not apk.get("digest", "").startswith("sha256:"):
    raise SystemExit("Missing immutable source artifact digest")
out = Path(".reports/release")
out.mkdir(parents=True, exist_ok=True)
(out / "source.json").write_text(json.dumps({"repository": repo, "run": run, "tag": tag,
    "commit": sha, "artifact_id": apk["id"], "artifact_digest": apk["digest"]}, indent=2) + "\n")
(out / "notes.md").write_text(f"Unsigned development artifacts from verified CI run {run}, commit `{sha}`.\n\n"
    "Sign offline with the existing development identity before installing. "
    "This is not a production release or a new signing identity.\n")
print(f"Verified {repo} {tag} at {sha}, artifact {apk['id']}")

# Fail closed on origin-archive mismatch; download-action only warns on mismatch.
archive = out / 'source-artifact.zip'
with archive.open('wb') as stream:
    subprocess.run(['gh', 'api', f'repos/{repo}/actions/artifacts/{apk["id"]}/zip'],
                   stdout=stream, check=True)
with archive.open('rb') as stream:
    digest = hashlib.file_digest(stream, 'sha256').hexdigest()
if 'sha256:' + digest != apk['digest']:
    raise SystemExit('Source artifact archive digest mismatch')
expected = {'app-release-unsigned.apk'}
with zipfile.ZipFile(archive) as zipped:
    if set(zipped.namelist()) != expected or len(zipped.infolist()) != 1:
        raise SystemExit('Unexpected source artifact entries')
    zipped.extractall(out / 'apks')
archive.unlink()
print('Verified source archive digest and extracted the APK')

# Only compare public Git paths. The verified source and the pinned dependency stay unchanged.
source = subprocess.check_output(["git", "show", f"{sha}:{sharing_check.MANIFEST}"], text=True)
sharing_check.report(sharing_check.pin(source))
