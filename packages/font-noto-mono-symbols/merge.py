"""Puts the symbols font's signs into Noto Sans Mono, one weight at a time.

    python3 merge.py NotoSansMono-Regular.ttf SymbolsNerdFont-Regular.ttf OUT.ttf [few]

Each sign takes one cell of the terminal. The bar's shapes (arrows, slants and
round ends) fill the cell from edge to edge, as the rows of a terminal are as
high as the font's own line, so no app shows a step or a gap beside them. A
picture is made as large as a capital letter needs beside it; it starts with
its cell and may reach a little into the next, where a prompt keeps a space,
but never to the left, where some terminals would cut it off. With `few`, the
thousands of pictures beyond the first 65,536 signs, which hardly any tool
prints, stay out: they are in the regular weight alone, to save room.
"""

import sys

from fontTools.misc.transform import Transform
from fontTools.pens.boundsPen import BoundsPen
from fontTools.pens.recordingPen import DecomposingRecordingPen
from fontTools.pens.transformPen import TransformPen
from fontTools.pens.ttGlyphPen import TTGlyphPen
from fontTools.ttLib import TTFont

# Shapes that fill one cell: the triangles, half circles and slants, and the
# two notched ends.
FILLS = {*range(0xE0B0, 0xE0C0), 0xE0D2, 0xE0D4}
# As high as the cell, as wide as they are drawn: flames, pixels and waves.
# These look to the left, so they end at the cell's right edge.
TALL = {*range(0xE0C0, 0xE0C9), 0xE0CA}
TALL_LEFT = {0xE0C2, 0xE0C3, 0xE0C6, 0xE0C7, 0xE0CA}
# Those of FILLS whose flat side is on the right.
FLAT_RIGHT = {0xE0B2, 0xE0B3, 0xE0B6, 0xE0B7, 0xE0BA, 0xE0BB, 0xE0BE, 0xE0BF, 0xE0D4}
# How far a shape reaches over its flat side, so rounding leaves no gap.
OVER = 0.02
# The widest a picture may be, in cells, and the tallest, in capital letters.
WIDE, HIGH = 1.45, 1.25


def place(code, box, cell, bottom, top, capital):
    """The transform that puts a sign with this box in its cell."""
    left, low, right, up = box
    width, height = max(right - left, 1), max(up - low, 1)
    if code in FILLS:
        over = cell * OVER
        x0 = 0 if code in FLAT_RIGHT else -over
        x_scale, y_scale = (cell + over) / width, (top - bottom) / height
        return Transform(x_scale, 0, 0, y_scale, x0 - left * x_scale, bottom - low * y_scale)
    if code in TALL:
        scale = (top - bottom) / height
        x0 = cell - width * scale if code in TALL_LEFT else 0
        return Transform(scale, 0, 0, scale, x0 - left * scale, bottom - low * scale)
    scale = min(cell * WIDE / width, capital * HIGH / height)
    x0 = max((cell - width * scale) / 2, 0)
    y0 = (capital - height * scale) / 2
    return Transform(scale, 0, 0, scale, x0 - left * scale, y0 - low * scale)


def main(base_path, signs_path, out_path, few=None):
    base, signs = TTFont(base_path), TTFont(signs_path)
    drawn, names = signs.getGlyphSet(), signs.getBestCmap()
    have = base.getBestCmap()
    cell = base["hmtx"][have[ord("0")]][0]
    top, bottom = base["hhea"].ascent, base["hhea"].descent
    capital = base["OS/2"].sCapHeight
    order, added = base.getGlyphOrder(), {}
    glyf, hmtx = base["glyf"], base["hmtx"]
    for code, name in sorted(names.items()):
        if code in have or few and code > 0xFFFF:
            continue
        measured = BoundsPen(drawn)
        drawn[name].draw(measured)
        if measured.bounds is None:
            continue
        outline = DecomposingRecordingPen(drawn)
        drawn[name].draw(outline)
        pen = TTGlyphPen(None)
        outline.replay(TransformPen(pen, place(code, measured.bounds, cell, bottom, top, capital)))
        glyph = pen.glyph()
        glyph.recalcBounds(glyf)
        added[code] = f"sign{code:X}"
        order.append(added[code])
        glyf.glyphs[added[code]] = glyph
        hmtx.metrics[added[code]] = (cell, glyph.xMin)
    base.setGlyphOrder(order)
    glyf.glyphOrder = order
    for table in base["cmap"].tables:
        if table.isUnicode() and table.format != 14:
            table.cmap.update({c: n for c, n in added.items() if table.format == 12 or c <= 0xFFFF})
    if not any(t.format == 12 for t in base["cmap"].tables):
        from fontTools.ttLib.tables._c_m_a_p import CmapSubtable

        full = CmapSubtable.newSubtable(12)
        full.platformID, full.platEncID, full.language = 3, 10, 0
        full.cmap = {**have, **added}
        base["cmap"].tables.append(full)
    # Names of the signs would only take room.
    base["post"].formatType = 3.0
    for record in base["name"].names:
        if record.nameID in (3, 5):
            record.string = f"{record.toUnicode()}; with the symbols of Nerd Fonts"
    base.save(out_path)
    print(f"{out_path}: {len(added)} signs added, a cell {cell} wide, {top - bottom} high")


if __name__ == "__main__":
    main(*sys.argv[1:])
