# glasslet-ui

The glass UI every [Glasslet Suite](../../README-en.md) app shares, as Slint files in `ui/`.

| File | What |
|---|---|
| `ui/shell.slint` | GlassPanel, TitleBar, WindowMenu, PopupMenu, GlassBar, TintList, ConfirmDialog, KeyTooltip, ToastStack, Picker, buttons, MoveHandle |
| `ui/base.slint` | UiTxt (the shell's words), Tip, Tint, Tints, PickItem, Motion, Ease |
| `ui/pages.slint` | settings, help and about pages, Icon, IconButton |
| `ui/logo.slint` | Slint's "Made with Slint" logo drawn as paths (the attribution Slint's royalty-free license asks for; the logo is CC-BY-ND-4.0, © SixtyFPS GmbH; `MadeWithSlint` in pages.slint shows it) |
| `ui/icons.slint` | Material icon paths |
| `ui/glass.slint` | ColourBar, SearchField |
| `ui/time.slint` | ClockFace, FlipCard, Ring, TimeKeypad, Chip, Switch |
| `ui/tile.slint` | GlassTile, FitText, Dashes |

An app lists this crate under `[build-dependencies]` and maps the library name in its `build.rs`:

```rust
let config = slint_build::CompilerConfiguration::new()
    .with_library_paths([("glasslet-ui".to_string(), glasslet_ui::ui_dir())].into());
```

Then `import { TitleBar } from "@glasslet-ui/shell.slint";`. Anything two apps need goes here, never in an app crate. [UI-CHECKLIST.md](../../docs/UI-CHECKLIST.md) lists what every window must have.

---

스위트 앱이 모두 쓰는 유리 UI예요(`ui/`의 Slint 파일). 창 껍데기, 메뉴, 대화상자, 툴팁, 토스트, 색조, 아이콘, 설정·도움말·정보 화면이 있어요. 앱은 이 crate를 `[build-dependencies]`에 두고 `build.rs`에서 라이브러리 이름 `glasslet-ui`를 이 폴더에 연결하고 `"@glasslet-ui/…"`로 가져와요. 두 앱이 쓰는 것은 앱 crate가 아니라 여기에 둬요.
