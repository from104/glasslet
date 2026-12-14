# Memo lock design

The concrete form of MEMO-DESIGN §7. Roadmap item 5, 2026-12-13. A password per memo and password boards: MEMO-LOCK-KEYS-en (proposal).

## 1. Principles
- A locked memo's text is never left in plain form on disk, in Drive or on another device (the exceptions are listed in §6).
- One password for the whole app. If it is lost, only the recovery key opens. With both lost, nothing can be recovered.
- A locked memo is the same `.md` file. Names, boards, trash, sync and conflict copies go through the existing code unchanged.
- The title shows. File names are ids, so the title is kept as its own line (`# title`). The list, boards and search use that line.

## 2. File format (v1)
```
<!-- glasslet-lock v1: 잠긴 메모입니다. Glasslet Memo에서 여십시오. A locked memo: open it in Glasslet Memo. -->
# title
BASE64 (a line break every 76 characters)
```
- A first line that starts with `<!-- glasslet-lock v` marks a locked memo. Other md tools show a comment, the title and a block of letters.
- The `# title` line is made again from the text's title on every write. No title, no line. It is not encrypted and not in the AAD: changing it does not stop the text from opening.
- The decoded BASE64 is these bytes in order (integers little-endian).

| Bytes | Content |
|---|---|
| 4 | `GLK1` |
| 16 | key id (random per master key) |
| 4·4·4 | Argon2id m (KiB)·t·p |
| 16 | password salt |
| 24 + 48 | master key wrapped by the password: XChaCha20-Poly1305 nonce, ciphertext (32 + tag 16) |
| 4·4·4 | recovery key Argon2id m·t·p |
| 16 | recovery key salt |
| 24 + 48 | master key wrapped by the recovery key |
| 24 | text nonce |
| rest | text ciphertext (UTF-8 md + tag 16) |

- The master key (32 bytes) encrypts the text with XChaCha20-Poly1305. The text nonce is new on every write.
- All bytes before the text (the header) are the text's AAD. A changed header does not open.
- The AAD of a key wrap is `GLK1` + key id.
- Password KDF: Argon2id m=65536 (64 MiB), t=3, p=1. The recovery key is 160 random bits, so m=8192, t=1.
- The recovery key is shown as 32 Crockford base32 characters in groups of four (`ABCD-EFGH-…`). Input ignores case, `-` and spaces.

## 3. Keys
- Every header holds the wrapped master key. There is no key file, so another device opens the memos once the memo files sync.
- First lock: with no locked memo in the folder, the password is asked twice, a master key and a recovery key are made, and the recovery key is shown once.
- Later locks use the key already open (the same header wraps). With locked memos present and the lock not open yet, the password is asked first.
- Two devices that each lock first before syncing make two key ids. With the same password both open by it. With different passwords each memo opens by its own device's password. The app keeps the open keys by key id.
- Opened by the recovery key: only memos of that key id open, and new locks use that key.

## 4. Open state
- Keys and the password stay in memory only (`zeroize`), never on disk or in settings.
- Auto-lock: N minutes after the last use (setting `lockAfter`: 1, 5, 15, 60, default 5, 0 = until the app quits). Open locked memo windows clear their text and cover it with the password field, over blurred lines of text drawn at random each time (nothing of the real text, as many as the window holds). A window with unsaved text, or held by an outside change, delays this until the text is on disk.
- Locking a memo or a board shuts the lock there and then (§9.6). The lock no longer stays open with the memo just locked still on screen.
- In the list and on boards a locked memo shows a lock and its title. Search finds the title only.

## 5. Write order
- Lock: encrypt in memory and decrypt again to compare. If equal, write atomically (temp file + rename), read back and decrypt. On any mismatch the plain text is written back. The data folder's write lock is held throughout; a file changed outside in the meantime is not locked.
- An open locked memo is encrypted again with the same key on every save.
- A locked file that does not open (damaged, unknown key) is read only and never written again.
- Unlock for good: the plain text is written back with the same atomic write.

## 6. Where plain text can remain
| Place | Handling |
|---|---|
| Older Drive revisions and Drive trash from before the lock | They remain. Drive keeps them. A note says so |
| The same memo in Memo's trash (`.glasslet/trash`) from before the lock | A separate deleted copy, so it remains |
| Text in an open window, the clipboard | Memory. Auto-lock clears the window |
| The temp copy of `glasslet-cli memo edit` | `$EDITOR` editing of a locked memo is refused. `TEXT` and `-` are accepted |
| Android share (`cache/share`) | Only when a person chose to share it while open. Removed after a day |
| Apps 0.4.0 and older | They show a locked memo as a block of letters. Editing it there breaks the ciphertext. Update every device before using the lock |
| Android `files/lock.bio` | Not plain: the master keys encrypted by a Keystore key that needs authentication |

