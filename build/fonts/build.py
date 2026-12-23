#!/usr/bin/env python3
"""Bake the UI fonts: one small static font per text style.

tvOS type is defined by size, weight, optical size and tracking together (HIG > Typography >
"tvOS built-in text styles" and "tvOS tracking values"). SDL_ttf on the TV can apply none of
that to a variable font, so each style becomes its own static instance with
  - the weight and optical size of the style,
  - the HIG tracking for its size added to every advance width,
  - tabular digits, so clocks and values do not wobble,
  - kerning flattened into a legacy `kern` table (the only kind SDL_ttf reads).

usage: build.py <source.ttf> <out-dir>        (needs fonttools, uharfbuzz)
"""
import json, os, sys
import uharfbuzz as hb
from fontTools import subset
from fontTools.fontBuilder import FontBuilder
from fontTools.pens.cu2quPen import Cu2QuPen
from fontTools.pens.transformPen import TransformPen
from fontTools.pens.ttGlyphPen import TTGlyphPen
from fontTools.svgLib.path import parse_path
from fontTools.ttLib import TTFont, newTable
from fontTools.ttLib.tables._k_e_r_n import KernTable_format_0
from fontTools.varLib import instancer

# name: (px, weight, tracking in 1/1000 em)
STYLES = {
    "title2": (57, 700, 5), "title3": (48, 500, 8), "headline": (38, 600, 10),
    "row": (38, 500, 0),  # rows of lists are lighter and tighter than a headline
    "body": (29, 500, 14), "body-em": (29, 600, 14),
    "caption1": (25, 500, 6),
    "clock": (104, 400, -8),  # ours; tvOS has no style of this size
}
CHARS = [c for c in range(0x20, 0x7F)] + [ord(c) for c in "ÄÖÜäöüßéèêëáàâóòôíìîïúùûçñœÉÈÊÀÂÁÍÓÚÔÎÇÑŒ¿¡°·–—−…„“”‚‘’›‹»«•×✓●▲▼↕€§©®™\u00a0"]


def bake(src, name, px, weight, tracking, out):
    font = TTFont(src)
    limits = {}
    for axis in font["fvar"].axes:
        want = {"wght": weight, "opsz": px}.get(axis.axisTag, axis.defaultValue)
        limits[axis.axisTag] = min(max(want, axis.minValue), axis.maxValue)
    font = instancer.instantiateVariableFont(font, limits)
    cmap = font.getBestCmap()
    if "GSUB" in font:
        gsub = font["GSUB"].table
        for rec in gsub.FeatureList.FeatureRecord:
            if rec.FeatureTag != "tnum":
                continue
            for li in rec.Feature.LookupListIndex:
                for st in gsub.LookupList.Lookup[li].SubTable:
                    st = getattr(st, "ExtSubTable", st)
                    for d in "0123456789":
                        new = getattr(st, "mapping", {}).get(cmap[ord(d)])
                        if new:
                            for t in font["cmap"].tables:
                                if ord(d) in t.cmap:
                                    t.cmap[ord(d)] = new
            break
    opts = subset.Options(layout_features=["kern"], hinting=False, notdef_outline=True, name_IDs=[1, 2])
    s = subset.Subsetter(opts)
    s.populate(unicodes=[c for c in CHARS if c in cmap])
    s.subset(font)
    tmp = os.path.join(out, name + ".tmp")
    font.save(tmp)

    hbfont = hb.Font(hb.Face(hb.Blob.from_file_path(tmp)))
    cmap = font.getBestCmap()
    letters = [c for c in cmap if chr(c).isalnum() or chr(c) in ".,:;-/()„“"]

    def width(text):
        buf = hb.Buffer(); buf.add_str(text); buf.guess_segment_properties()
        hb.shape(hbfont, buf, {"kern": True, "liga": False})
        return sum(p.x_advance for p in buf.glyph_positions)
    single = {c: width(chr(c)) for c in letters}
    pairs = {}
    for a in letters:
        for b in letters:
            k = width(chr(a) + chr(b)) - single[a] - single[b]
            if abs(k) >= 8:
                pairs[(cmap[a], cmap[b])] = k
    pairs = dict(sorted(pairs.items(), key=lambda kv: -abs(kv[1]))[:10000])
    for tag in ("GPOS", "GSUB", "GDEF", "trak", "STAT", "MVAR", "HVAR", "avar", "meta", "MERG"):
        if tag in font:
            del font[tag]
    kern, sub = newTable("kern"), KernTable_format_0()
    kern.version, sub.version, sub.coverage, sub.apple, sub.tupleIndex = 0, 0, 1, False, None
    sub.kernTable = pairs
    kern.kernTables = [sub]
    font["kern"] = kern
    # The tracking table is Apple's, made for San Francisco. Other faces are spaced well as they are.
    if not font["name"].getDebugName(1).startswith("SF "):
        tracking = 0
    add = round(tracking * font["head"].unitsPerEm / 1000)
    for g, (adv, lsb) in list(font["hmtx"].metrics.items()):
        if adv:
            font["hmtx"].metrics[g] = (adv + add, lsb)
    font.save(os.path.join(out, name + ".ttf"))
    os.remove(tmp)


def icons(path, out):
    """SVG paths in a box of `0 -960 960 960` become private-use glyphs, so icons are tinted and scaled like text."""
    data = json.load(open(path))
    names, glyphs, cmap = [".notdef"], {".notdef": TTGlyphPen(None).glyph()}, {}
    for i, (name, d) in enumerate(data.items()):
        pen = TTGlyphPen(None)
        # SVG paths wind the other way round once y is flipped, which is what TrueType wants.
        parse_path(d, TransformPen(Cu2QuPen(pen, 1.0, reverse_direction=False), (2.5, 0, 0, -2.5, 0, 0)))
        names.append(name); glyphs[name] = pen.glyph(); cmap[0xE000 + i] = name
    fb = FontBuilder(2400, isTTF=True)
    fb.setupGlyphOrder(names); fb.setupCharacterMap(cmap); fb.setupGlyf(glyphs)
    fb.setupHorizontalMetrics({n: (2400, getattr(glyphs[n], "xMin", 0) or 0) for n in names})
    fb.setupHorizontalHeader(ascent=2400, descent=0)
    fb.setupNameTable({"familyName": "Offpixel Icons", "styleName": "Regular"})
    fb.setupOS2(sTypoAscender=2400, usWinAscent=2400, usWinDescent=0); fb.setupPost()
    fb.save(os.path.join(out, "icons.ttf"))


if __name__ == "__main__":
    src, out = sys.argv[1:3]
    os.makedirs(out, exist_ok=True)
    if src.endswith(".json"):
        icons(src, out)
    else:
        for name, (px, weight, tracking) in STYLES.items():
            bake(src, name, px, weight, tracking, out)
