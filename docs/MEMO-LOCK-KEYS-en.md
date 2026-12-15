# Memo lock: a password per memo, board window lock

Follow-up to MEMO-LOCK-DESIGN. Proposed 2026-12-14 with agy's review of the same day. Decided 2026-12-15 (기현님: as recommended, decision 1 = B, decision 2 = (a)), first implementation done. Where the code differs from this document: §14.

## 1. Now, and the problem
- One password for the whole app (MEMO-LOCK-DESIGN §1). The Vault keeps the password in memory and opens files of other key ids with it.
- So one unlock opens every locked memo. Opening one memo in front of others leaves the rest open too. Instant hide is all or nothing (§9.6).
- Board lock (§9.3, 0c291d9) exists. It encrypts the board's memos with the app password and locks new ones. A closed board window still shows the frame layout, locks and visible titles. There is no board password and no whole-window cover.

New:
- A password per key. One memo per password, or several memos sharing one.
- Password board: the board has its own key; closed, the whole board window is covered.

## 2. Key model
- Key = one master key + its password, told apart by key id (16 random bytes). The v1 format already gives each file its own key id and password wrap, so a password per memo is just a new key.
- When locking a memo, choose:
  - New password: make a new key. The password is asked twice.
  - Use an open key: one of the keys open now. Default. No password typed again.
- One memo = one key. No double encryption (board key + memo key).
- The Vault keeps no password, only the list of open keys. A password is tried on the key id of that window's file only. It does not open other keys with the same password by default (no memo next to it opens silently, no 64 MiB Argon2 per key).
- Exception: among v1 files (GLK1) the password is still tried on other v1 key ids, so users whose two devices made separate first locks still open both at once.
- Key name: the password field must say which password it wants. A one-memo key needs none: the window is that memo. A shared key shows "N memos locked with this password" and the key name. The name is decision 2.

## 3. Password board
- `board.json` gets `"lockKey"`: base64 of the key's header (key id, password wrap, recovery wrap) and a check ciphertext (empty text sealed with that key, header as AAD), so an empty board can still check the password.
- `"locked": true` stays too, so apps 0.4.1 and older never create plain memos in it. They lock with their own key (§6).
- Closed password board window: only the band (board name, buttons); the whole surface is covered by the blurred line pattern. No frame places, counts or titles. Password field in the middle. The list shows "locked board" without a memo count.
- Opening the board opens every memo on the board key. New memos, shares received, CLI `memo new` and moves into the board are locked with the board key. Moving in a memo of another key asks to reseal it with the board key (the CLI refuses without `--reseal`).
- Memos in a password board write no title line (whatever `hideLockedTitles` says). A covered window means nothing if Drive keeps the titles.
- A memo whose key id differs from the board key (sync, old app, conflict copy) is not hidden; it shows "other key". If the board and that memo's key are open, the app asks to reseal it with the board key. It never rewrites silently.
- The flags are plain and sync can change them. If `"lockKey"` is gone or `locked` is false while locked memos remain, the memos stay locked and the app warns. Unlocking happens only when a person chooses it.
- Board unlock: rewrites the board key's memos as plain text and removes `lockKey` and `locked`. Memos of other keys stay as they are.
- Sub-boards are separate. They do not inherit the parent's key.
- Existing v1 locked boards (`locked` only, no `lockKey`) work as now. A menu item "Set board password" makes a new key and reseals the board's memos with it.

## 4. Recovery key
There were two choices. B was chosen (§12, decision 1).

| | A. Recovery key per key | B. One recovery key |
|---|---|---|
| Format | v1 as is | new v2 (GLK2) |
| Making a new key | shows a new recovery key (32 chars) | needs no recovery key |
| To write down | one per key | one |
| What a leaked recovery key exposes | that key's memos | every memo |
| Old apps | read-only for new-key memos | same |
| New dependency | none | X25519 (size to measure) |

