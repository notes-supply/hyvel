"""Pinned SDK provisioning invoked by `mise run setup:android`."""
import os
import subprocess
from pathlib import Path

PLATFORM = ("platforms;android-36", "build-tools;36.0.0")
NATIVE = ("ndk;28.2.13676358", "cmake;3.22.1")


def missing(sdk, native):
    return [package for package in PLATFORM + (NATIVE if native else ())
            if not sdk.joinpath(*package.split(";"), "source.properties").is_file()]


def install():
    sdk = Path(os.environ["ANDROID_HOME"]).resolve()
    packages = missing(sdk, os.environ.get("HYVEL_SDK") != "platform")
    if not packages:
        return
    sdk.mkdir(parents=True, exist_ok=True)
    command = ["sdkmanager", f"--sdk_root={sdk}"]
    # sdkmanager reads multiple prompts; avoid the SIGPIPE status of `yes | ...`.
    subprocess.run(command + ["--licenses"], input="y\n" * 100, text=True, check=True)
    subprocess.run(command + packages, check=True)


if __name__ == "__main__":
    install()
