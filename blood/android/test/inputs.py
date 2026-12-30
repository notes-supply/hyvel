import hashlib
import os
import shutil
import subprocess
import sys
from functools import cache
from pathlib import Path


@cache
def file(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").digest()


def digest(*values):
    h = hashlib.sha256()
    for value in values:
        h.update(os.fsencode(value) + b"\0")
        if isinstance(value, Path):
            if value.is_dir():
                h.update(digest(*sorted(value.iterdir())).encode())
            else:
                h.update(file(value))
                h.update(bytes([os.access(value, os.X_OK)]))
    return h.hexdigest()


def env(*names):
    return digest(*(name + "=" + os.environ[name] for name in sorted(os.environ) if name.startswith(names)))


os.chdir(Path(__file__).resolve().parents[2])
android = Path("android")
mode, version, tools, jar = sys.argv[1:]
sdk = Path(tools)
jdk = Path(os.environ["JAVA_HOME"])
blood = subprocess.check_output(["blood", "--version"], text=True).strip()
compiler = Path.home() / ".blood/toolchains" / ("v" + blood.split()[1])
sources = []
for root, dirs, names in os.walk("."):
    dirs[:] = [d for d in dirs if Path(root, d) not in (Path(".blood"), android / "out", Path("tools/out"))]
    sources.extend(Path(root, name) for name in names if name.endswith((".blood", ".c", ".h")))
common = digest(Path(__file__), Path("../mise.toml"), Path("../mise.lock"), Path("package.lock"),
                blood, Path(shutil.which("blood")), compiler / "blood", Path(shutil.which("clang")),
                env("BLOOD_", "CC", "CFLAGS", "CPATH", "LIBRARY_PATH", "LD_", "LANG", "LC_", "TZ"))
code = digest(common, *sorted(sources))
shipping = digest(common, *sorted(path for path in sources if not path.name.endswith("_tests.blood") and android / "test" not in path.parents))
java = digest(android / "env.sh", jdk / "release", jdk / "bin/java", jdk / "bin/javac", jdk / "lib/modules",
              jdk / "lib/server/libjvm.so", Path(jar), env("JDK_", "_JAVA_OPTIONS", "JAVA_TOOL_OPTIONS"))
app = digest(java, sdk / "aapt2", android / "app.sh", android / "assets.sh", android / "notices.py",
             android / "AndroidManifest.xml", android / "res", Path("tools/files.sh"), shipping,
             Path("../data"), Path("../licenses"),
             Path(f"../releases/{version}.md"), compiler / "LICENSE", compiler / "THIRD-PARTY-NOTICES.md",
             compiler / "UNICODE-LICENSE.txt", common, env("HYVEL_GIPHY_API_KEY"))
if mode == "tests":
    flags = digest(android / "test.sh", android / "env.sh")
    native = digest(flags, shipping, jdk / "include", android / "test/fake", Path(shutil.which("ar")))
    classes = digest(flags, java, android / "jars.sh", android / "jars.txt", android / "java", android / "test")
    suite = digest(classes, app, native, android / "moving", jdk / "bin/keytool", env("HYVEL_SEED", "HYVEL_ROUNDS"))
    print(native, digest(flags, app), classes, suite)
elif mode == "commit":
    ndk = Path(os.environ["ANDROID_NDK_HOME"])
    llvm = ndk / "toolchains/llvm/prebuilt/linux-x86_64/bin"
    cmake = Path(os.environ["ANDROID_HOME"]) / "cmake/3.22.1/bin"
    gate = digest(Path("tools/commit.sh"), Path("tools/check.sh"))
    listed = subprocess.check_output(["git", "ls-files", "-z", "--cached", "--others", "--exclude-standard", "--", ".", "../data"])
    files = (Path(os.fsdecode(name)) for name in listed.split(b"\0") if name)
    tests = digest(code, *sorted(path for path in files if path.suffix != ".md" and path.is_file()))
    apk = digest(gate, app, Path(shutil.which("zip")), Path(shutil.which("unzip")), android / "java", android / "speech", Path("../third_party"),
                 *sorted(android.glob("*.sh")), *sorted(android.glob("*.py")), android / "names.txt",
                 cmake / "cmake", cmake / "ninja", ndk / "source.properties", ndk / "build/cmake",
                 llvm / "clang", llvm / "ld.lld", llvm / "llvm-ar", llvm / "llvm-readelf", llvm / "llvm-strip",
                 llvm / "aarch64-linux-android31-clang++", jdk / "lib/jrt-fs.jar",
                 jdk / "bin/jar", jdk / "bin/jlink", jdk / "bin/jmod", jdk / "bin/keytool",
                 sdk / "d8", sdk / "lib/d8.jar", sdk / "dexdump", sdk / "apksigner", sdk / "lib/apksigner.jar",
                 sdk / "zipalign", Path(jar).parent / "core-for-system-modules.jar", Path(jar).parent / "data/api-versions.xml")
    print(tests, apk)
else:
    raise ValueError(mode)
