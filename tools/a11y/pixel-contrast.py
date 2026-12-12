#!/usr/bin/env python3
"""Contrast measured on a screenshot, to check contrast.py's model.

Usage: pixel-contrast.py shot.png X Y W H [X Y W H ...]

For each box: the ground is the box's most common colour, the ink the pixel
whose luminance is furthest from it (a glyph's full-strength core). Prints
the WCAG ratio between them. Put each box tightly around one line of text.
"""
import sys
from collections import Counter

from PIL import Image


def lum(c):
    def ch(v):
        v /= 255
        return v / 12.92 if v <= 0.04045 else ((v + 0.055) / 1.055) ** 2.4
    r, g, b = (ch(x) for x in c[:3])
    return 0.2126 * r + 0.7152 * g + 0.0722 * b


def ratio(a, b):
    la, lb = sorted((lum(a), lum(b)), reverse=True)
    return (la + 0.05) / (lb + 0.05)


def main():
    img = Image.open(sys.argv[1]).convert("RGB")
    nums = [int(v) for v in sys.argv[2:]]
    for i in range(0, len(nums), 4):
        x, y, w, h = nums[i:i + 4]
        px = [img.getpixel((x + dx, y + dy)) for dy in range(h) for dx in range(w)]
        ground = Counter(px).most_common(1)[0][0]
        ink = max(px, key=lambda p: abs(lum(p) - lum(ground)))
        print(f"box {x},{y} {w}x{h}: ground #{bytes(ground).hex()} ink #{bytes(ink).hex()} "
              f"{ratio(ground, ink):.2f}:1")


if __name__ == "__main__":
    main()
