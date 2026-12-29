"""Rebuild ACL's rounded, polygonal ASCII subset from DejaVu Sans Bold.
Run with fontTools 4.69.1 on DejaVuSans-Bold.ttf from matplotlib 3.11.2.
The generated data is covered by docs/notices/dejavu.txt.
"""
import json
from pathlib import Path
import sys

from fontTools.pens.basePen import BasePen
from fontTools.ttLib import TTFont


class Outline(BasePen):
    def __init__(self, glyphs):
        super().__init__(glyphs)
        self.loops = []

    def _moveTo(self, p):
        self.loops.append([p])

    def _lineTo(self, p):
        self.loops[-1].append(p)

    def _qCurveToOne(self, middle, end):
        start = self._getCurrentPoint()
        for step in range(1, 5):
            t = step / 4
            self._lineTo(tuple(round(x*(1-t)**2 + 2*y*t*(1-t) + z*t*t)
                               for x, y, z in zip(start, middle, end)))

    def _closePath(self):
        loop = self.loops[-1]
        if loop[-1] == loop[0]:
            loop.pop()


def main():
    font = TTFont(sys.argv[1])
    glyphs = font.getGlyphSet()
    cmap = font.getBestCmap()
    data = {}
    for code in range(32, 127):
        pen = Outline(glyphs)
        glyph = glyphs[cmap[code]]
        glyph.draw(pen)
        data[chr(code)] = [glyph.width, pen.loops]
    cap = font["glyf"][cmap[ord("H")]].yMax
    target = Path(__file__).resolve().parents[1] / "src/mechanics/compiler/kernel/lettering.json"
    target.write_text(json.dumps([cap, data], separators=(",", ":")) + "\n")


if __name__ == "__main__":
    main()
