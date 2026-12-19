#!/usr/bin/env bash
# Download dictionary sources (gitignored data/) and verify them against the
# pinned SHA-256 digests below.
#   tools/dictgen/fetch-data.sh           fetch missing inputs, verify all
#   tools/dictgen/fetch-data.sh --verify  verify the present inputs only (no network)
# Fails closed: a download or an existing file whose digest differs from its
# pin is rejected (a download is never moved into data/), and an input pinned
# as UNPINNED is refused until a reviewed digest is recorded here.
# Some URLs follow upstream "master"; the pin, not the URL, fixes the input.
# The pins were recorded on 2026-09-27 from the inputs present in the
# maintainer's data/ (downloaded 2026-09-26); they identify those bytes, and
# were not re-derived from the upstream servers.
set -euo pipefail
cd "$(dirname "$0")"
MODE=fetch
case ${1:-} in --verify) MODE=verify ;; "") ;; *) echo "usage: fetch-data.sh [--verify]" >&2; exit 64 ;; esac
mkdir -p data/en data/sv
SB=https://svn.spraakbanken.gu.se/sb-arkiv/pub/frekvens
LO=https://raw.githubusercontent.com/LibreOffice/dictionaries/79195b017e6d70151337856c59e7d13d311d6630
# sha256  local path  URL
PINS="c604e1121e398ae7c7fbf777f11e0a0f2fa66eda932cb9fba1321466cf3acd7b data/en/frequency_dictionary_en_82_765.txt https://raw.githubusercontent.com/wolfgarbe/SymSpell/master/SymSpell/frequency_dictionary_en_82_765.txt
858e5c7e7a38824f33cf466719509884f2ee5e35992dbfce377fec0656545814 data/en/SymSpell-LICENSE https://raw.githubusercontent.com/wolfgarbe/SymSpell/master/LICENSE
f0b1a234bd178bdd01875b2a392a9647f888b8fe879f79c52aae62c2759b3647 data/en/en_US.dic https://raw.githubusercontent.com/LibreOffice/dictionaries/master/en/en_US.dic
168b4c01cb841f766a72f310b065c04d09cff46376c37a81d799593ce751c371 data/en/README_en_US.txt https://raw.githubusercontent.com/LibreOffice/dictionaries/master/en/README_en_US.txt
f0fdbcc3627b2ae893366446fbb2be4c86c62fca0da9d7ad87a5c10a0d037d82 data/sv/stats_GP2013.txt.zip $SB/stats_GP2013.txt.zip
3e5c55882a61ba0808ab87d4e95be2893c2617f03326464624b15b6d81c61704 data/sv/stats_BLOGGMIX2017.txt.zip $SB/stats_BLOGGMIX2017.txt.zip
c8969d8d0bf4ec6eb05e6446762a2cf3f97c48007f2e8fe12cf4e20d95db8c5d data/sv/stats_familjeliv-allmanna-noje.csv.zip $SB/stats_familjeliv-allmanna-noje.csv.zip
52a5ff7e693c2026e86b8aa582a9bbbe740d71f7f5453342ef3cf46c0e8a1da4 data/sv/stats_flashback-dator.csv.zip $SB/stats_flashback-dator.csv.zip
5a0e724acde1e2f8ac28e0cba73f3b6c3adbdbd922c8a2cd477fdc5a0355f597 data/sv/stats_BLOGGMIX2016.txt.zip $SB/stats_BLOGGMIX2016.txt.zip
7145dad4caec3a770438ffbd4f5301c91a2ad99c8eaef7477ca6e163fe22d96d data/sv/stats_flashback-ovrigt.csv.zip $SB/stats_flashback-ovrigt.csv.zip
5351ff405b1126ef555791dd4d9798a48e3e9a501a9fc481a9da957752cfb458 data/en/heldout_en_50k.txt https://raw.githubusercontent.com/hermitdave/FrequencyWords/master/content/2018/en/en_50k.txt
f0568ae34496f8a03758ce6821b68da04b1fe67a9300de8d26d50494ae5aceab data/en/eng_sentences.tsv.bz2 https://downloads.tatoeba.org/exports/per_language/eng/eng_sentences.tsv.bz2
03b70336f322f1c783b0f666be64035bf39018309b89766fd2bcdae15a61a7a6 data/sv/familjeliv-allmanna-noje.xml.bz2 https://spraakbanken.gu.se/resurser/meningsmangder/familjeliv-allmanna-noje.xml.bz2
97fc1a3cd998f62ba48366ac13398b919a17e991cb69115fa60bb861093406b9 data/sv/sv_SE.aff $LO/sv_SE/dictionaries/sv_SE.aff
bd44b19cd8c061fb1d2504dc676adc3a68d41a866c99d10c8163fc396049fcad data/sv/sv_SE.dic $LO/sv_SE/dictionaries/sv_SE.dic
1314b6004bff32053ca25aca5fc419e905d75a6d49f9f9825baf4f02298af6d9 data/sv/sv_SE-LICENSE.txt $LO/sv_SE/LICENSE_en_US.txt"
# Roles: sv GP2013/BLOGGMIX2017/familjeliv/flashback-dator train the shipped
# dictionary; BLOGGMIX2016 and flashback-ovrigt are held-out evaluation only;
# heldout_en_50k (OpenSubtitles-derived) is English held-out evaluation only.
# eng_sentences (Tatoeba, CC BY 2.0 FR; export of 2026-09-26) and
# familjeliv-allmanna-noje (Språkbanken Text sentence set, CC BY 4.0, the
# corpus of one of the Swedish statistics above) train the engine n-grams
# (src/bin/ngramgen.rs). The Tatoeba URL is its moving "latest export".
# sv_SE.aff/.dic (LibreOffice's Swedish Hunspell dictionary, LGPL-3.0, at a
# pinned commit) are a build-time check only: hextm drops from the Swedish
# typing model the English spellings it rejects. Nothing of it is shipped.
bad=0
while read -r want path url; do
  url=${url//\$SB/$SB}; url=${url//\$LO/$LO}
  if [[ $want == UNPINNED ]]; then
    echo "UNPINNED $path: no reviewed digest recorded; refusing (add its sha256 to PINS)" >&2; bad=1; continue
  fi
  if [[ ! -s $path ]]; then
    if [[ $MODE == verify ]]; then echo "MISSING  $path" >&2; bad=1; continue; fi
    part=$path.part
    curl -sSfL -o "$part" "$url"
    got=$(sha256sum "$part" | cut -d' ' -f1)
    if [[ $got != "$want" ]]; then
      echo "MISMATCH $path: downloaded $got, pinned $want (upstream changed; left as $part, not used)" >&2; bad=1; continue
    fi
    mv "$part" "$path"
  fi
  got=$(sha256sum "$path" | cut -d' ' -f1)
  if [[ $got == "$want" ]]; then echo "ok       ${got:0:16}  $path"; else echo "MISMATCH $path: $got, pinned $want" >&2; bad=1; fi
done <<< "$PINS"
exit $bad
