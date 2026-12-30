"""Compile each installed updater once. Run its checks for every feed."""
from concurrent.futures import ThreadPoolExecutor
import fcntl
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
from tempfile import TemporaryDirectory

from tools.ci.public_release import sha256

JAVA = "v0.7.71-alpha"
BLOOD = "v0.8.0-alpha"
HARNESS = Path(__file__).resolve().with_name("updater")
JSON_SHA = "3cf6cd6892e32e2b4c1c39e0f52f5248a2f5b37646fdfbb79a66b46b618414ed"


def output(*args, **kwargs):
    return subprocess.check_output(args, text=True, **kwargs).strip()


def build_java(src, dest, jar, env):
    dep = dest / "json.jar"
    cached = Path.home() / ".gradle/caches/modules-2/files-2.1/org.json/json/20240303"
    local = next(cached.glob("*/json-20240303.jar"), None)
    if local:
        shutil.copyfile(local, dep)
    else:
        subprocess.run(["curl", "-fsS", "-o", dep,
                        "https://repo.maven.apache.org/maven2/org/json/json/20240303/json-20240303.jar"], check=True)
    if sha256(dep) != JSON_SHA:
        raise SystemExit("Unexpected org.json digest")
    android = src / "android"
    subprocess.run(["./gradlew", "-q", "--console=plain", ":app:compileReleaseJavaWithJavac"],
                   cwd=android, env=env, check=True)
    classes = android / "app/build/intermediates/javac/release/compileReleaseJavaWithJavac/classes"
    shutil.copytree(classes, dest / "classes")
    subprocess.run(["javac", "-nowarn", "--release", "17", "-cp", f"{dep}:{classes}:{jar}",
                    "-d", dest / "classes", HARNESS / "Legacy.java"], check=True)


def build_blood(src, dest, final, env):
    blood = src / "blood"
    android = blood / "android"
    env["MISE_TRUSTED_CONFIG_PATHS"] = str(src)
    for name in ("ReleaseCheck.java", "Compile.java"):
        shutil.copyfile(HARNESS / name, android / "test/supply/notes/hyvel" / name)
    subprocess.run(["blood", "pkg", "fetch"], cwd=blood, env=env, check=True)
    subprocess.run(["./test.sh", "Compile"], cwd=android, env=env, check=True)
    out = Path((android / "runtime").read_text())
    for name in ("classes", "assets", "com"):
        shutil.copytree(out / name, dest / name)
    for name in ("libhyvel.so", "libspeech.so", "signer.p12", "app.apk", "res.apk"):
        if (out / name).exists():
            shutil.copyfile(out / name, dest / name)
    config = dest / "com/android/tools/test_config.properties"
    config.write_text(config.read_text().replace(str(out), str(final)).replace(str(android), str(final)))
    for name in ("jars.sh", "jars.txt", "env.sh", "AndroidManifest.xml"):
        shutil.copy(android / name, dest / name)
    if (src / "android/app/build.gradle").exists():
        (dest / "android/app").mkdir(parents=True)
        shutil.copy(src / "android/app/build.gradle", dest / "android/app/build.gradle")
        env_sh = dest / "env.sh"
        env_sh.write_text(env_sh.read_text().replace("../../android/app/build.gradle", "android/app/build.gradle"))
    shutil.copy(src / "mise.toml", dest)
    shutil.copy(src / "mise.lock", dest)


def checksums(folder):
    return {str(p.relative_to(folder)): sha256(p) for p in folder.rglob("*")
            if p.is_file() and p.name != ".sums"}


