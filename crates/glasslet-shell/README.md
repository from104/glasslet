# glasslet-shell

What every [Glasslet Suite](../../README-en.md) app shares in Rust. No Slint markup lives here; the shared UI is in [glasslet-ui](../glasslet-ui/README.md).

| File | What |
|---|---|
| `src/lib.rs` | display server choice (XWayland on Linux, `GLASSLET_WAYLAND=1` for native), `open_url` |
| `src/window.rs` | KDE blur hint, X11 frame keeping, size limits, window places, Windows live resize, `OsModifiers` (the desktop's sticky Ctrl/Alt) |
| `src/drag.rs` | moving a frameless window by a drag on its glass |
| `src/paths.rs` | the config root (`GLASSLET_CONFIG_DIR`) and app folders (`calc/`, `memo/` …), copying 0.2 files, atomic saves |
| `src/time.rs` | local time without a time crate |
| `src/pick.rs` | the system's folder dialog: the XDG portal (kdialog or zenity when none answers), the Windows shell dialog |
| `src/instance.rs` | one running copy per app, and an inbox other processes write to |
| `src/reminders.rs` | the reminders folder Memo writes and Clock rings |
| `src/desktop.rs` | system notifications with buttons, and whether a tray host is there (Linux, D-Bus) |
| `src/look.rs` | light or dark per app, and the desktop's reduced motion |
| `src/tint.rs` | the six shared tints, and old tint names |
| `src/update.rs` | the release check, SHA-256, installing an update by how the copy was installed (feature `update`, Clock only) |

Every app's winit event hook must call `OsModifiers::handle`, so that the system's sticky keys reach it.

---

스위트 앱이 모두 쓰는 Rust 부분이에요. Slint 마크업은 없고, 함께 쓰는 UI는 [glasslet-ui](../glasslet-ui/README.md)에 있어요. 디스플레이 서버 선택, 창 도우미(위치, 크기 제한, 끌어 옮기기), 설정 폴더와 원자적 저장, 로컬 시간, 데스크톱 고정 키(`OsModifiers`)를 담고 있어요. 앱마다 winit 이벤트 훅에서 `OsModifiers::handle`을 불러야 시스템 고정 키가 통해요.
