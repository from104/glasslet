#!/usr/bin/env python3
"""Contrast of the Suite's text inks on its glass, for every tint and look.

The glass is the tint's top and bottom colours (the light look: its note
colour) at the window's opacity, over a white and a black desktop: the two
ends of what can be behind a see-through window. Ink is Look.fg at an alpha.
Prints, per look, the lowest contrast over all tints, desktops and both ends
of the gradient, for each ink alpha the .slint files use for text, and the
alpha that body text (4.5:1) and large text or icons (3:1) need.

Usage: contrast.py [--opacity 0.5] [--all]
"""
import glob
import os
import re
import sys

ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..")
BASE = os.path.join(ROOT, "crates", "glasslet-ui", "ui", "base.slint")


def hex2rgb(h):
    h = h.lstrip("#")
    return tuple(int(h[i:i + 2], 16) / 255 for i in (0, 2, 4))


def over(fg, a, bg):
    return tuple(f * a + b * (1 - a) for f, b in zip(fg, bg))


def lum(c):
    def ch(v):
        return v / 12.92 if v <= 0.04045 else ((v + 0.055) / 1.055) ** 2.4
    r, g, b = (ch(v) for v in c)
    return 0.2126 * r + 0.7152 * g + 0.0722 * b


def ratio(a, b):
    la, lb = sorted((lum(a), lum(b)), reverse=True)
    return (la + 0.05) / (lb + 0.05)


def tints():
    src = open(BASE, encoding="utf-8").read()
    out = []
    for m in re.finditer(r"\{ name: \"(\w+)\", top: (#\w+), bottom: (#\w+).*?note: (#\w+)", src):
        out.append((m.group(1), hex2rgb(m.group(2)), hex2rgb(m.group(3)), hex2rgb(m.group(4))))
    return out


def text_alphas():
    """Ink alphas used for Text colours (`color: Look.fg.with-alpha(a)`)."""
    seen = {}
    for f in glob.glob(os.path.join(ROOT, "crates", "*", "ui", "*.slint")):
        for m in re.finditer(r"color: Look\.fg\.with-alpha\(([0-9.]+)\)", open(f, encoding="utf-8").read()):
            a = float(m.group(1))
            seen[a] = seen.get(a, 0) + 1
    seen[1.0] = seen.get(1.0, 0)
    return seen


def worst(alpha, opacity, light):
    fg = hex2rgb("#1b1530") if light else (1.0, 1.0, 1.0)
    low = 99.0
    for name, top, bottom, note in tints():
        for glass in ((note, note) if light else (top, bottom)):
            for desk in ((1.0, 1.0, 1.0), (0.0, 0.0, 0.0)):
                bg = over(glass, opacity, desk)
                low = min(low, ratio(over(fg, alpha, bg), bg))
    return low


def need(target, opacity, light):
    for i in range(0, 101):
        a = i / 100
        if worst(a, opacity, light) >= target:
            return a
    return None


def main():
    opacity = 0.5
    if "--opacity" in sys.argv:
        opacity = float(sys.argv[sys.argv.index("--opacity") + 1])
    alphas = text_alphas()
    for light in (False, True):
        look = "light" if light else "dark"
        print(f"== {look}, glass opacity {opacity:.2f}: body text needs alpha "
              f"{need(4.5, opacity, light)}, large text and icons {need(3.0, opacity, light)}")
        for a in sorted(alphas):
            w = worst(a, opacity, light)
            flag = "" if w >= 4.5 else "  < 3:1" if w < 3 else "  < 4.5:1"
            if flag or "--all" in sys.argv:
                print(f"  alpha {a:<5} used {alphas[a]:>3}x  worst {w:4.2f}:1{flag}")


if __name__ == "__main__":
    main()
