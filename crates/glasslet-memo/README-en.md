# Glasslet Memo

[한국어](README.md)

Glass sticky notes for the desktop, part of the [Glasslet Suite](../../README-en.md). First version, in Suite 0.3.0.

Each memo is a small glass window that stays where you left it, also after a restart. A memo is a plain `.md` file and a board is a folder, so any editor, Obsidian, git or `cat` can open them.

## Features

- **Memos on the desktop.** Each window remembers its place, size, tint and always-on-top, per monitor. The band on top holds `+` (new memo), pin, source/rendered, the tint and opacity bar, the list shown or hidden, `…` and `×` (hide, not delete). The least height shows the title and about two lines (144 px). A board window's band: `+` (new memo), pin, the board's name, search, (hidden memos), tint, list, `⋮` (the board's menu), `–` (minimize), maximize (a double-click on the bare header too), `×`.
- **Live view.** A memo shows rendered md and you edit it in place, line by line. `Ctrl+E` switches to the source. Headings, lists, checkboxes, quotes, code, links and tables are drawn as glass.
- **The list.** Every memo, newest first, with a search that finds part of the text, Hangul initials (`ㄱㅎ` finds `기현`) and small typos. Pick several with `Ctrl` or `Shift` and open or delete them together.
- **Boards.** A board is a small desktop: a sub-folder whose memos are drawn as frames inside the board window, so a board is one window in the taskbar and Alt+Tab. A memo is either on the desktop or on one board, never both. Memos move and hide with their board and cannot be dragged out; the memo's … menu *Move to…* takes it to the desktop or another board. Double-click the board's name (or F2) to rename it; the palette sets its colour (kept in the folder) and opacity, the pin keeps it on top. The list shows the desktop and each board as its own group; a board's heading opens it. *Delete board* in the board's menu (or on its heading in the list) moves it to the trash with its memos; a board that holds memos asks twice.
- **Shares in and out.** On Android, "Memo" in the share sheet or over selected text makes a new memo; several files shared at once make a memo each (the first 10). A memo's ⋮ menu shares its text, and *Share as a file* sends a `.md` file. On Linux, Memo is in the file manager's "Open with" for `.md` and `.txt`, and `command | glasslet-memo --new -` turns a pipe into a memo (`glasslet-memo --import FILE…` takes files); on Windows, Memo is in "Open with". Only UTF-8 text and Markdown come in, and the shared file is never changed. Plan: [MEMO-SHARE-PLAN.md](../../docs/MEMO-SHARE-PLAN.md).
- **Memo lock.** *Lock* and *Unlock for good* in a memo's menu. A password (Argon2id); the text is stored as XChaCha20-Poly1305 ciphertext inside the same `.md`, and only the title line shows. The first lock shows a recovery key once. Locking asks which password: one already open, a new one, or another memo's. Also: lock a whole board (memos moved into it or made in it are locked too), change the password, hidden as soon as it is locked and *Hide locked memos* (the memo menu, `F12`, `glasslet-cli memo hide`), relock automatically (the setting *Locked memos close after*, and when the screen locks), open with the phone's fingerprint or PIN on Android. The list finds a locked memo by its title only. Design: [MEMO-LOCK-DESIGN-en.md](../../docs/MEMO-LOCK-DESIGN-en.md). From 0.4.2 each memo can have its own password, and a board its own (lock format GLK2, [MEMO-LOCK-KEYS-en.md](../../docs/MEMO-LOCK-KEYS-en.md)). A shut password board covers its whole window with blurred lines and the password card, and its memos are stored with no title line. The recovery key's public key is pinned on the device (`memo/recovery-pin`), and a file of another recovery key raises a warning. Update every device that syncs to 0.4.2 before locking: a memo locked with a key made in 0.4.2 (a first password too) is GLK2, which an app of 0.4.1 or older takes for damaged and keeps read-only, and an app of 0.4.0 or older shows a locked memo as a block of text, where an edit breaks the ciphertext.
- **Data folder.** *Change the data folder…* in the settings picks a folder with the system's dialog, then copies, checks and restarts. *Back to the default folder…* shows while another folder is in use.
- **Trash.** A delete goes to the trash with an Undo toast and `Ctrl+Z`; the trash page restores.
- **Safe with other editors.** Memo never rewrites a file it did not change, and notices when another program changes one.
- **Six tints** (the same as Calc's), a tray icon (closing every window leaves Memo there), Korean and English.

Memos have no names: the file name is an id. *Save as* makes a named copy.

## Keys

| In a memo | | In the list | |
|---|---|---|---|
| `Ctrl+N` | new memo | `/`, `Ctrl+F` | search |
| `Ctrl+E` | source ↔ rendered | `↑` `↓`, `Enter` | choose, open |
| `Ctrl+B` `Ctrl+I` `Ctrl+T` | bold, italic, strikethrough | `Home` `End` `PgUp` `PgDn` | jump |
| `Ctrl+K` | link | `Ctrl+click`, `Shift+click` | pick several |
| `Ctrl+L` | checkbox | `Ctrl+A` | pick all |
| `Ctrl+1` … `Ctrl+3` | heading | `Delete` | delete |
| `Ctrl+W` | hide the memo | `Ctrl+Z` | undo the delete |
| `Ctrl+D` | delete the memo | `Esc` | back |
| `Ctrl+F` | search memos | `F12` | hide locked memos now |
| `F12` | hide locked memos now | | |
| `Esc`, `F1` | close a pop-up, help | | |

Tables: *Insert table* in the right-press menu (an empty three-column table). `Enter` at a row's end adds a row; `Enter` on an empty last row ends the table.

In the rendered text: a press edits right there, a drag selects letters across lines, a press or drag in the left margin selects whole lines, `Shift+click` extends, `Ctrl+A` selects all, `Ctrl+C` copies the md source, `Esc` clears, `Ctrl+click` opens a link.

On a board: `Ctrl+N` new memo (or double-click the board), `Ctrl+F` search (matching memos light up, `Enter` brings the next forward), `F2` rename the board, `F12` hide locked memos now, `Esc` close a pop-up, `F1` help.

## Run

```sh
cargo run --profile fast -p glasslet-memo
cargo run --profile fast -p glasslet-memo -- --list   # open the list too
```

Notes live in `~/.local/share/glasslet/memo/` (`%APPDATA%\glasslet\memo` on Windows, `~/Library/Application Support/glasslet/memo` on macOS); `GLASSLET_MEMO_DIR` or Settings move them. Window places and settings are in `~/.config/glasslet/memo/`. What only the app needs (card places, tints, the trash) is kept in a hidden `.glasslet/` folder beside the md files.

On Linux, Memo runs through XWayland, so that window places can be restored. Tested on X11; GNOME, KDE and Windows are not checked on real machines yet.

The logic is in [glasslet-memo-core](../glasslet-memo-core/README.md). Design: [MEMO-DESIGN.md](../../docs/MEMO-DESIGN.md).
