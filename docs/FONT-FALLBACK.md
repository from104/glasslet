# Symbol fallback fonts (desktop)

## The problem

On Windows many signs (☐ ☑ ✓ ★ ♥ ⚠, math, some arrows) came out as boxes, most visibly in Memo. Hangul was fine.

## Why

Slint lays out text with parley, and parley asks fontique for fallback fonts per *script*:

- A sign has the Common script, and parley gives it the script of the words around it, so ☐ in "Buy milk ☐" is looked up as **Latin** (Hangul text: as Hangul).
- fontique's DirectWrite backend (`fontique-0.12.0/src/backend/dwrite.rs`, `fallback`) has no "fonts for a script" call. It asks `IDWriteFontFallback::MapCharacters` for a **sample** of the script ("abcdefg" for Latin) and keeps the **one** family it gets: Segoe UI. Segoe UI has no ☐ ★ ✓, and nothing else is tried, so the glyph is missing.
- The Common/Symbols scripts (Zyyy, Zsym) have no sample, so a run of signs alone gets no system fallback at all.
- The apps ask for "Noto Sans", which Windows does not have, so the family stack adds nothing either.

Linux is fine because fontconfig's answers cover the signs. Android had the same shape of problem with Hangul and signs (`docs/MOBILE-BUILD.md`, `hangul_font.rs`).

## The fix

`glasslet-shell/src/fonts.rs`, called from `window::select_renderer()` once the backend is chosen, so every desktop app gets it:

- For Latn, Hang, Hani, Zyyy and Zsym, the fallback list becomes **the system's own pick first**, then the system symbol fonts by name: Segoe UI Symbol, Segoe UI Emoji, Cambria Math, Malgun Gothic, Lucida Sans Unicode, Arial Unicode MS (if Office put it there), MS Gothic. Missing names are skipped. No font is bundled, so the binary does not grow.
- `set_fallbacks`, not `append_fallbacks`: once a key has a list, fontique never asks the system for it again, and the system's answer is stored only in one collection clone. So the system's pick is read with `fallback_families` and put first in the list we set; else Hangul would lose Malgun Gothic.
- Only a few scripts: each costs one DirectWrite lookup at start.
- macOS gets the same with Apple Symbols, Apple Color Emoji, STIX Two Math, Apple SD Gothic Neo (not checked on a Mac). Linux: no change.
- Emoji clusters already ask for the generic emoji family (Segoe UI Emoji); this does not touch them.

Environment:
- `GLASSLET_FONT_FALLBACK="Family A,Family B"` replaces the list, on any OS.
- `GLASSLET_DEBUG_FONTS=1` prints each script's final list to stderr.

## Checked

- `cargo check --target x86_64-pc-windows-gnu` passes.
- Linux, headless sway, Memo with `GLASSLET_FONT_FALLBACK`: the lists come out as "system pick, then ours" (`fonts: Latn → DejaVu Sans, Noto Sans Math`), unknown names are skipped, the app renders as before.
- **Not checked on Windows yet**: that the signs now render. If one still shows a box there, run with `GLASSLET_DEBUG_FONTS=1` and see which listed font should carry it.
