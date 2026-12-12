#!/usr/bin/env python3
"""Find accessibility gaps in .slint files without running the apps.

Reports, per file and line:
  text-in-control  a Text with no accessible-role of its own inside an element
                   that has one (a button, a list item): a screen reader meets
                   the control's name and then this text again, or an empty
                   label when the text is "" or an icon glyph.
  hidden-not-in-label  a Text hidden with accessible-role: none inside a
                   control whose label does not use what the Text shows: the
                   screen reader loses that information.
  bare-touch       a TouchArea with a click or pointer handler (waive one with
                   a `// a11y: <reason>` comment on it or the 3 lines above) with no accessible-role on it or on an enclosing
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


# Roles that hold readable content: a Text in them stays a Text.
CONTAINERS = {"groupbox", "list", "table", "tree", "tab-panel", "tab-list", "region", "main", "navigation",
              "complementary", "form", "search", "banner", "dialog"}
HANDLER = re.compile(r"\b(clicked|double-clicked|pointer-event|moved)\b")
PROP = re.compile(r"\btext\s*:\s*([^;]*);")
LABEL_EXPR = re.compile(r"\baccessible-(?:label|value|description|checked|placeholder-text)\s*:\s*([^;]*);")
WORD = re.compile(r"[A-Za-z_][\w.-]*")
STATIC = {"root", "self", "parent", "Icons", "Look", "UiTxt", "true", "false"}


def hidden_words(text_block, control_block):
    """Names the hidden Text shows that the control's label never mentions.

    Static captions (string literals, @tr, translation globals) are fine; a
    property such as it.time is lost if the label does not use it.
    """
    m = PROP.search(text_block)
    if not m:
        return []
    expr = re.sub(r'"(?:[^"\\]|\\.)*"', "", m.group(1))
    if "@tr" in m.group(1) and not re.search(r"\{", m.group(1)):
        return []
    label = " ".join(LABEL_EXPR.findall(control_block))
    words = {w for w in WORD.findall(expr) if not w.startswith(("Icons.", "UiTxt.", "Txt.")) and w not in STATIC}
    words = {w for w in words if not re.match(r"^[A-Z]\w*Txt\.", w)}
    return sorted(w for w in words if w.split(".")[-1] not in label)


def waived(raw, line):
    """A `// a11y: <reason>` comment on the line or the three before it says
    why this pointer area needs no screen reader node (a scrim that Escape
    also closes, a drag surface with keys for the same thing)."""
    return any("// a11y:" in raw[i] for i in range(max(0, line - 4), min(len(raw), line)))


def analyse(path):
    text = open(path, encoding="utf-8").read()
    raw = text.split("\n")
    src = strip_comments(text)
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
                b["direct"] = "".join(direct)
                blocks.append(b)
            last = i + 1
    issues = []
    for b in blocks:
        if b["name"] not in ("Text", "TouchArea"):
            continue
        p = b["parent"]
        role_above = None
        while p is not None:
            if p.get("role") in CONTAINERS:
                break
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
        if b["name"] == "Text" and b.get("role") == "none" and role_above is not None:
            lost = hidden_words(b["direct"], role_above["direct"])
            if lost:
                issues.append((b["line"], "hidden-not-in-label", b["start"],
                               f"shows {', '.join(lost)}; the label of {role_above['name']} at line {role_above['line']} does not"))
        if b["name"] == "TouchArea" and b.get("role") is None and role_above is None and HANDLER.search(b["direct"]) \
                and not waived(raw, b["line"]):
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
