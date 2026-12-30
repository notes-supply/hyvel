"""Produce Android updates from the last three public APKs and from no APK at all."""
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import re
import struct
import subprocess
import sys
from tempfile import TemporaryDirectory
import zlib

from scripts.version import URL
from tools.ci.public_release import sha256

BSDIFF = "bsdiff4==1.4.4 --hash=sha256:e47cf1d49818ac0a73d455eead8b73b4c5466fb7927a9306b35ac1c4bd1882f3"


def bases(feed, current):
    previous = [r for r in feed if not r["draft"] and r["tag_name"] != current.tag]
    result = {"full.patch": None}
    for release in previous[:3]:
        tag = release["tag_name"]
        apks = [a for a in release["assets"] if a["name"].endswith(".apk")]
        if len(apks) != 1:
            raise SystemExit(f"Expected one public APK for {tag}")
        apk = apks[0]
        name = apk["name"]
        match = re.fullmatch(r"hyvel-(\d+\.\d+\.\d+-alpha)-([1-9]\d*)\.apk", name)
        if (not match or tag != "v" + match[1] or int(match[2]) >= current.code
                or apk["state"] != "uploaded" or not 0 < apk["size"] <= 256 << 20
                or apk["browser_download_url"] != f"{URL}/releases/download/{tag}/{name}"):
            raise SystemExit(f"Unexpected base APK for {tag}")
        result[f"from-{match[2]}.patch"] = apk
    if len(result) != 4:
        raise SystemExit("Expected three different public builds")
    return result


def pack(bsdiff, old, target):
    if old:
        control, changes, extra = bsdiff.core.diff(old.read_bytes(), target)
        steps = bytearray()
        at = 0
        for add, copy, jump in bsdiff.format.unpack_control_block(control):
            if add or copy:
                steps.extend(struct.pack(">III", at, add, copy))
            at += add + jump
    else:
        steps, changes, extra = struct.pack(">III", 0, 0, len(target)), b"", target
    a, b, c = (zlib.compress(data, 9) for data in (steps, changes, extra))
    header = struct.pack(">II", 40 + len(a), 40 + len(a) + len(b))
    return header + (bytes.fromhex(sha256(old)) if old else bytes(32)) + a + b + c


def prepare(signed, feed, current, download):
    inputs = bases(feed, current)
    folder = signed.parent.parent / "bases"
    folder.mkdir(exist_ok=True)
    target = signed.read_bytes()

    def make(name):
        old = None
        if asset := inputs[name]:
            old = folder / asset["name"]
            source = old if old.exists() else old.with_suffix(".part")
            if source != old:
                download(asset["browser_download_url"], source)
            if source.stat().st_size != asset["size"] or "sha256:" + sha256(source) != asset["digest"]:
                raise SystemExit(f"Wrong base for {name}")
            if source != old:
                source.replace(old)
        patch = signed.with_name(name)
        data = pack(bsdiff4, old, target)
        if len(data) >= len(target):
            raise SystemExit(f"{name} would not save any bytes")
        if patch.exists():
            if patch.read_bytes() != data:
                raise SystemExit(f"Different {name} in release directory")
        else:
            part = folder / name
            part.write_bytes(data)
            part.replace(patch)
        return old or "", patch

    with TemporaryDirectory() as work, ThreadPoolExecutor(4) as pool:
        subprocess.run([sys.executable, "-I", "-m", "pip", "--disable-pip-version-check", "install", "-q",
                        "--target", work, "--no-deps", "--only-binary=:all:", "--require-hashes", "-r", "/dev/stdin"],
                       input=BSDIFF, text=True, check=True)
        sys.path.insert(0, work)
        try:
            import bsdiff4
        finally:
            sys.path.remove(work)
        tasks = [pool.submit(make, name) for name in inputs]
        subprocess.run(["javac", "-d", work, "blood/android/java/supply/notes/hyvel/Patch.java",
                        "scripts/CheckPatch.java"], check=True)
        args = [arg for task in tasks for arg in task.result()]
        subprocess.run(["java", "-cp", work, "supply.notes.hyvel.CheckPatch", signed,
                        Path(work) / "rebuilt.apk", *args], check=True)
    return list(inputs)
