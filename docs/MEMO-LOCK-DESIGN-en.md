# Memo lock design

The concrete form of MEMO-DESIGN §7. Roadmap item 5, 2026-12-13.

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
- Auto-lock: N minutes after the last use (setting `lockAfter`: 1, 5, 15, 60, default 5, 0 = until the app quits). Open locked memo windows clear their text and cover it with the password field. A window with unsaved text, or held by an outside change, delays this until the text is on disk.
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

## 7. CLI
- `memo lock ID… [--set]`, `memo unlock ID…`: the password comes only from `--password-stdin` (the first line of standard input), never from argv. `--set` sets the first password when no memo is locked and prints the recovery key once.
- `show` and `edit` of a locked memo: without `--password-stdin`, or with a wrong one, exit code 4. For `edit ID -` the text starts after the first line.
- Search (`ls --search`, `search`) finds only the title of a locked memo.
- `ls --json` and `show --json` carry `"locked"`.

## 8. Stages
- Stage 1: format, core, UI shared by desktop and phone (lock and unlock a memo, password field, recovery key), auto-lock setting, CLI.
- Stage 2: board lock (new memos on the board are locked too), password change, Android fingerprint or PIN (Keystore), lock on screen lock.
