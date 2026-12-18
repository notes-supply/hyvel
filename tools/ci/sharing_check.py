"""Advisory release check. Compare upstream paths without loading upstream code."""
import json
from pathlib import Path
import re
import subprocess
import tomllib

UPSTREAM = "notes-supply/sharing-is-caring"
MANIFEST = "crates/core/Cargo.toml"


def pin(source):
    dep = tomllib.loads(source)["dependencies"]["sharing-links"]
    if dep.get("git") != f"https://github.com/{UPSTREAM}.git" or not re.fullmatch(r"[a-f0-9]{40}", dep["rev"]):
        raise ValueError("Expected the pinned sharing-links source")
    return dep["rev"]


def changed(result):
    if result["status"] == "identical":
        return False
    files = result["files"]
    # GitHub's compare endpoint lists at most 300 files. Never report a partial diff as current.
    if result["status"] != "ahead" or not 0 < len(files) < 300:
        return True
    return any(
        name.startswith("links/") or name in {"assets/languages.txt", "assets/openapi.json", "src/providers/translation.rs"}
        for file in files for name in (file["filename"], file.get("previous_filename", ""))
    )


def report(commit=None):
    compare = UPSTREAM
    try:
        source = (Path(MANIFEST).read_text() if commit is None else subprocess.check_output(
            ["git", "show", f"{commit}:{MANIFEST}"], text=True, timeout=15, stderr=subprocess.DEVNULL
        ))
        revision = pin(source)
        compare = f"{UPSTREAM}/compare/{revision}...main"
        # Only the public repository and pinned commit leave the release machine.
        data = subprocess.check_output(
            ["gh", "api", f"repos/{compare}?per_page=1"], timeout=15, stderr=subprocess.DEVNULL
        )
        result = json.loads(data)
        if result["base_commit"]["sha"] != revision:
            raise ValueError("Unexpected comparison base")
        if not changed(result):
            print(f"sharing.sh parser and language list current at {revision[:10]}")
            return
        message = "Review upstream sharing.sh changes before the next parser update."
    except (OSError, subprocess.SubprocessError, KeyError, TypeError, ValueError, AttributeError):
        message = "Could not check the sharing.sh parser. Retry with mise run sharing:check."
    print(f"::warning::{message} https://github.com/{compare}")


if __name__ == "__main__":
    report()
