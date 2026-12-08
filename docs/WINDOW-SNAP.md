# Window snapping

Every Suite window (Calc, Clock, Day, Todo, Memo's notes, list and boards) pulls to nearby edges while it is moved or resized (기현님, 2026-12-08). The logic is in `glasslet-shell/src/snap.rs`, and `drag::Mover` applies it.

## Two stops
Each edge has two stops: **flush** (0 px) and a **gap** (10 logical px). Each stop pulls from 8 logical px away. Coming closer, the gap catches first; pushed on, the edge goes flush; pushed further, it comes free. When two stops are equally near, flush wins.

## What pulls
- The work area of each screen (the screen minus panels): its inner edges.
- Other Suite windows (a `glasslet-` WM_CLASS on X11, a `glasslet-` exe on Windows), visible and not minimised: their outer edges, and their own edge lines when the two windows touch or overlap on the other axis. A window that lies inside the moving one (a memo on its board) does not pull.
- A memo on its board pulls only to the board's inside.

The targets are read once when a drag starts.

## Resize by the app
A system resize border cannot snap, so where the app can place its window (`native::outer_position` is known: Qt on X11/XWayland, Windows) the app resizes itself: the system border is off (`resize-border-width: 0`) and the `ResizeEdges` strip from glasslet-ui sends `resize-by` with the window's min and max size. `Mover::resize_within` keeps the opposite edge where the drag found it, stops the moving edge at the min and max size, then snaps it. On native Wayland the app cannot place windows, so the system border stays and nothing snaps.

## Checked
- KWin X11 on a headless rootful Xwayland: a memo moved to 10 then 0 from the screen edge and came free; a left-edge resize kept the right edge and snapped to the gap; Calc stopped at its max width without moving its other edge.
- Not checked: Windows, GNOME on a real desktop, flicker during resize.
