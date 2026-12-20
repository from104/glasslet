The window itself: a drawn glass pane with three radial light spots over the tint's gradient.

- Source: `GlassPanel` in `glasslet-ui/ui/shell.slint`. Every app window is one.
- 22px corners and a 1px `edge` border; square with no border in full screen (F11).
- Dark: `linear-gradient(150deg, <tint>-top, <tint>-bottom)` with spot-a 55 %, spot-b 45 %, spot-c 35 % radial lights. Light: the tint's `note` paper.
- Never depends on compositor blur. Below 80 % opacity a `plate` fills behind text.
- Pick the tint with `.gl-tint-<name>` (autumn, forest, azalea, amethyst, ocean, grey).
