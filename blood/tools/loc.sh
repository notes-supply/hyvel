#!/usr/bin/env bash
# Code lines (no blanks, no whole-line comments) and kilobytes per package, then test lines. What only we run isn't in the sum.
cd "$(dirname "$0")/.."
count() { cat "$@" /dev/null | grep -vcE '^\s*(//|\*|/\*|#|$)'; }
total=0; tests=0; bytes=0
printf '%-10s %6s %6s %6s\n' package code kB tests
for p in $(git ls-files | grep / | cut -d/ -f1 | sort -u); do
    all=$(git ls-files "$p" | grep -E '\.(blood|java|c|sh|py|rs)$' || true)
    src=$(grep -vE '_tests\.blood$|/test/' <<<"$all"); t=$(count $(grep -E '_tests\.blood$|/test/' <<<"$all"))
    code=$(count $src); b=$(cat $src /dev/null | wc -c)
    printf '%-10s %6d %6d %6d\n' "$p" "$code" $((b / 1000)) "$t"
    case $p in trial | tools | shot | rig | replay) ;; *) total=$((total + code)); bytes=$((bytes + b)); tests=$((tests + t)) ;; esac
done
printf '%-10s %6d %6d %6d\n' keyboard: "$total" $((bytes / 1000)) "$tests"
