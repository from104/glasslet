#!/usr/bin/env python3
"""Write THIRD-PARTY-LICENSES.txt from cargo-about JSON reports.

    python3 tools/licenses/merge.py OUT.txt report.json [report.json ...]

Run through tools/licenses/gen.sh. The first part lists what is not a Rust
crate (fonts, icons, data) with its license text; the second lists every Rust
crate the apps link (desktop and Android), grouped by license text, so each
text appears once with the crates and copyright lines it covers.
"""
import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]


def read(rel):
    return (ROOT / rel).read_text(encoding="utf-8").strip()


def lunar_notice():
    lines = []
    for line in read("crates/glasslet-cal-core/src/lunar_table.rs").splitlines():
        if line.startswith("//! >"):
            lines.append(line[6:])
        elif lines:
            break
    return "\n".join(lines).strip()


def ofl_body():
    """The OFL 1.1 text without DSEG's copyright header."""
    text = read("crates/glasslet-ui/ui/fonts/OFL.txt")
    return text[text.index("This Font Software is licensed"):]


BAR = "=" * 78


def section(title, body):
    return f"{BAR}\n{title}\n{BAR}\n\n{body.strip()}\n\n"


def main():
    out = Path(sys.argv[1])
    crates = {}  # (license id, text) -> {crate name+version: repository}
    slint = set()  # Slint's crates: their license is the Slint section's
    for path in sys.argv[2:]:
        report = json.loads(Path(path).read_text(encoding="utf-8"))
        for c in report["crates"]:
            if "LicenseRef-Slint" in str(c["license"]):
                slint.add(f'{c["package"]["name"]} {c["package"]["version"]}')
        for lic in report["licenses"]:
            key = (lic["id"], lic["text"].strip())
            group = crates.setdefault(key, {})
            for used in lic["used_by"]:
                c = used["crate"]
                group.setdefault(f'{c["name"]} {c["version"]}', c.get("repository") or "")

    parts = [
        "Glasslet Suite — third-party notices\n\n"
        "Glasslet itself is under the MIT License (LICENSE). The apps also carry\n"
        "the works below, each under its own license. docs/LICENSES.md explains\n"
        "where each one is used. This file is made by tools/licenses/gen.sh.\n\n",
        section(
            "Glasslet LCD (Calc's result font, Clock's digital face) — SIL Open Font License 1.1",
            "Made from DSEG7 Classic Italic and DSEG14 Classic Italic by keshikan\n"
            "(https://github.com/keshikan/DSEG), scaled and with signs added\n"
            "(tools/fonts/make-lcd.py). Copyright (c) 2017, keshikan\n"
            '(http://www.keshikan.net), with Reserved Font Name "DSEG".\n\n' + ofl_body(),
        ),
        section(
            "Inter (fallback font inside Slint) — SIL Open Font License 1.1",
            "Copyright 2020 The Inter Project Authors (https://github.com/rsms/inter).\n"
            "Licensed under the SIL Open Font License, Version 1.1, with Reserved\n"
            "Font Name; the text is the same as above.",
        ),
        section(
            "Material Icons and Material Design Icons — Apache License 2.0",
            "Icon path data from Google's Material Icons\n"
            "(https://github.com/google/material-design-icons, Copyright Google LLC)\n"
            "and Pictogrammers' Material Design Icons\n"
            "(https://github.com/Templarian/MaterialDesign, Copyright Pictogrammers;\n"
            "Pictogrammers Free License, the icons under Apache 2.0), both under the\n"
            "Apache License 2.0; its text is in the Rust part below.",
        ),
        section(
            '"Made with Slint" logo — CC-BY-ND-4.0',
            "Copyright © SixtyFPS GmbH <info@slint.dev>. The logo in the About pages is\n"
            "MadeWithSlint-logo-*.svg from https://github.com/slint-ui/slint/tree/master/logo,\n"
            "drawn unchanged as Slint paths (crates/glasslet-ui/ui/logo.slint), under the\n"
            "Creative Commons Attribution-NoDerivatives 4.0 International License:\n"
            "https://creativecommons.org/licenses/by-nd/4.0/",
        ),
        section(
            "Korean lunar calendar table — MIT License",
            "From the Python package korean_lunar_calendar\n"
            "(https://github.com/usingsky/korean_lunar_calendar_py), which follows\n"
            "the Korea Astronomy and Space Science Institute (KASI).\n\n" + lunar_notice(),
        ),
        section(
            "Slint — Slint Royalty-free Desktop, Mobile, and Web Applications License 2.0",
            "The apps are built with Slint (https://slint.dev), Copyright SixtyFPS GmbH,\n"
            'used under this license; each app shows "Made with Slint" where it tells\n'
            "about itself. Crates: " + ", ".join(sorted(slint)) + ".\n\n" + read("vendor/slint/i-slint-common/LICENSES/LicenseRef-Slint-Royalty-free-2.0.md"),
        ),
    ]

    parts.append(f"{BAR}\nRust crates\n{BAR}\n\n")
    for (lid, text), group in sorted(crates.items(), key=lambda kv: (kv[0][0], sorted(kv[1])[0])):
        names = sorted(group)
        listed = "\n".join(f"  - {n}" + (f" ({group[n]})" if group[n] else "") for n in names)
        parts.append(f"{'-' * 78}\n{lid}, used by:\n{listed}\n\n{text}\n\n")

    out.write_text("".join(parts).rstrip() + "\n", encoding="utf-8")
    print(out, len(crates), "license texts", sum(len(g) for g in crates.values()), "crate uses")


if __name__ == "__main__":
    main()
