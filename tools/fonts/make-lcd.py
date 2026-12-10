#!/usr/bin/env python3
"""Build Calc's LCD font, "Glasslet LCD", from DSEG (SIL OFL 1.1).

    python3 tools/fonts/make-lcd.py <fonts-DSEG_vXXX folder> <out.ttf>

The fonts come from https://github.com/keshikan/DSEG/releases (v0.46 was used).
"DSEG" is a Reserved Font Name, so this modified font has its own name.

What it does, so Calc's layout keeps the numbers that Digital-7 Mono (the
font it replaced) gave it (crates/glasslet-calc/ui/app.slint):

- DSEG7 Classic Italic, with the signs DSEG7 lacks (+ ' % / ( ) …) from
  DSEG14 Classic Italic (same design and metrics).
- Scaled so a digit's ink is 0–720 of 1100 units (Digital-7's), the line
  800 up and 200 down, and monospaced in 520-wide cells.
- "," is the decimal point with a tail.
"""
import sys
from pathlib import Path

from fontTools.pens.recordingPen import DecomposingRecordingPen
from fontTools.pens.ttGlyphPen import TTGlyphPen
from fontTools.ttLib import TTFont
from fontTools.ttLib.scaleUpem import scale_upem

FAMILY = "Glasslet LCD"
UPEM = 1100
INK = 720  # a digit's height in UPEM units
CELL = 520  # every glyph's advance (monospaced)
XS = 0.94  # full-width glyphs narrowed, for Digital-7's gaps between digits
ASC, DESC = 800, 200


def glyph_of(font, ch):
    return font.getBestCmap().get(ord(ch))


def add_name(font, name):
    if name not in font.getGlyphOrder():
        order = font.getGlyphOrder() + [name]
        font.setGlyphOrder(order)
        font["glyf"].glyphOrder = order


def copy_glyph(src, dst, ch, name):
    """Copy one glyph (outline and advance) of src into dst under name."""
    rec = DecomposingRecordingPen(src.getGlyphSet())
    gname = glyph_of(src, ch)
    src.getGlyphSet()[gname].draw(rec)
    pen = TTGlyphPen(None)
    rec.replay(pen)
    dst["glyf"][name] = pen.glyph()
    dst["hmtx"][name] = src["hmtx"][gname]
    add_name(dst, name)
    for table in dst["cmap"].tables:
        if table.isUnicode():
            table.cmap[ord(ch)] = name


def main():
    src_dir, out = Path(sys.argv[1]), Path(sys.argv[2])
    d7 = TTFont(src_dir / "DSEG7-Classic/DSEG7Classic-Italic.ttf")
    d14 = TTFont(src_dir / "DSEG14-Classic/DSEG14Classic-Italic.ttf")
    for t in ("fpgm", "prep", "cvt ", "gasp", "hdmx", "LTSH", "VDMX", "kern", "GPOS", "GSUB"):
        if t in d7:
            del d7[t]

    # Signs DSEG7 has not.
    have = d7.getBestCmap()
    for cp in sorted(d14.getBestCmap()):
        ch = chr(cp)
        if cp not in have and cp < 0x2000 and ch != ",":
            copy_glyph(d14, d7, ch, f"lcd{cp:04X}")

    # "," = the decimal point plus a slanted tail below it.
    gs = d7.getGlyphSet()
    rec = DecomposingRecordingPen(gs)
    gs[glyph_of(d7, ".")].draw(rec)
    pen = TTGlyphPen(None)
    rec.replay(pen)
    # tail: under the dot (x -106..18 at y 0), leaning like the font (5°).
    pen.moveTo((-30, 0))
    pen.lineTo((18, 0))
    pen.lineTo((-14, -150))
    pen.lineTo((-62, -150))
    pen.closePath()
    d7["glyf"]["lcdcomma"] = pen.glyph()
    d7["hmtx"]["lcdcomma"] = (0, -106)
    add_name(d7, "lcdcomma")
    for table in d7["cmap"].tables:
        if table.isUnicode():
            table.cmap[ord(",")] = "lcdcomma"

    # Digit ink 1000 -> 720: scale the whole font to an em of 720, then call
    # the em 1100 without moving a point.
    scale_upem(d7, INK)
    d7["head"].unitsPerEm = UPEM
    # Every glyph gets a 520 cell, as in Digital-7 Mono: a full-width glyph is
    # narrowed to XS and kept where it stands in its cell ("1" on the right),
    # a narrow one ("." "," ":") is centred.
    full = round(816 * INK / 1000)
    glyf = d7["glyf"]
    for name in d7.getGlyphOrder():
        adv, lsb = d7["hmtx"][name]
        g = glyf[name]
        if g.numberOfContours > 0:
            coords = g.coordinates
            if adv == full:
                coords.scale((XS, 1))
                coords.translate(((CELL - full * XS) / 2, 0))
            else:
                g.recalcBounds(glyf)
                coords.translate((CELL / 2 - (g.xMin + g.xMax) / 2, 0))
            coords.toInt()
            g.recalcBounds(glyf)
            lsb = g.xMin
        d7["hmtx"][name] = (CELL, lsb)

    hhea, os2 = d7["hhea"], d7["OS/2"]
    hhea.ascent, hhea.descent, hhea.lineGap = ASC, -DESC, 0
    os2.sTypoAscender, os2.sTypoDescender, os2.sTypoLineGap = ASC, -DESC, 0
    os2.usWinAscent, os2.usWinDescent = ASC, DESC
    os2.sxHeight, os2.sCapHeight = INK, INK
    os2.fsSelection |= 1 << 7  # USE_TYPO_METRICS
    d7["post"].isFixedPitch = 0

    name = d7["name"]
    copyright_ = (
        "Copyright (c) 2017, keshikan (http://www.keshikan.net), with Reserved Font Name "
        '"DSEG". Modified for Glasslet (scaled, signs added) as "Glasslet LCD".'
    )
    for rec_ in list(name.names):
        if rec_.nameID in (1, 3, 4, 6, 16, 17, 0):
            name.removeNames(nameID=rec_.nameID)
    name.setName(copyright_, 0, 3, 1, 0x409)
    name.setName(FAMILY, 1, 3, 1, 0x409)
    name.setName("Glasslet LCD Italic", 3, 3, 1, 0x409)
    name.setName("Glasslet LCD Italic", 4, 3, 1, 0x409)
    name.setName("GlassletLCD-Italic", 6, 3, 1, 0x409)
    name.setName("SIL Open Font License, Version 1.1", 13, 3, 1, 0x409)
    name.setName("https://openfontlicense.org", 14, 3, 1, 0x409)
    if "OS/2" in d7:
        os2.achVendID = "    "
    d7.save(out)
    print(out, out.stat().st_size, "bytes")


if __name__ == "__main__":
    main()