def compile_one(tag, commit, cache, jar, tools, env):
    tree = output("git", "rev-parse", f"{commit}^{{tree}}")
    key = hashlib.sha256((tree + tools + str(cache)).encode())
    for source in sorted(HARNESS.glob("*.java")) + [Path(__file__)]:
        key.update(source.read_bytes())
    if tag != JAVA:
        lockfile = output("git", "show", f"{tree}:blood/package.lock")
        version = re.search(r'"refs/tags/v([0-9.]+)"', lockfile)[1]
        env.update(BLOOD_TOOLCHAIN=version, BLOOD_TOOLCHAIN_AUTO="1")
        key.update(output("blood", "--version", env=env).encode())
        compiler = Path.home() / ".blood/toolchains" / ("v" + version) / "blood"
        if compiler.exists():
            key.update(sha256(compiler).encode())
    folder = cache / f"{tag}-{key.hexdigest()}"
    with folder.with_name(folder.name + ".lock").open("a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        if folder.is_dir():
            sums = folder / ".sums"
            if sums.is_file() and sums.read_text() == json.dumps(checksums(folder), sort_keys=True):
                return folder
            shutil.rmtree(folder)
        print(f"Compiling updater of {tag} at {tree[:10]}", flush=True)
        with TemporaryDirectory(dir=cache) as tmp:
            src, dest = Path(tmp) / "src", Path(tmp) / "runtime"
            src.mkdir()
            dest.mkdir()
            with subprocess.Popen(["git", "archive", tree], stdout=subprocess.PIPE) as archive:
                subprocess.run(["tar", "-x", "-C", src], stdin=archive.stdout, check=True)
                if archive.wait():
                    raise SystemExit(f"Could not read the tree of {tag}")
            if tag == JAVA:
                build_java(src, dest, jar, env)
            else:
                build_blood(src, dest, folder, env)
            (dest / ".sums").write_text(json.dumps(checksums(dest), sort_keys=True))
            dest.rename(folder)
    return folder


def environment():
    return {k: v for k, v in os.environ.items()
            if not k.startswith(("HYVEL_", "GH_TOKEN", "GITHUB_TOKEN", "GIT_", "BLOOD_"))}


def compile_all(refs, cache):
    cache = cache.resolve()
    cache.mkdir(parents=True, exist_ok=True)
    sdk = Path(os.environ["ANDROID_HOME"])
    jar = sdk / "platforms/android-36/android.jar"
    env = environment()
    jdk = Path(env["JAVA_HOME"])
    tools = output("clang", "--version") + output("javac", "-version") + str(sdk)
    for tool in (jar, sdk / "build-tools/36.0.0/aapt2", jdk / "release", jdk / "bin/java", jdk / "bin/javac",
                 jdk / "lib/modules", Path(shutil.which("clang")), Path(shutil.which("ar"))):
        tools += sha256(tool)
    flags = ("JAVA_", "JDK_", "_JAVA_", "CFLAGS", "CPATH", "LIBRARY_PATH", "LD_", "GRADLE_OPTS")
    tools += json.dumps({k: v for k, v in env.items() if k.startswith(flags)}, sort_keys=True)
    with ThreadPoolExecutor(len(refs)) as pool:
        builds = {tag: pool.submit(compile_one, tag, commit, cache, jar, tools, env.copy())
                  for tag, commit in refs.items()}
        return {tag: build.result() for tag, build in builds.items()}


def run_one(tag, folder, env):
    jar = Path(os.environ["ANDROID_HOME"]) / "platforms/android-36/android.jar"
    if tag == JAVA:
        args = ["-cp", f"json.jar:classes:{jar}", "supply.notes.devkeyboard.Legacy"]
    else:
        env["MISE_TRUSTED_CONFIG_PATHS"] = str(folder)
        libs = output("./jars.sh", cwd=folder, env=env)
        jars = Path(env.get("XDG_CACHE_HOME") or Path.home() / ".cache") / "hyvel/jars"
        args = ["-XX:MaxRAMPercentage=12", "--add-opens", "java.base/java.io=ALL-UNNAMED",
                f"-Djava.library.path={folder}", "-Drobolectric.graphicsMode=NATIVE",
                "-Drobolectric.offline=true", f"-Drobolectric.dependency.dir={jars}",
                "-cp", f"classes:.:{libs}:{jar}", "org.junit.runner.JUnitCore", "supply.notes.hyvel.ReleaseCheck"]
    result = subprocess.run(["java", *args], cwd=folder, env=env, text=True, stdout=subprocess.PIPE,
                            stderr=subprocess.STDOUT)
    if result.returncode or (tag != JAVA and "OK (1 test)" not in result.stdout):
        raise SystemExit(f"{result.stdout}\nThe updater of {tag} rejected {env['FEED']}")
    print(f"{tag} accepted {env['APK']} on {env['FEED']}", flush=True)


def check(builds, feed, signer, apk, code):
    env = dict(environment(), FEED=str(feed.resolve()), SIGNER=str(signer.resolve()), APK=apk, CODE=str(code))
    with ThreadPoolExecutor(len(builds)) as pool:
        tasks = [pool.submit(run_one, tag, folder, env.copy()) for tag, folder in builds.items()]
        for task in tasks:
            task.result()
