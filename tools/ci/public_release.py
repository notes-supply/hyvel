import base64
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys
from zipfile import ZipFile

PUBLIC_CERT = "bcaeeaa36a3d9d416445f11020dd5e091655984360799a39af41d206797c8e7a"
PACKAGE = "supply.notes.devkeyboard.dev"
UNSIGNED = "apks/app-release-unsigned.apk"


def sha256(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def compare(unsigned, signed):
    with ZipFile(unsigned) as before, ZipFile(signed) as after:
        names = before.namelist()
        if names != after.namelist() or len(set(names)) != len(names):
            raise SystemExit("Unexpected or duplicate APK entries")
        for name in names:
            if before.read(name) != after.read(name):
                raise SystemExit(f"APK payload changed in {name}")


def certificate(signed):
    tools = Path(os.environ["ANDROID_HOME"]) / "build-tools/36.0.0"
    report = subprocess.check_output([tools / "apksigner", "verify", "--print-certs", "--print-certs-pem", signed], text=True)
    if re.findall(r"^Signer #\d+ certificate SHA-256 digest: (.+)$", report, re.M) != [PUBLIC_CERT]:
        raise SystemExit("Expected the public Hyvel signing certificate")
    pem, = re.findall(r"-----BEGIN CERTIFICATE-----(.*?)-----END CERTIFICATE-----", report, re.S)
    der = base64.b64decode(pem)
    if hashlib.sha256(der).hexdigest() != PUBLIC_CERT:
        raise SystemExit("Unexpected certificate")
    return der


def public_manifest(candidate, signed, signer=None):
    ci = json.loads((candidate / "manifest.json").read_text())
    source = ci["source"]
    unsigned = candidate / UNSIGNED
    if ci["files"] != {UNSIGNED: sha256(unsigned)}:
        raise SystemExit("Unsigned APK differs from the verified manifest")
    tools = Path(os.environ["ANDROID_HOME"]) / "build-tools/36.0.0"
    der = certificate(signed)
    if signer:
        signer.write_bytes(der)
    info = subprocess.check_output([tools / "aapt2", "dump", "badging", signed], text=True)
    package = re.match(r"package: name='([^']+)' versionCode='([1-9]\d*)' versionName='([^']+)'", info)
    if not package or package[1] != PACKAGE or source["tag"] != "v" + package[3]:
        raise SystemExit("Package or tag differs from the verified release")
    if signed.name != f"hyvel-{package[3]}-{package[2]}.apk":
        raise SystemExit("APK filename differs from the version and build")
    compare(unsigned, signed)
    # One libhyvel.so, for arm64 alone, stored and aligned for 16 KB pages, and every name that phones remember.
    subprocess.run(["blood/android/check.sh", signed], check=True)
    return dict(source=source, unsigned_files=ci["files"], signing_certificate_sha256=PUBLIC_CERT,
                files={signed.name: sha256(signed)}, package=PACKAGE,
                versionCode=int(package[2]), versionName=package[3])


def write(signed, manifest, patches=()):
    for name in patches:
        manifest["files"][name] = sha256(signed.with_name(name))
    outputs = {
        signed.with_name("manifest.json"): json.dumps(manifest, indent=2) + "\n",
        signed.with_name("SHA256SUMS"): "".join(f"{digest}  {name}\n" for name, digest in manifest["files"].items()),
    }
    for path, content in outputs.items():
        if path.exists() and path.read_text() != content:
            raise SystemExit(f"Use a clean release directory. Found a different {path.name}")
    for path, content in outputs.items():
        if not path.exists():
            with path.open("x") as stream:
                stream.write(content)


if __name__ == "__main__":
    apk = Path(sys.argv[1]).resolve(strict=True)
    write(apk, public_manifest(Path(".reports/release"), apk))
