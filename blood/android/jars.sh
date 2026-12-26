#!/usr/bin/env bash
# android/jars.sh: fetches what `jars.txt` lists and isn't here yet, and prints the class path of it. Robolectric finds Android itself in the
# same folder, and so fetches nothing of its own.
set -euo pipefail
cd "$(dirname "$0")"; . ./env.sh; to=$cache/jars; mkdir -p "$to"; work=$(mktemp -d "$to/.new.XXXXXX"); trap 'rm -rf "$work"' EXIT
is() { sha256sum --status -c - <<< "$1  $2" 2> /dev/null; }
# Maven Central refuses who asks for much, and may say to wait an hour. Google keeps a copy of it, and the SHA-256 says whether it is one.
# What came is kept, so the next try asks only for the rest.
for maven in https://repo.maven.apache.org/maven2 https://maven-central.storage-download.googleapis.com/maven2 ""; do
    path=() sums=() urls=()
    while read -r sum what; do
        IFS=: read -r group name number <<< "$what"; from=$maven file=$name-$number.jar
        case $group in androidx.*) from=https://dl.google.com/dl/android/maven2 file=$name-$number.aar ;; esac
        case $name in android-all*) ;; *) path+=("$to/${file%.*}.jar") ;; esac
        is "$sum" "$to/$file" || { sums+=("$sum $file"); urls+=("$from/${group//.//}/$name/$number/$file"); }
    done < <(grep -v '^#' jars.txt)
    [ ${#urls[@]} != 0 ] || break
    [ "$maven" ] || { echo "STOP: can't get ${sums[*]#* }" >&2; exit 1; }
    (cd "$work" && timeout 600 curl -Z --parallel-max 4 -fsSL --proto '=https' --connect-timeout 20 --speed-limit 10000 --speed-time 30 --remote-name-all "${urls[@]}") >&2 || true
    while read -r sum file; do
        is "$sum" "$work/$file" || continue
        # Android's libraries have their classes in a file of their own.
        case $file in *.aar) unzip -p "$work/$file" classes.jar > "$work/classes" && mv "$work/classes" "$to/${file%.aar}.jar" ;; esac
        mv "$work/$file" "$to"
    done < <(printf '%s\n' "${sums[@]}")
    rm -f "$work"/*
done
(IFS=:; echo "${path[*]}")