How B works:
- An X25519 secret is derived from the recovery key (random 160 bits). Its public key (`recPub`) goes into the v2 header.
- A new master key is wrapped with XChaCha20-Poly1305 under `Blake2b-256("GLK2-rec" || shared || ephemeral public || recPub || key id)`, the shared secret from an ephemeral X25519 key and `recPub`. The recovery key need not be present.
- Against a swapped `recPub`: a `recPub` from a synced file is not trusted as is. Only the `recPub` of a file just opened by password on this device is used (the whole header is the body AAD, so it is unchanged). That was not enough; the implementation pins it on the device (§14, `memo/recovery-pin`). A file with a `recPub` different from the one this device remembers is never used as the model of a new lock, and the app says so.
- Moving an existing v1 user to B: a new recovery key is made and shown once; v2 keys are made only after "I wrote it down". The old v1 recovery key keeps working for the old key.

Either way:
- Opened by the recovery key, the key gets a new password (as §9.1 now).
- No password hint field. The name of decision 2 does that job.

## 5. File format
- With A the memo file format does not change. Only `board.json` gains `lockKey`.
- With B: `<!-- glasslet-lock v2 … -->`, magic `GLK2`. Changes from v1:
  - The recovery wrap becomes `recPub` (32) + ephemeral public key (32) + nonce + wrapped key.
  - A name field (UTF-8, length-prefixed) if decision 2 syncs names.
  - A flag byte: bit 0 = title line present. With a title line, its hash is in the AAD too. Now the title line is outside the AAD, so someone can change only the title to make a memo look like another.
- v1 files stay v1 when saved again. They change only when a person chooses "reseal".
- Apps 0.4.1 and older treat a locked file that is not `GLK1` as damaged and keep it read-only; they never rewrite it. Check once more at implementation on every app path (list, window, board, sync merge).

## 6. Compatibility and migration
- Nothing is migrated by force. Existing locked memos stay on the "existing password" key (one or more v1 key ids) and open as now.
- Split keys: while open, pick memos (several allowed) and reseal them with a new password. The same memos in the trash too.
- Merge keys: for v1 users with two key ids, or the same password made several times. Reseal under one key.
- Changing a password makes a new key id and master key (now it rewraps the same key id). The body AAD covers the header, so every file is rewritten anyway: same cost. No key id ends up with two passwords when only some files have synced. Files left on the old key id open with the old password and show as "N memos to reseal".
- Device order: update every device before making new keys. Memos an old app puts into a locked board get that app's v1 key; the new app shows them as "other key" (§3).

## 7. Open state and hiding
- Each key opens and closes on its own.
- F12, `glasslet-cli memo hide`, auto-lock, screen lock: close every key. The panic key must not depend on focus.
- Memo window … menu "Hide this key only": removes that window's key from memory. Other windows on the same key are covered too, and the count is shown. "Hide board" in the board band menu does the same.
- No timer per key. One auto-lock as now.
- A key stays open until auto-lock after its last window closes, so reopening a window needs no password again.

