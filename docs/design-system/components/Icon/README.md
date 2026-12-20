The suite's 81 UI icons: 24 × 24 SVG paths, filled with the ink (or an accent ink), drawn at 14–18px.

- Source: `Icons` in `glasslet-ui/ui/icons.slint`. Paths from Google's Material Icons and, for `chip` and `op-*`, Pictogrammers' Material Design Icons (both Apache-2.0).
- `Glasslet.icon(name)` returns the SVG; `Glasslet.icons` holds the path data. Never draw an icon in a raw colour: use `ink`, its alpha steps, or `Look.ink(accent)`.