## 7. CLI
- `memo lock ID… [--set]`, `memo unlock ID…`: the password comes only from `--password-stdin` (the first line of standard input), never from argv. `--set` sets the first password when no memo is locked and prints the recovery key once.
- `show` and `edit` of a locked memo: without `--password-stdin`, or with a wrong one, exit code 4. For `edit ID -` the text starts after the first line.
- Search (`ls --search`, `search`) finds only the title of a locked memo.
- `ls --json` and `show --json` carry `"locked"`.
- `memo hide`: a running Memo hides the locked memos now (§9.6). With Memo not running there is nothing to do (`--json`: `"running": false`).

## 8. Stages
- Stage 1: format, core, UI shared by desktop and phone (lock and unlock a memo, password field, recovery key), auto-lock setting, CLI.
- Stage 2: board lock (new memos on the board are locked too), password change, hide titles, Android fingerprint or PIN (Keystore), lock on screen lock. §9.

## 9. Stage 2
### 9.1 Change the password
- Only while open. The current password is asked again. When the lock was opened by the recovery key (the password is forgotten), a new one is set without it.
- The master key and the recovery key stay. For each open key only the password slot (the first wrap in the header) is made again with a new salt, nonce and password.
- The header is the body's AAD, so every locked memo is encrypted again with a new nonce and written atomically. Locked memos in the trash too.
- A file that fails does not stop the rest; the count is shown. It still opens with the old password. Changing to the same new password again rewrites only those.
- Other devices: synced files open with the new password. A device that saves while it still holds the old key writes the old wrap back; the next save here gives the new one. The app does not rewrite files on its own when it sees them (two devices would undo each other).
- CLI: `memo lock --change-password --password-stdin` (first line the current password, second the new one).

### 9.2 Hide titles
- Setting `hideLockedTitles` (off by default). When on, a locked memo is written without the `# title` line. The format stays v1 (the line was always optional).
- Changing it rewrites every locked memo while the lock is open; while shut, at the next save.
- A locked memo without a title shows as "Locked memo" in the list and on boards and is not found by search.
- CLI: `glasslet-cli memo lock --titles hide|show --password-stdin` changes the setting and writes every locked memo again at once. A running app reads this key from settings.json and does the same (it is not a synced key). CLI commands that write a locked memo while titles show print a warning.
- A plain title already uploaded can stay in Drive's older revisions. A secret put in a title has to be changed itself.

### 9.3 Board lock
- Top-level `"locked": true` in `board.json`. The sync's three-way merge treats it like any other key.
- Lock a board: write the flag and lock every plain memo of that board (not its sub-boards). Unlock a board: clear the flag and unlock its locked memos.
- Ways a memo enters a locked board: a new memo, share in, CLI `memo new`, put in a group (move), sync. The first four lock before writing. With the lock shut, a new memo asks for the password first and a move is refused. A plain memo put there by sync or an older app is found and locked by the app while the lock is open.

### 9.4 Lock on screen lock
- Desktop Linux: `ActiveChanged(true)` of `org.gnome.ScreenSaver` and `org.freedesktop.ScreenSaver` on the session bus, and the logind session's `Lock` signal on the system bus. Windows: the input desktop changes (checked every 5 s). Android: `ACTION_SCREEN_OFF`.
- It does what auto-lock does (a window with unsaved text waits until written). Setting `lockOnScreenLock` (on by default).

### 9.5 Android fingerprint or PIN
- Turned on in settings; a shut lock asks for the password first. Permission: `USE_BIOMETRIC`. One system authentication (fingerprint or the screen lock PIN) encrypts the open master keys (key id + key) with an AES-GCM key in AndroidKeyStore; the result is `files/lock.bio` in the app's own folder. The password is not stored.
- The Keystore key needs user authentication (fingerprint or the screen lock PIN) on every use. The PIN is a key too, so enrolling a new fingerprint does not void it (checked on the emulator). Anyone who knows the phone's PIN can open locked memos while this is on. When the key dies (the screen lock removed, for example) or `lock.bio` is damaged, it is deleted and the password is asked.
- When the lock panel appears, the system prompt opens at once. Cancel leaves the password field. The wraps of an opened key come from the header of a locked memo with that key id.
- `lock.bio` is not synced and not backed up (`allowBackup=false`). A password change keeps it working, since the master key stays.

### 9.6 Hide now
- Locking a memo or a board shuts the lock at once. A first lock shuts it after the recovery key, at "I wrote it down".
- "Hide locked memos" in a memo window's … menu and right-press menu (only in a window showing a locked memo). Key `F12` (memo window, list, board; one key, no modifier). `glasslet-cli memo hide` does the same.
- It does what auto-lock does: open locked memo windows write their unsaved text first, the keys leave memory, and every locked memo window covers its text with the password field. There is one key, so a single memo cannot be hidden alone.
- A window held by an outside change delays it until that text is on disk, with the note "Locked memos hide once their text is saved."
