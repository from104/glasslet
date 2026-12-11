#!/usr/bin/env python3
"""Find accessibility gaps in .slint files without running the apps.

Reports, per file and line:
  text-in-control  a Text with no accessible-role of its own inside an element
                   that has one (a button, a list item): a screen reader meets
                   the control's name and then this text again, or an empty
                   label when the text is "" or an icon glyph.
  bare-touch       a TouchArea with no accessible-role on it or on an enclosing
                   element of the same component: a pointer can press it, a
                   screen reader cannot find it.

It reads the files as nested blocks; it does not resolve components across
files, so a Text inside a component that is later used in a button is not
reported. Usage: slint-lint.py [--summary] <file or dir>...
"""
import os
import re
import sys

HEAD = re.compile(r"(?:^|[\s;{}])(?:(?:[\w-]+)\s*:=\s*)?([A-Z][\w-]*)\s*(?:inherits\s+[\w-]+\s*)?\{")
LABEL = re.compile(r"\baccessible-label\s*:")
ROLE = re.compile(r"\baccessible-role\s*:\s*([\w-]+)")


def strip_comments(src):
    src = re.sub(r"/\*.*?\*/", lambda m: re.sub(r"[^\n]", " ", m.group(0)), src, flags=re.S)
    # Same length as the source, so offsets stay valid.
    return re.sub(r"//[^\n]*", lambda m: " " * len(m.group(0)), src)


def analyse(path):
    src = strip_comments(open(path, encoding="utf-8").read())
    # First pass: find every block with its span, element name and own role.
    blocks = []
    stack = []
    line = 1
    last = 0
    for i, c in enumerate(src):
        if c == "\n":
            line += 1
        elif c == "{":
            before = src[last:i]
            m = None
            for m in HEAD.finditer(before + "{"):
                pass
            name = m.group(1) if m else None
            comp = bool(re.search(r"\bcomponent\s+[\w-]+(\s+inherits\s+[\w-]+)?\s*$", before))
            stack.append({"name": name, "line": line, "start": i, "comp": comp, "parent": stack[-1] if stack else None})
            last = i + 1
        elif c == "}":
            if stack:
                b = stack.pop()
                b["end"] = i
                body = src[b["start"] + 1:i]
                depth = 0
                direct = []
                for ch in body:
                    if ch == "{":
                        depth += 1
                    elif ch == "}":
                        depth -= 1
                    elif depth == 0:
                        direct.append(ch)
                own = ROLE.search("".join(direct))
                b["role"] = own.group(1) if own else None
                b["label"] = bool(LABEL.search("".join(direct)))
                blocks.append(b)
            last = i + 1
    issues = []
    for b in blocks:
        if b["name"] not in ("Text", "TouchArea"):
            continue
        p = b["parent"]
        role_above = None
        while p is not None:
            if p.get("role") and p["role"] != "none":
                role_above = p
                break
            if p["comp"]:
                if p.get("role") and p["role"] != "none":
                    role_above = p
                break
            p = p["parent"]
        if b["name"] == "Text" and b.get("role") is None and role_above is not None:
            issues.append((b["line"], "text-in-control", b["start"], f"inside {role_above['name']} ({role_above['role']}{'' if role_above['label'] else ', no label'}) at line {role_above['line']}"))
        if b["name"] == "TouchArea" and b.get("role") is None and role_above is None:
            issues.append((b["line"], "bare-touch", b["start"], ""))
    return issues


def main():
    args = [a for a in sys.argv[1:] if not a.startswith("--")]
    summary = "--summary" in sys.argv
    files = []
    for a in args:
        if os.path.isdir(a):
            for root, _, names in os.walk(a):
                if "target" in root.split(os.sep):
                    continue
                files += [os.path.join(root, f) for f in names if f.endswith(".slint")]
        else:
            files.append(a)
    total = {}
    for f in sorted(files):
        for line, kind, _, note in analyse(f):
            total[kind] = total.get(kind, 0) + 1
            if not summary:
                print(f"{f}:{line}: {kind} {note}".rstrip())
    print(" ".join(f"{k}={v}" for k, v in sorted(total.items())) or "clean", file=sys.stderr)


if __name__ == "__main__":
    main()
