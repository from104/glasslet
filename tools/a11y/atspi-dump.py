#!/usr/bin/env python3
"""Dump the AT-SPI tree of the running apps, one line per node.

Run inside tools/a11y/session.sh (a private a11y bus), never on the live
desktop. Output: depth, role, name, description, states (focusable,
focused, showing), actions. With --issues, print only the nodes a screen
reader user cannot use: an actionable or focusable node without a name, and
a label without a name (an empty or glyph-only Text).
"""
import sys
import warnings

warnings.filterwarnings("ignore", category=DeprecationWarning)  # get_action_name: the replacement clashes with Accessible.get_name
import gi

gi.require_version("Atspi", "2.0")
from gi.repository import Atspi  # noqa: E402

ISSUES = "--issues" in sys.argv  # --focused: print only the focused node
APP = next((a for a in sys.argv[1:] if not a.startswith("--")), None)
SILENT_ROLES = {"filler", "panel", "frame", "window", "application", "unknown", "redundant object"}


def actions(node):
    try:
        act = node.get_action_iface()
    except Exception:
        return []
    if act is None:
        return []
    return [act.get_action_name(i) for i in range(act.get_n_actions())]


def prev_name(node):
    """The nearest earlier sibling with a name: where a nameless node sits."""
    try:
        i = node.get_index_in_parent()
        p = node.get_parent()
        for j in range(i - 1, -1, -1):
            n = p.get_child_at_index(j).get_name() or ""
            if n.strip():
                return n
    except Exception:
        pass
    return ""


def extents(node):
    try:
        e = node.get_component_iface().get_extents(Atspi.CoordType.WINDOW)
        return f"{e.x},{e.y} {e.width}x{e.height}"
    except Exception:
        return "?"


def parent_name(node):
    p = node.get_parent()
    while p is not None:
        n = p.get_name() or ""
        if n.strip():
            return f"{p.get_role_name()}:{n}"
        p = p.get_parent()
    return ""


def walk(node, depth, out):
    try:
        role = node.get_role_name()
        name = node.get_name() or ""
        desc = node.get_description() or ""
        st = node.get_state_set()
        acts = actions(node)
    except Exception as e:  # node vanished
        out.append(f"{'  ' * depth}<gone {e}>")
        return
    flagnames = [n for s, n in ((Atspi.StateType.FOCUSABLE, "focusable"), (Atspi.StateType.FOCUSED, "FOCUSED"),
                                (Atspi.StateType.SHOWING, "showing"), (Atspi.StateType.CHECKED, "checked"))
                 if st.contains(s)]
    if ISSUES and "showing" not in flagnames and role != "application":
        return  # hidden (a closed pop-up): the screen reader skips it
    unnamed = not name.strip() and role not in SILENT_ROLES
    # A nameless label is an empty or glyph-only Text: a screen reader stops
    # on it and says nothing. Report it with its parent, to find it.
    empty_label = unnamed and role == "label"
    usable = unnamed and not empty_label and (acts or "focusable" in flagnames)
    if not ISSUES or usable or empty_label:
        out.append(f"{'  ' * depth}[{role}] {name!r}"
                   + (f" desc={desc!r}" if desc else "")
                   + (f" {{{','.join(flagnames)}}}" if flagnames else "")
                   + (f" act={acts}" if acts else "")
                   + (f" in={parent_name(node)!r} after={prev_name(node)!r}" if ISSUES else "")
                   + f" at={extents(node)}")
    for i in range(node.get_child_count()):
        try:
            child = node.get_child_at_index(i)
        except Exception:
            continue
        if child is not None:
            walk(child, depth + 1, out)


def focused(node, path):
    """The focused node under `node`, with the names of its ancestors."""
    try:
        if node.get_state_set().contains(Atspi.StateType.FOCUSED):
            return node, path
        for i in range(node.get_child_count()):
            c = node.get_child_at_index(i)
            if c is None:
                continue
            hit = focused(c, path + [c.get_name() or ""])
            if hit:
                return hit
    except Exception:
        pass
    return None


def main():
    desktop = Atspi.get_desktop(0)
    if "--focused" in sys.argv:
        for i in range(desktop.get_child_count()):
            app = desktop.get_child_at_index(i)
            if app is None or (APP and APP not in (app.get_name() or "")):
                continue
            hit = focused(app, [])
            if hit:
                node, path = hit
                print(f"[{node.get_role_name()}] {node.get_name()!r} at={extents(node)}")
            else:
                print("(no focused node)")
        return
    out = []
    for i in range(desktop.get_child_count()):
        app = desktop.get_child_at_index(i)
        if app is None:
            continue
        if APP and APP not in (app.get_name() or ""):
            continue
        out.append(f"== app {app.get_name()!r}")
        walk(app, 0, out)
    print("\n".join(out))


if __name__ == "__main__":
    main()