## 8. CLI
- `--password-stdin` keeps its meaning (one first line). Several passwords come another way, so as not to collide with the body of `edit ID -` or the two lines of `--change-password`.
- `--password-file FILE`: passwords of several keys. Per line `keyIdPrefix<TAB>password`, or the password alone. With a prefix it is tried on that key only. Without, it is tried on each key id that must open, and the command stops and asks for prefixes when (password lines × key ids) exceeds 32. `FILE` may be `/dev/fd/N` or `<(…)`. A file readable by others gives a warning.
- `memo key ls [--json]`: key id prefix, name (if any), memo count, boards using it, format (v1/v2). No secrets.
- `memo lock ID… --new-key` (new key; the new password is the first line of `--password-stdin`, §14) / `--key PREFIX` (that key; password by `--password-stdin` or `--password-file`).
- `memo key split ID… [--name N]` (`--password-stdin`: the current password, then the new one), `memo key merge PREFIX… --into PREFIX`, `memo key passwd PREFIX` (`--change-password` changes the password of every key the current one opens, §14).
- `memo lock --board B --new-key|--key PREFIX`: makes a password board (today's `--board` plus a key choice). `memo unlock --board B`.
- Lending the running app's open keys to the CLI (local IPC) is decided with the open "unlock session" decision (cli-agent-feedback). Off by default.
- Acceptance scenario (waiting now): 23 memos with passwords into one password board.
  ```
  glasslet-cli memo board new vault
  glasslet-cli memo lock --board vault --new-key --password-stdin < pw.txt
  glasslet-cli memo import --jsonl --board vault --password-file pw.txt < secrets.jsonl
  ```
  `--new-key` takes the first line of standard input (`pw.txt`) as the new password; `import` opens the board key with the same line through `--password-file`. The password is set once, all 23 are locked with the board key, and no plain text reaches the disk.

## 9. Android
- `lock.bio` now holds every open key. One fingerprint opening every key defeats the split.
- Per key, "Open this key by fingerprint or PIN". Only those keys go into `lock.bio`. After system authentication only the key id the window asks for is taken out. Off by default. The "existing password" key of existing users keeps the current setting.
- When a password change gives a key a new key id, its `lock.bio` entry is replaced on that device. Other devices replace it the next time they open it by password.
- Password boards, key choice and hide menus use the same Slint UI as the desktop.

## 10. Sync
- Each memo file carries its own key header, so no key file is synced. A password board's key lives in `board.json`.
- One device reseals a memo (K1 → K2) while another edits it on K1: a conflict copy, as now. With both keys open, the two versions are shown side by side.
- Two devices change a board's `lockKey` at once: in the three-way merge one side wins (later time). Memos sealed with the losing key show as "other key" and a person reseals them.
- Visible on Drive: file names (ids), sizes, change times, which files share a key id, the layout and board names in `board.json`. That memos share a key is not hidden.

## 11. Risks
- Lost passwords: more keys, more to forget. B covers it with one recovery key; A needs one per key. Losing both loses the memos (as now).
- Typing cost: every password typed costs. The default is "use an open key"; a new password is made only when chosen.
- Leaking names: decision 2.
- Old apps: §5, §6.

## 12. Decisions (2026-12-15, 기현님: as recommended)
1. Recovery key: B (one). Why it was recommended: A password typed daily and a recovery key kept on paper are exposed in different ways, and writing down 32 characters per key is a real burden. B needs GLK2, X25519 and every device updated first.
2. Key names: (a) plain in the file header and `board.json`, synced. The other options were (b) this device only and (c) none. Empty by default, with a note not to put secrets in names. (b) is useless on other devices.

## 13. Steps
1. Core: multi-key Vault (no stored password, v1 exception), make and choose keys, split and merge, password change = new key id. Tests.
2. Password board: `lockKey`, window cover, moves in, "other key".
3. Hide menu, key choice UI, `memo key …`, `--password-file`, the 23-memo e2e.
4. (If B) GLK2, remembered `recPub`, title in AAD.
5. Android `lock.bio` per key.

## 14. First implementation (2026-12-15)
- Core: `lock.rs` GLK2 (key sealed to the recovery public key, name, title flag and title AAD), a Vault of several keys. `store.rs` password boards (`lockKey`), key split and merge, a new password per key, `open_by_password` (the one key a password opens), `open_by_recovery` (every key).
- App: the lock screen is redrawn as a glass card (`ui/lock.slint`). The same card serves a locked memo, choosing the password to lock with (an open key, a new password, another password), a new password (name, twice), the recovery key and the board cover. The list's password dialog changes a password and sets a board's password.
- CLI: `memo key ls|split|merge|passwd|rename`, `--password-file`, `memo lock --new-key|--key|--name`.
- Differences:
  - (Fixed in the 2026-12-15 audit) `recPub` is remembered on the device: the state folder's `memo/recovery-pin` (one per device, whatever the data folder is called or wherever it moves), never synced. It holds the first recovery key made, the one of a file opened by the recovery key, or, with none remembered, the first v2 header opened. A file opened by password with another `recPub` is not used: that key's header is wrapped again for the remembered `recPub`, so later writes do not copy it. The app warns on the opened memo and in a toast, the CLI on stderr. A pin the CLI wrote while the app runs is read again. `--new-recovery` makes a new recovery key even with one remembered, and remembers it. Someone who knows that key's password can seal the body again, so the header's tag alone did not stop the swap. With a remembered `recPub` a new key is made with no key open.
  - Moving from v1: the new key is made and the memo locked first, then the recovery key shows. Hiding waits while the recovery key is on screen (the order of §9.1 today).
  - CLI `--new-key` takes the new password only from the first line of `--password-stdin`. `--password-file` lines are other keys' passwords.
  - The list still shows a shut password board's memo rows ("Locked memo" in place of the title, times). Hiding them (§3) is left.
  - Left: the memo menu's "Hide this key only" and the board's "Hide board", asking before moving another key's memo into a board (app), the board's "other key" mark, Android `lock.bio` per key (not checked on a device).
