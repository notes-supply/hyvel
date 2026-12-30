"""One name and build number for Android, the release notes and GitHub."""
from dataclasses import dataclass
from pathlib import Path
import re
import subprocess
import sys
import xml.etree.ElementTree as ET

REPO = "notes-supply/hyvel"
URL = f"https://github.com/{REPO}"
MANIFEST = Path("blood/android/AndroidManifest.xml")
ANDROID = "{http://schemas.android.com/apk/res/android}"
NUMBER = r"(?:0|[1-9][0-9]*)"
VERSION = rf"{NUMBER}\.{NUMBER}\.{NUMBER}"
MAX_BUILD = 2_100_000_000


@dataclass(frozen=True)
class Version:
    name: str
    code: int

    def __post_init__(self):
        if not re.fullmatch(VERSION + "-alpha", self.name) or not 1 <= self.code <= MAX_BUILD:
            raise SystemExit("Expected X.Y.Z-alpha and a valid Android build number")
        if len(self.apk) > 255:
            raise SystemExit("Version too long for an APK filename")

    @property
    def tag(self):
        return "v" + self.name

    @property
    def apk(self):
        return f"hyvel-{self.name}-{self.code}.apk"

    @property
    def notes(self):
        return Path("releases") / (self.name + ".md")

    def follows(self, old):
        def parts(name):
            return tuple(map(int, name.removesuffix("-alpha").split(".")))

        if parts(self.name) <= parts(old.name) or self.code <= old.code:
            raise SystemExit(f"Expected a newer version and build than {old.name} ({old.code})")


def read(xml):
    root = ET.fromstring(xml)
    code = root.get(ANDROID + "versionCode", "")
    if root.tag != "manifest" or root.get("package") != "supply.notes.devkeyboard.dev" or not re.fullmatch("[1-9][0-9]*", code):
        raise SystemExit("Invalid Hyvel manifest or build number")
    return Version(root.get(ANDROID + "versionName", ""), int(code))


def bump(number):
    xml = MANIFEST.read_text()
    old = read(xml)
    new = Version(number + "-alpha", old.code + 1)
    new.follows(old)
    if new.notes.exists() or subprocess.check_output(["git", "tag", "--list", new.tag]):
        raise SystemExit(f"Tag or release notes already exist for {new.tag}")
    if subprocess.check_output(["git", "ls-remote", "--tags", URL, f"refs/tags/{new.tag}"]):
        raise SystemExit(f"{new.tag} already exists on GitHub")
    updated = xml.replace(f'android:versionName="{old.name}"', f'android:versionName="{new.name}"')
    updated = updated.replace(f'android:versionCode="{old.code}"', f'android:versionCode="{new.code}"')
    if read(updated) != new:
        raise SystemExit("Could not update AndroidManifest.xml")
    with new.notes.open("x") as notes:
        notes.write(f"""## Install

On public build 116 or later, open **Hyvel → About → Check for updates**. Tap **Download**, then **Install update**. On older public builds, download **{new.apk}** below and open it to upgrade in place.

If you use a privately signed development build, stay on that update channel. Android requires the same signing identity for an in-place update.
""")
    try:
        MANIFEST.write_text(updated)
    except OSError:
        new.notes.unlink()
        raise
    print(f"{new.name}, build {new.code}. Write the changes above ## Install in {new.notes}.")


if __name__ == "__main__":
    bump(sys.argv[1])
