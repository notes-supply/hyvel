#!/usr/bin/env bash
# Clang, as `build.sh` lets Blood call it for the library that people install. What no key and no frame waits for is made small
# instead of quick, a million bytes less in all: the settings app and its pages, reading and writing JSON, TOML and ZIP, sorting, and what
# the typing log does with its files. What the log does while someone types stays quick, as does the rest. Before anything is
# added, count what a key takes with and without it: `minsize` on all of `std` cost 7% more a key, and on everything 50%.
# Blood keeps what it built by what is in this file, so the list has to be in here.
cold='android_|config_|settings_|screen_|toml_|zip_|qfnthunk|[a-z]+_[a-z]+[.]Json_for'
cold+='|dictate_|edit_(repair|suggestions|dictated|vocabulary)[.]'
cold+='|dataset_dataset[.](Hex|hex_|Reading|Passage|Card|Store|Export|Lines|read)'
cold+='|std[.](json|Json|compress|sort|radix|merge|finish_trivial|apply_perm|reindex)'
call=()
for a in "$@"; do
    case $a in
        *.ll)
            sed -E "/^define .*@\"?blood[$]($cold)/{s/ (inlinehint|alwaysinline) / /g;s/ #0 / minsize #0 /}" "$a" | awk '
                /section "\.blood_loc"/ && /\.blood:[0-9]+/ {
                    sub(/c"\.blood\/pkgs\//, "c\"")
                    sub(/\.blood:/, ":")
                    split($0, parts, "\"")
                    sub(/\[[0-9]+ x i8\]/, "[" length(parts[2]) - 2 " x i8]")
                }
                {print}
            ' > "$a.small.ll"
            a=$a.small.ll ;;
        # Android reads packed relocations since version 11.
        -shared) call+=(-Xlinker "-Map=${0%/*}/link.map" -Wl,--pack-dyn-relocs=android+relr) ;;
    esac
    call+=("$a")
done
exec "$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin/clang" "${call[@]}"
