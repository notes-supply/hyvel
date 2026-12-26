#!/usr/bin/env -S uv run --script
# /// script
# requires-python = ">=3.10"
# dependencies = ["fonttools==4.69.1", "uharfbuzz==0.57.0"]
# ///
"""tools/font.py: makes android/inter.ttf, the Inter of the settings app's headings, from the old app's.

They are always at weight 600, and can show whatever word a person keeps. So every character stays, with all that Android's
text shaping applies by itself, and the other weights and sizes go. Then it compares the two as a phone would show them:
each character's outline, and what becomes of letters side by side.
"""
import pathlib
import uharfbuzz as hb
from fontTools import subset
from fontTools.ttLib import TTFont
from fontTools.varLib import instancer

blood = pathlib.Path(__file__).resolve().parent.parent
source, made = blood / "../android/app/src/main/res/font/inter.ttf", blood / "android/inter.ttf"
LOOK = {"wght": 600}

font = TTFont(source, recalcTimestamp=False)
characters = sorted(font.getBestCmap())
small = instancer.instantiateVariableFont(font, {axis.axisTag: LOOK.get(axis.axisTag, axis.defaultValue) for axis in font["fvar"].axes})
options = subset.Options(glyph_names=False, notdef_outline=True, name_IDs=["*"], name_languages=["*"])
options.recalc_timestamp = False
subsetter = subset.Subsetter(options)
subsetter.populate(unicodes=characters)
subsetter.subset(small)
small.save(made)


class Shown:
    def __init__(self, path, look):
        self.font = hb.Font(hb.Face(hb.Blob.from_file_path(str(path))))
        if look:
            self.font.set_variations(look)
        self.drawn = {}

    def outline(self, glyph):
        """Its lines and curves, as numbers in the order they are drawn."""
        if glyph not in self.drawn:
            pen, draw = [], hb.DrawFuncs()
            draw.set_move_to_func(lambda x, y, p: p.append(("M", x, y)))
            draw.set_line_to_func(lambda x, y, p: p.append(("L", x, y)))
            draw.set_quadratic_to_func(lambda a, b, x, y, p: p.append(("Q", a, b, x, y)))
            draw.set_cubic_to_func(lambda a, b, c, d, x, y, p: p.append(("C", a, b, c, d, x, y)))
            self.font.draw_glyph(glyph, draw, pen)
            self.drawn[glyph] = pen
        return self.drawn[glyph]

    def shape(self, text):
        buffer = hb.Buffer()
        buffer.add_str(text)
        buffer.guess_segment_properties()
        hb.shape(self.font, buffer, {})
        return [(self.outline(i.codepoint), p.x_advance, p.x_offset, p.y_offset) for i, p in zip(buffer.glyph_infos, buffer.glyph_positions)]


old, new = Shown(source, LOOK), Shown(made, None)
worst = 0


def compare(text):
    global worst
    a, b = old.shape(text), new.shape(text)
    assert len(a) == len(b), f"{text!r} becomes {len(a)} and {len(b)} glyphs"
    for (drawn, *place), (again, *there) in zip(a, b):
        assert [step[0] for step in drawn] == [step[0] for step in again], f"{text!r} is drawn otherwise"
        for one, other in zip([place, *(s[1:] for s in drawn)], [there, *(s[1:] for s in again)]):
            worst = max([worst, *(abs(x - y) for x, y in zip(one, other))])


letters = [chr(c) for c in characters]
for c in letters:
    compare(c)
common = [c for c in letters if ord(c) < 0x180 or 0x370 <= ord(c) < 0x460 or c in "–—‘’“”•…→←×⁄"]
for a in common:
    for b in common:
        compare(a + b)
for text in ["1/2 3⁄4 10⁄25", "áëî́", "fi ffi fl --> <-- => 10x10 (A) [B] 12:30", "Ångström Žižek İstanbul Đặng Ελλάδα Київ Ѐ"]:
    compare(text)
print(f"{made.name}: {source.stat().st_size} -> {made.stat().st_size} bytes, {len(letters)} characters and {len(common) ** 2} pairs; nothing lies more than {worst:.2f} of {small['head'].unitsPerEm} units elsewhere")
