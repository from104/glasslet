#!/usr/bin/env python3
"""Contrast of the Suite's text inks on its glass, for every tint and look.

The glass is the tint's top and bottom colours (the light look: its note
colour) at the window's opacity, over a white and a black desktop: the two
ends of what can be behind a see-through window. Ink is Look.fg at an alpha.
Prints, per look, the lowest contrast over all tints, desktops and both ends
of the gradient, for each ink alpha the .slint files use for text, and the
alpha that body text (4.5:1) and large text or icons (3:1) need.

It also checks the shared inks of base.slint: Look.soft(a) (secondary
text), Look.ink and Look.lift (accent text) on every tint, and fails (exit 1)
when a `color:` in a .slint file uses Look.fg.with-alpha under the 4.5:1
alpha on solid glass without an `// a11y:` note on its line or the 3 above.

Usage: contrast.py [--opacity 0.88] [--spots] [--all]
"""
import colorsys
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


COLOR = re.compile(r"(?<![\w-])(?:default-)?color:([^;{}]*);")
LITERAL = re.compile(r"Look\.fg\.with-alpha\(([0-9.]+)\)")


def literals():
    """(file, line, alpha, waived) for each fg alpha in a text colour."""
    out = []
    for f in sorted(glob.glob(os.path.join(ROOT, "crates", "*", "ui", "*.slint"))):
        src = open(f, encoding="utf-8").read()
        lines = src.split("\n")
        for m in COLOR.finditer(src):
            for a in LITERAL.finditer(m.group(1)):
                n = src.count("\n", 0, m.start())
                near = "\n".join(lines[max(0, n - 3):n + 1])
                out.append((os.path.relpath(f, ROOT), n + 1, float(a.group(1)), "// a11y:" in near))
    return out


def fg(light):
    return hex2rgb("#1b1530") if light else (1.0, 1.0, 1.0)


def spots():
    """A tint's light spots (GlassPanel): colour and alpha at their centre."""
    src = open(BASE, encoding="utf-8").read()
    out = {}
    for m in re.finditer(r'name: "(\w+)".*?spot-a: (#\w+), spot-b: (#\w+), spot-c: (#\w+)', src):
        out[m.group(1)] = [(hex2rgb(m.group(2)), 0.55), (hex2rgb(m.group(3)), 0.45), (hex2rgb(m.group(4)), 0.35)]
    return out


SPOTS = "--spots" in sys.argv


def grounds(opacity, light):
    """Every ground text can sit on: each end of the gradient over a white and
    a black desktop; with --spots, on dark glass also the centre of each
    light spot (drawn over the glass at its own alpha; light glass and high
    contrast have none). The check passes on the glass without spots."""
    sp = spots()
    for name, top, bottom, note in tints():
        for glass in ((note, note) if light else (top, bottom)):
            for desk in ((1.0, 1.0, 1.0), (0.0, 0.0, 0.0)):
                g = over(glass, opacity, desk)
                yield name, g
                if SPOTS and not light:
                    for c, a in sp[name]:
                        yield name, over(c, a, g)


def worst(alpha, opacity, light):
    return min(ratio(over(fg(light), alpha, bg), bg) for _, bg in grounds(opacity, light))


def need(target, opacity, light):
    for i in range(0, 101):
        a = i / 100
        if worst(a, opacity, light) >= target:
            return a
    return None


def thin(opacity):
    """Look.thin (base.slint): the plate fills the glass up to 0.8."""
    return 1 - min(1.0, max(0.8, opacity))


def soft(a, light, contrast=False, opacity=1.0):
    """Look.soft's alpha (base.slint)."""
    a = max(a, 0.34)
    if contrast:
        return 0.85 + a * 0.15
    t = thin(opacity)
    return max(0.48 + a * 0.52, 0.62 + t * 0.35) if light else max(0.42 + a * 0.58, 0.57 + t * 1.3)


def brighter(c, f):
    h, s_, v = colorsys.rgb_to_hsv(*c)
    return colorsys.hsv_to_rgb(h, s_, min(1.0, v * (1 + f)))


def darker(c, f):
    h, s_, v = colorsys.rgb_to_hsv(*c)
    return colorsys.hsv_to_rgb(h, s_, v / (1 + f))


def mix_white(c, w):
    return tuple(w + (1 - w) * x for x in c)


def accents():
    src = open(BASE, encoding="utf-8").read()
    return {m.group(1): hex2rgb(m.group(2)) for m in re.finditer(r'name: "(\w+)".*?accent: (#\w+)', src)}


def accent_worst(opacity, light, n, contrast=False):
    """Lowest contrast of Look.lift(accent, n) (n = 0: Look.ink) per tint."""
    low = {}
    acc = accents()
    for name, bg in grounds(opacity, light):
        c = acc[name]
        t = thin(max(opacity, 0.8))
        if light:
            ink = darker(c, 1.6 if contrast else max(0.9, 0.79 + t * 3.6))
        else:
            ink = mix_white(brighter(c, n), 0.6 if contrast else max(0.3, 0.2 + t * 2.5))
        low[name] = min(low.get(name, 99.0), ratio(ink, bg))
    return low


def main():
    opacity = 1.0
    if "--opacity" in sys.argv:
        opacity = float(sys.argv[sys.argv.index("--opacity") + 1])
    bad = 0
    for light in (False, True):
        look = "light" if light else "dark"
        floor = need(4.5, 1.0, light)
        print(f"== {look}, glass {opacity:.2f}: body text needs alpha {need(4.5, opacity, light)}, "
              f"large text {need(3.0, opacity, light)}")
        for a in (0.0, 0.34, 0.5, 0.6, 0.79):
            w = worst(soft(a, light, opacity=opacity), max(opacity, 0.8), light)
            print(f"  Look.soft({a}) alpha {soft(a, light, opacity=opacity):.2f}  worst {w:4.2f}:1{'' if w >= 4.5 else '  < 4.5:1'}")
            if w < 4.5:
                bad += 1
        for n in (0.0, 0.3, 0.6):
            low = accent_worst(max(opacity, 0.8), light, n)
            name = min(low, key=low.get)
            print(f"  accent {'ink' if n == 0 else f'lift {n}'}: worst {low[name]:4.2f}:1 ({name})"
                  f"{'' if low[name] >= 4.5 else '  < 4.5:1'}")
            if low[name] < 4.5:
                bad += 1
        for f, n, a, waived in literals():
            if a < floor and not waived:
                print(f"  {f}:{n}: Look.fg.with-alpha({a}) under {floor} without an // a11y: note")
                bad += 1
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
