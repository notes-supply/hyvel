#!/usr/bin/env python3
"""Enrich the existing catalogue with pinned Unicode 17 / CLDR 48.2 metadata.

The first three columns of base rows remain the original Unicode 18 snapshot;
regenerating the enriched file is idempotent. See README.md for provenance.
"""
import argparse
import hashlib
from pathlib import Path
import re
from urllib.request import urlopen
import xml.etree.ElementTree as ET

ROOT = Path(__file__).resolve().parents[2]
ASSET = ROOT / "data/emoji.tsv"
CLDR = "https://raw.githubusercontent.com/unicode-org/cldr/release-48-2/common/"
SOURCES = {
    "emoji-test.txt": ("https://www.unicode.org/Public/17.0.0/emoji/emoji-test.txt",
                       "1d8a944f88d7952f7ef7c5167fef3c67995bcae24543949710231b03a201acda"),
    "annotations-en.xml": (CLDR + "annotations/en.xml",
                           "8511aadd046fdba2f0ffe590266ced8bbf48175ad139b2675d85d7141057b235"),
    "annotationsDerived-en.xml": (CLDR + "annotationsDerived/en.xml",
                                  "d76bd041c8c9e7b00b716aff8b7d9dbf509877010e191d5efd068be2553e066e"),
    "annotations-sv.xml": (CLDR + "annotations/sv.xml",
                           "e82d86d8d19c3a657d72815e15d20f17acb8460342f2e7dcedb15229852c3e86"),
    "annotationsDerived-sv.xml": (CLDR + "annotationsDerived/sv.xml",
                                  "98b6e17b06d04b4a515da922682e4bae67cde2d673704ade47f258574f753958"),
}


def key(emoji):
    # CLDR annotation keys omit emoji presentation selectors, not ZWJs/modifiers.
    return emoji.replace("\ufe0f", "")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--sources", type=Path, required=True)
    parser.add_argument("--fetch", action="store_true", help="fetch missing public, hash-pinned inputs")
    parser.add_argument("--base", type=Path, default=ASSET)
    parser.add_argument("--output", type=Path, default=ASSET)
    args = parser.parse_args()
    args.sources.mkdir(parents=True, exist_ok=True)
    for filename, (url, expected) in SOURCES.items():
        path = args.sources / filename
        if not path.exists() and args.fetch:
            with urlopen(url, timeout=30) as response:
                data = response.read()
            if hashlib.sha256(data).hexdigest() != expected:
                raise ValueError(f"Source digest mismatch: {filename}")
            path.write_bytes(data)
        if hashlib.sha256(path.read_bytes()).hexdigest() != expected:
            raise ValueError(f"Source digest mismatch: {filename}")

    bases = []
    for line in args.base.read_text(encoding="utf-8").splitlines():
        if not line or line.startswith("#"):
            continue
        row = line.split("\t")
        if len(row) == 3 or (len(row) == 7 and row[6] in ("", "-")):
            bases.append(row[:3])
    by_emoji = {key(row[1]): row for row in bases}
    by_name = {row[2]: row for row in bases}
    variants = {row[1]: [] for row in bases}
    for line in (args.sources / "emoji-test.txt").read_text(encoding="utf-8").splitlines():
        if "; fully-qualified" not in line:
            continue
        emoji = "".join(chr(int(cp, 16)) for cp in line.split(";", 1)[0].split())
        name = line.split("#", 1)[1].strip().split(" ", 2)[-1]
        if not any(0x1F3FB <= ord(cp) <= 0x1F3FF for cp in emoji):
            continue
        unmodified = "".join(cp for cp in emoji if not 0x1F3FB <= ord(cp) <= 0x1F3FF)
        plain_name = re.sub(r"(?:medium-light|medium-dark|light|medium|dark) skin tone(?:, )?",
                            "", name).rstrip(":, ")
        # Mixed-tone handshakes, bunny ears and couples have different
        # codepoints from the legacy base. Match the Unicode name instead.
        # Generic mixed-tone kiss/couple names add ': person, person'.
        base = (by_emoji.get(key(unmodified)) or by_name.get(plain_name)
                or by_name.get(plain_name.removesuffix(": person, person")))
        if base is None:
            raise ValueError(f"Tone variant has no preserved base: {name}")
        variants[base[1]].append([base[0], emoji, name])

    names, keywords = {}, {}
    for language in ("en", "sv"):
        names[language], keywords[language] = {}, {}
        for kind in ("annotations", "annotationsDerived"):
            for annotation in ET.parse(args.sources / f"{kind}-{language}.xml").iter("annotation"):
                text = annotation.text or ""
                if annotation.get("alt") or text in ("↑↑↑", "∅∅∅"):
                    continue
                target = names[language] if annotation.get("type") == "tts" else keywords[language]
                target[key(annotation.attrib["cp"])] = text

    output = ["# Hyvel emoji metadata v1; preserved Unicode 18 snapshot bases; Unicode 17 variants; CLDR 48.2 en/sv",
              "# Unicode License v3; provenance: tools/emoji/README.md; columns: category emoji unicode_name en_name sv_name keywords base_emoji"]
    coverage = {language: 0 for language in names}
    variant_count = 0
    for base in bases:
        for row, parent in [(base, "")] + [(variant, base[1]) for variant in variants[base[1]]]:
            emoji_key = key(row[1])
            terms = " | ".join(filter(None, (keywords[language].get(emoji_key, "") for language in names)))
            enriched = row + [names["en"].get(emoji_key, ""), names["sv"].get(emoji_key, ""), terms, parent or "-"]
            if any("\t" in field or "\n" in field for field in enriched):
                raise ValueError("Metadata cannot contain TSV delimiters")
            output.append("\t".join(enriched))
            if parent:
                variant_count += 1
            else:
                for language in names:
                    coverage[language] += emoji_key in names[language]
    args.output.write_text("\n".join(output) + "\n", encoding="utf-8")
    print(f"{len(bases)} bases, {variant_count} tone variants; CLDR names: {coverage}")


if __name__ == "__main__":
    main()
