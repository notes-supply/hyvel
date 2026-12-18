"""Same-runner, same-harness base/candidate comparison. Invoked by Mise."""
import io
import json
import os
import re
import shutil
import subprocess
import sys
import tarfile
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
EXPECTED = {"tap_json.default", "snapshot_json.default", "config_parse.default",
            "emoji_search.english", "emoji_search.swedish"}
LIMIT = 10.0


def counters(output, comparison=False):
    results = {}
    for line in output.splitlines():
        record = json.loads(line)
        identity = f"{record['function_name']}.{record['id']}"
        if identity in results:
            raise ValueError(f"Duplicate benchmark: {identity}")
        profile, = record["profiles"]
        if profile["tool"] != "Callgrind":
            raise ValueError("Expected Callgrind counters")
        values = profile["data"]["total"]["metrics"]["Ir"]["values"]
        if not isinstance(values.get("new"), int) or values["new"] <= 0:
            raise ValueError(f"Missing candidate instructions: {identity}")
        if comparison and (not isinstance(values.get("old"), int) or values["old"] <= 0):
            raise ValueError(f"Missing base instructions: {identity}")
        results[identity] = values
    if results.keys() != EXPECTED:
        raise ValueError(f"Benchmark coverage mismatch: {sorted(results)}")
    return results


def main(base, *, fetch_base=False):
    if not re.fullmatch(r"[0-9a-f]{40}", base):
        raise ValueError("Base must be a full Git commit SHA")
    subprocess.run(["git", "cat-file", "-e", f"{base}^{{commit}}"], cwd=ROOT, check=True)
    reports = ROOT / ".reports/performance"
    reports.mkdir(parents=True, exist_ok=True)
    if not fetch_base:
        (reports / "summary.json").unlink(missing_ok=True)
        shutil.rmtree(reports / "profiles", ignore_errors=True)
    env = dict(os.environ, CARGO_TARGET_DIR=str(ROOT / "tools/perf/target"))
    # No restored or stale measurement can act as a baseline. Cargo alone reuses builds.
    with tempfile.TemporaryDirectory(prefix="hyvel-perf-", dir=reports) as scratch:
        scratch = Path(scratch)
        source = scratch / "base"
        source.mkdir()
        archive = subprocess.check_output(["git", "archive", base], cwd=ROOT)
        with tarfile.open(fileobj=io.BytesIO(archive)) as tar:
            tar.extractall(source, filter="data")
        # A core upgrade needs the old production pins. A harness upgrade
        # instead needs the matching new manifest and lock on both sides.
        harness = ROOT / "tools/perf"
        previous = source / "tools/perf"
        same = (previous / "Cargo.toml").read_bytes() == (harness / "Cargo.toml").read_bytes()
        exclude = ("target", "Cargo.lock") if same else ("target",)
        shutil.copytree(harness, previous, dirs_exist_ok=True, ignore=shutil.ignore_patterns(*exclude))
        if fetch_base:
            if (previous / "Cargo.lock").read_bytes() != (harness / "Cargo.lock").read_bytes():
                subprocess.run(["cargo", "fetch", "--manifest-path", "tools/perf/Cargo.toml", "--locked"],
                               cwd=source, env=env, check=True)
            return
        # Identical input corpus even when the PR changes the packaged catalogue.
        shutil.copyfile(ROOT / "android/app/src/main/assets/emoji.tsv",
                        source / "android/app/src/main/assets/emoji.tsv")
        env["GUNGRAUN_HOME"] = str(scratch / "measurements")

        def run(cwd, name, args):
            command = ["cargo", "bench", "--manifest-path", "tools/perf/Cargo.toml",
                       "--locked", "--offline", "--bench", "core", "--",
                       "--output-format=json", *args]
            result = subprocess.run(command, cwd=cwd, env=env, text=True,
                                    stdout=subprocess.PIPE, stderr=subprocess.PIPE)
            (reports / f"{name}.jsonl").write_text(result.stdout)
            (reports / f"{name}.log").write_text(result.stderr)
            # Preserve real function-level costs before TemporaryDirectory
            # cleans up, including on a framework-reported regression.
            measurements = scratch / "measurements"
            if measurements.exists():
                shutil.copytree(measurements, reports / "profiles", dirs_exist_ok=True)
            sys.stderr.write(result.stderr)
            if result.returncode:
                # Retain counters on a real regression, but a process failure never passes.
                print(f"Comparison failed; counters saved in {reports / f'{name}.jsonl'}", file=sys.stderr)
                raise subprocess.CalledProcessError(result.returncode, command)
            return counters(result.stdout, comparison=name == "candidate")

        baseline = run(source, "base", ["--save-baseline=base"])
        candidate = run(ROOT, "candidate", ["--baseline=base", f"--callgrind-limits=ir={LIMIT}%"])
        for identity, values in candidate.items():
            if values["old"] != baseline[identity]["new"]:
                raise ValueError(f"Mismatched baseline: {identity}")
        summary = {"base": base, "candidate": subprocess.check_output(
            ["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip(),
            "instruction_limit_percent": LIMIT, "benchmarks": candidate,
            "rustc": subprocess.check_output(["rustc", "--version"], text=True).strip(),
            "valgrind": subprocess.check_output(["valgrind", "--version"], text=True).strip()}
        (reports / "summary.json").write_text(json.dumps(summary, indent=2) + "\n")
        for identity, values in candidate.items():
            change = (values["new"] / values["old"] - 1) * 100
            if change > LIMIT:
                raise ValueError(f"Regression escaped framework gate: {identity}")
            print(f"{identity}: {values['old']} → {values['new']} instructions ({change:+.2f}%)")


if __name__ == "__main__":
    main(sys.argv[1], fetch_base=sys.argv[2:] == ["--fetch-base"])
