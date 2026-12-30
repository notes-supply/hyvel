"""Bind the APK payload to one reviewable immutable promotion manifest."""
import hashlib
import json
import os
from pathlib import Path
import zipfile


def write(root, report=False):
    files = sorted(root.glob("apks/**/*.apk"))
    if [p.name for p in files] != ["app-release-unsigned.apk"]:
        raise SystemExit("Expected exactly the keyboard unsigned APK")
    for path in files:
        with zipfile.ZipFile(path) as apk:
            if "AndroidManifest.xml" not in apk.namelist():
                raise SystemExit(f"Not an APK: {path}")
    source = json.loads((root / "source.json").read_text())
    manifest = root / "manifest.json"
    manifest.write_text(json.dumps({"source": source, "files": {
        p.relative_to(root).as_posix(): hashlib.sha256(p.read_bytes()).hexdigest() for p in files
    }}, indent=2) + "\n")
    digest = hashlib.sha256(manifest.read_bytes()).hexdigest()
    if report and "GITHUB_OUTPUT" in os.environ:
        with open(os.environ["GITHUB_OUTPUT"], "a") as output:
            output.write(f"digest={digest}\n")
    print(f"Verified the APK payload; manifest digest {digest}")


if __name__ == "__main__":
    write(Path(".reports/release"), report=True)
