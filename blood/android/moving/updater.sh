#!/usr/bin/env bash
# moving/updater.sh: whether the updaters inside the builds people have (116 and later) take the APK that `build.sh private`
# makes. The release is made up, signed for a test, and never leaves this computer. Their classes are the real ones.
set -euo pipefail
cd "$(dirname "$0")"; . ../env.sh; repo=$(cd ../../.. && pwd); out=$PWD/../out/updater; rm -rf "$out"; mkdir -p "$out"
apk=../out/hyvel-$version-$build.apk; echo android > "$out/pass"
# The real tool of the release script writes the notice, from the APK.
java "$repo/tools/ci/SignUpdate.java" "$apk" ../out/test.ks a "$out/pass" > "$out/notes.md"
keytool -exportcert -keystore ../out/test.ks -storepass android -alias a -file "$out/signer.der" 2> /dev/null
python3 -I - "$apk" "$out" "v$version" <<'P'
import hashlib, json, sys
from pathlib import Path
apk, out, tag = Path(sys.argv[1]), Path(sys.argv[2]), sys.argv[3]
(out / "feed.json").write_text(json.dumps([{"draft": False, "prerelease": True, "tag_name": tag, "body": (out / "notes.md").read_text(), "assets": [{
    "name": apk.name, "state": "uploaded", "size": apk.stat().st_size, "digest": "sha256:" + hashlib.sha256(apk.read_bytes()).hexdigest(),
    "browser_download_url": f"https://github.com/notes-supply/hyvel/releases/download/{tag}/{apk.name}"}]}]))
P
"$tools/aapt2" dump badging "$apk" | head -1 > "$out/badging" || true
for ref in v0.7.58-alpha v0.7.62-alpha v0.7.66-alpha v0.7.71-alpha; do
    path=$(./old.sh "$out/$ref" $ref Accept.java)
    APK=$apk AT=$out REF=$ref java $offline -XX:MaxRAMPercentage=12 -classpath "$path" org.junit.runner.JUnitCore supply.notes.devkeyboard.Accept 2>&1 | grep -v '^WARNING\|^JUnit\|Robolectric. WARN'
done
