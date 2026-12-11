# glasslet-memo-core

The logic of [Glasslet Memo](../glasslet-memo/README-en.md), without any UI.

The data folder is just a folder of md files: a folder is a board, an `.md` file is a memo. What only the app needs (card places, tints, the trash) lives in a hidden `.glasslet/` folder next to them, so the files stay clean for other editors.

| File | What |
|---|---|
| `src/store.rs` | the data folder: memos, boards, trash, outside changes |
| `src/board.rs` | a board's layout (`.glasslet/board.json`) |
| `src/md.rs` | the md a memo shows when rendered, line by line |
| `src/search.rs` | instant search: part of the text, Hangul initials, small typos |
| `src/prefs.rs` | settings and window places (`~/.config/glasslet/memo/settings.json`) |
| `src/names.rs` | file names (ids, and the names *Save as* gives) |
| `src/i18n.rs`, `src/strings.tsv` | Memo's words in English and Korean |

```sh
cargo test -p glasslet-memo-core
```

---

[Glasslet Memo](../glasslet-memo/README.md)의 로직이에요(UI 없음). 데이터 폴더는 md 파일이 든 폴더일 뿐이에요: 폴더가 보드, `.md` 파일이 메모예요. 앱만 쓰는 정보는 옆의 숨은 `.glasslet/` 폴더에 둬서 다른 편집기에서도 파일이 깨끗해요.
