#!/usr/bin/env bash
# moving/fill.sh: the old app writes an app folder, old-app.zip, for the tests of moving in. It is kept, so nobody else needs
# that app or Cargo to run them.
set -euo pipefail
cd "$(dirname "$0")"; . ../env.sh; repo=$(cd ../../.. && pwd); out=$PWD/../out/old; mkdir -p "$out"
(cd "$repo" && flock "${CARGO_LOCK:-$out/lock}" cargo build --locked --offline -p hyvel-android)
path=$(./old.sh "$out" HEAD Fill.java ../test/supply/notes/keys/FakeKeys.java); mkdir "$out/fill"
FILL=$out/fill java $offline -XX:MaxRAMPercentage=12 -Djava.library.path="$repo/target/debug" -classpath "$path" org.junit.runner.JUnitCore supply.notes.devkeyboard.Fill 2>&1 | grep -v '^WARNING'
here=$PWD; rm -f old-app.zip; (cd "$out/fill" && find . -type f | sort | TZ=UTC zip -qX -9 "$here/old-app.zip" -@); unzip -l old-app.zip
