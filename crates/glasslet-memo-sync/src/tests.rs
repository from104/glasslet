//! Two (or three) PCs and one fake Drive. Every test ends with the
//! invariant check: each text either side had before a sync is still
//! somewhere after it (a memo, a conflict copy, the trash, or Drive).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use glasslet_drive::fake::Fake;
use glasslet_google::hash::md5_hex;

use crate::engine::{Opts, Report, sync};
use crate::remote::Remote;
use crate::state::State;

fn tmp(name: &str) -> PathBuf {
    static ONCE: std::sync::Once = std::sync::Once::new();
    let base = std::env::temp_dir().join(format!("glasslet-memo-sync-test-{}", std::process::id()));
    ONCE.call_once(|| {
        // SAFETY: set once, before any test reads it.
        unsafe { std::env::set_var("GLASSLET_STATE_DIR", base.join("_state")) };
    });
    let p = base.join(name);
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

struct Pc {
    root: PathBuf,
    st: State,
}

impl Pc {
    fn new(dir: &Path, n: &str) -> Pc {
        let root = dir.join(n);
        std::fs::create_dir_all(&root).unwrap();
        Pc {
            root,
            st: State::default(),
        }
    }
    fn put(&self, rel: &str, text: &str) {
        let p = crate::local::abs(&self.root, rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }
    fn get(&self, rel: &str) -> Option<String> {
        std::fs::read_to_string(crate::local::abs(&self.root, rel)).ok()
    }
    fn rm(&self, rel: &str) {
        // As the app does: into the trash.
        let st =
            crate::local::trash_if(&self.root, rel, &md5_hex(self.get(rel).unwrap().as_bytes()))
                .unwrap();
        assert!(st.is_some());
    }
    fn mv(&self, from: &str, to: &str) {
        let p = crate::local::abs(&self.root, to);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::rename(crate::local::abs(&self.root, from), p).unwrap();
    }
    /// Every text in the data folder (memos, conflict copies, trash, backups).
    fn texts(&self) -> Vec<String> {
        fn walk(d: &Path, out: &mut Vec<String>) {
            for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
                if e.file_type().unwrap().is_dir() {
                    walk(&e.path(), out);
                } else if e.file_name().to_string_lossy().ends_with(".md") {
                    out.push(std::fs::read_to_string(e.path()).unwrap_or_default());
                }
            }
        }
        let mut out = Vec::new();
        walk(&self.root, &mut out);
        out
    }
    fn memos(&self) -> BTreeMap<String, String> {
        crate::local::scan(&self.root)
            .unwrap()
            .memos
            .into_iter()
            .map(|(k, v)| (k, v.text))
            .collect()
    }
    fn sync_with(&mut self, d: &Fake, allow: bool) -> Report {
        let mut r = d.clone();
        let opts = Opts {
            allow_deletes: allow,
            now: 1_000_000_000,
            account: "me@x".into(),
        };
        sync(&self.root, &mut self.st, &mut |_| {}, &mut r, &opts)
    }
    fn sync(&mut self, d: &Fake) -> Report {
        let r = self.sync_with(d, false);
        assert!(r.errors.is_empty(), "{:?}", r.errors);
        r
    }
}

/// Every text in `before` is still on some PC or on Drive.
fn invariant(before: &[String], pcs: &[&Pc], d: &Fake) {
    let mut now: BTreeSet<String> = d.texts().into_iter().collect();
    for p in pcs {
        now.extend(p.texts());
    }
    for t in before {
        assert!(now.contains(t), "lost: {t:?}");
    }
}

/// What the user has now: every memo on every PC. (Drive's text is the
/// last synced one; a PC's edit replaces it on purpose.)
fn all_texts(pcs: &[&Pc], _d: &Fake) -> Vec<String> {
    let mut v = Vec::new();
    for p in pcs {
        v.extend(p.memos().into_values());
    }
    v
}

fn settle(a: &mut Pc, b: &mut Pc, d: &Fake) {
    for _ in 0..2 {
        a.sync(d);
        b.sync(d);
    }
}

#[test]
fn both_ways_and_first_sync_is_a_union() {
    let dir = tmp("union");
    let d = Fake::new();
    let (mut a, mut b) = (Pc::new(&dir, "a"), Pc::new(&dir, "b"));
    a.put("one.md", "from a");
    a.put("업무/two.md", "board memo");
    b.put("three.md", "from b");
    b.put("one.md", "b's own one"); // same name, other text: two memos
    let before = all_texts(&[&a, &b], &d);
    settle(&mut a, &mut b, &d);
    assert_eq!(a.memos(), b.memos());
    assert_eq!(a.memos().len(), 4);
    invariant(&before, &[&a, &b], &d);
    // Quiet when nothing changed.
    let r = a.sync(&d);
    assert!(!r.changed(), "{r:?}");
}

#[test]
fn edits_go_across_and_conflicts_keep_both() {
    let dir = tmp("conflict");
    let drive = Fake::new();
    let (mut pc_a, mut pc_b) = (Pc::new(&dir, "a"), Pc::new(&dir, "b"));
    pc_a.put("m.md", "v1");
    settle(&mut pc_a, &mut pc_b, &drive);
    pc_a.put("m.md", "v2 from a");
    pc_a.sync(&drive);
    pc_b.sync(&drive);
    assert_eq!(pc_b.get("m.md").as_deref(), Some("v2 from a"));
    // Both edit offline.
    pc_a.put("m.md", "a's v3");
    pc_b.put("m.md", "b's v3");
    let before = all_texts(&[&pc_a, &pc_b], &drive);
    pc_a.sync(&drive);
    let r = pc_b.sync(&drive);
    assert_eq!(r.conflicts.len(), 1);
    settle(&mut pc_a, &mut pc_b, &drive);
    assert_eq!(pc_a.memos(), pc_b.memos());
    assert_eq!(pc_b.get("m.md").as_deref(), Some("b's v3"));
    assert!(pc_a.memos().values().any(|t| t == "a's v3"));
    invariant(&before, &[&pc_a, &pc_b], &drive);
    // A third PC settles nothing new and makes no extra copies.
    let mut c = Pc::new(&dir, "c");
    c.sync(&drive);
    c.sync(&drive);
    assert_eq!(c.memos(), pc_a.memos());
}

#[test]
fn deletes_go_to_the_trash_and_edits_beat_deletes() {
    let dir = tmp("deletes");
    let d = Fake::new();
    let (mut a, mut b) = (Pc::new(&dir, "a"), Pc::new(&dir, "b"));
    a.put("x.md", "x");
    a.put("y.md", "y");
    a.put("z.md", "z");
    a.put("w.md", "w");
    settle(&mut a, &mut b, &d);
    a.rm("x.md");
    a.sync(&d);
    assert!(a.get("x.md").is_none(), "came back in the same run");
    let r = b.sync(&d);
    assert_eq!(r.trashed, 1);
    assert!(b.get("x.md").is_none());
    assert_eq!(b.get(".glasslet/trash/x.md").as_deref(), Some("x"));
    // Deleted on a, edited on b: the edit wins.
    a.rm("y.md");
    b.put("y.md", "y edited");
    let before = all_texts(&[&a, &b], &d);
    a.sync(&d);
    b.sync(&d);
    a.sync(&d);
    assert_eq!(a.get("y.md").as_deref(), Some("y edited"));
    // Edited on a, deleted on b: the edit wins too.
    a.put("z.md", "z edited");
    b.rm("z.md");
    b.sync(&d);
    a.sync(&d);
    b.sync(&d);
    assert_eq!(b.get("z.md").as_deref(), Some("z edited"));
    invariant(&before, &[&a, &b], &d);
    // Restored from the trash on b: comes back everywhere.
    b.mv(".glasslet/trash/x.md", "x.md");
    b.sync(&d);
    a.sync(&d);
    assert_eq!(a.get("x.md").as_deref(), Some("x"));
}

#[test]
fn moves_and_board_renames_follow_with_edits() {
    let dir = tmp("moves");
    let d = Fake::new();
    let (mut a, mut b) = (Pc::new(&dir, "a"), Pc::new(&dir, "b"));
    a.put("m.md", "memo");
    a.put("업무/n.md", "in a board");
    settle(&mut a, &mut b, &d);
    // a moves m into the board, b edits it meanwhile.
    a.mv("m.md", "업무/m.md");
    b.put("m.md", "memo edited");
    a.sync(&d);
    b.sync(&d);
    a.sync(&d);
    assert_eq!(a.get("업무/m.md").as_deref(), Some("memo edited"));
    assert_eq!(b.get("업무/m.md").as_deref(), Some("memo edited"));
    assert!(b.get("m.md").is_none());
    // Board rename on b.
    b.mv("업무", "회사");
    b.sync(&d);
    a.sync(&d);
    b.sync(&d);
    assert_eq!(a.get("회사/n.md").as_deref(), Some("in a board"));
    assert!(!a.root.join("업무").exists(), "old board folder left");
    assert_eq!(a.memos(), b.memos());
    assert_eq!(d.live_names().len(), 2);
}

#[test]
fn a_run_cut_short_anywhere_loses_nothing_and_settles() {
    for k in 1..60 {
        let dir = tmp(&format!("cut{k}"));
        let d = Fake::new();
        let (mut a, mut b) = (Pc::new(&dir, "a"), Pc::new(&dir, "b"));
        a.put("m.md", "base");
        a.put("gone.md", "to delete");
        a.put("s.md", "stays");
        settle(&mut a, &mut b, &d);
        a.put("m.md", "a edit");
        a.put("new-a.md", "new on a");
        a.rm("gone.md");
        b.put("m.md", "b edit");
        b.put("new-b.md", "new on b");
        a.sync(&d);
        let before = all_texts(&[&a, &b], &d);
        d.0.borrow_mut().calls = 0;
        d.0.borrow_mut().fail_at = Some(k);
        let _ = b.sync_with(&d, false);
        d.0.borrow_mut().fail_at = None;
        invariant(&before, &[&a, &b], &d);
        settle(&mut a, &mut b, &d);
        invariant(&before, &[&a, &b], &d);
        assert_eq!(a.memos(), b.memos(), "cut at {k}");
        // No endless copies.
        let n = a.memos().len();
        settle(&mut a, &mut b, &d);
        assert_eq!(a.memos().len(), n, "cut at {k}");
    }
}

#[test]
fn safety_stops() {
    let dir = tmp("safety");
    let d = Fake::new();
    let (mut a, mut b) = (Pc::new(&dir, "a"), Pc::new(&dir, "b"));
    for i in 0..4 {
        a.put(&format!("{i}.md"), &format!("memo {i}"));
    }
    settle(&mut a, &mut b, &d);
    // The folder is empty (unplugged): nothing happens.
    let saved = a.root.with_extension("away");
    std::fs::rename(&a.root, &saved).unwrap();
    std::fs::create_dir_all(&a.root).unwrap();
    let r = a.sync_with(&d, false);
    assert!(r.blocked.is_some());
    std::fs::remove_dir_all(&a.root).unwrap();
    std::fs::rename(&saved, &a.root).unwrap();
    // Every memo deleted: asks first.
    for i in 0..4 {
        a.rm(&format!("{i}.md"));
    }
    a.put("other.md", "keeps the folder non-empty");
    let r = a.sync_with(&d, false);
    assert!(r.blocked.is_some(), "{r:?}");
    assert_eq!(b.sync(&d).trashed, 0);
    let r = a.sync_with(&d, true);
    assert_eq!(r.tombstoned, 4);
}

#[test]
fn twins_on_drive_become_one() {
    let dir = tmp("twins");
    let d = Fake::new();
    let mut a = Pc::new(&dir, "a");
    {
        let mut r = d.clone();
        let p = BTreeMap::from([("k".to_string(), "memo".to_string())]);
        r.create("t.md", &p, "same").unwrap();
        r.create("t.md", &p, "same").unwrap();
    }
    a.sync(&d);
    a.sync(&d);
    assert_eq!(a.memos().len(), 1);
    assert_eq!(d.live_names().len(), 1);
}

#[test]
fn emptied_or_unreadable_files_are_left_alone() {
    let dir = tmp("frozen");
    let d = Fake::new();
    let (mut a, mut b) = (Pc::new(&dir, "a"), Pc::new(&dir, "b"));
    a.put("e.md", "text");
    settle(&mut a, &mut b, &d);
    a.put("e.md", "");
    let r = a.sync(&d);
    assert_eq!(r.frozen.len(), 1);
    b.sync(&d);
    assert_eq!(b.get("e.md").as_deref(), Some("text"));
    // Not UTF-8: neither sent nor deleted.
    std::fs::write(a.root.join("bin.md"), [0xff, 0xfe, 0x00]).unwrap();
    a.sync(&d);
    assert!(!d.live_names().contains("bin.md"));
    assert!(a.root.join("bin.md").exists());
}

#[test]
fn board_layouts_merge_per_card() {
    let base =
        r#"{"bg":"autumn","cards":{"a.md":{"x":1,"tint":"ocean"},"b.md":{"x":2,"tint":"ocean"}}}"#;
    let here =
        r#"{"bg":"autumn","cards":{"a.md":{"x":5,"tint":"ocean"},"b.md":{"x":2,"tint":"ocean"}}}"#;
    let there = r#"{"bg":"forest","cards":{"a.md":{"x":1,"tint":"ocean"},"b.md":{"x":2,"tint":"rose"},"c.md":{"x":3}}}"#;
    let m: serde_json::Value =
        serde_json::from_str(&crate::engine::merge_board(base, here, there).unwrap()).unwrap();
    assert_eq!(m["bg"], "forest");
    assert_eq!(m["cards"]["a.md"]["x"], 5);
    assert_eq!(m["cards"]["b.md"]["tint"], "rose");
    assert_eq!(m["cards"]["c.md"]["x"], 3);
}

#[test]
fn three_pcs_revive_a_delete_without_losing_either_edit() {
    let dir = tmp("three");
    let d = Fake::new();
    let (mut a, mut b, mut c) = (Pc::new(&dir, "a"), Pc::new(&dir, "b"), Pc::new(&dir, "c"));
    a.put("m.md", "base");
    a.put("k.md", "keep");
    a.sync(&d);
    b.sync(&d);
    c.sync(&d);
    a.rm("m.md");
    a.sync(&d);
    b.put("m.md", "b edit");
    c.put("m.md", "c edit");
    let before = all_texts(&[&a, &b, &c], &d);
    // b revives; c's run had listed the tombstone before b's write lands.
    b.sync(&d);
    c.sync(&d);
    for _ in 0..3 {
        a.sync(&d);
        b.sync(&d);
        c.sync(&d);
    }
    invariant(&before, &[&a, &b, &c], &d);
    assert_eq!(a.memos(), b.memos());
    assert_eq!(b.memos(), c.memos());
    assert!(a.memos().values().any(|t| t == "b edit") && a.memos().values().any(|t| t == "c edit"));
}

#[test]
fn two_uploads_at_once_keep_both() {
    let dir = tmp("race");
    let drive = Fake::new();
    let (mut pc_a, mut pc_b) = (Pc::new(&dir, "a"), Pc::new(&dir, "b"));
    pc_a.put("m.md", "x");
    settle(&mut pc_a, &mut pc_b, &drive);
    pc_a.put("m.md", "a's");
    pc_a.sync(&drive);
    // b uploaded at the same moment, over "x" (it never saw "a's"): what
    // its write leaves on Drive.
    {
        let mut r = drive.clone();
        let id = drive
            .0
            .borrow()
            .files
            .iter()
            .find(|(_, (f, _))| f.name == "m.md")
            .map(|(k, _)| k.clone())
            .unwrap();
        let h = BTreeMap::from([("h".to_string(), Some(md5_hex(b"x")[..8].to_string()))]);
        r.update(&id, None, &h, Some("b's")).unwrap();
    }
    let r = pc_a.sync(&drive);
    assert_eq!(r.conflicts.len(), 1, "{r:?}");
    let texts: Vec<String> = pc_a.memos().into_values().collect();
    assert!(texts.contains(&"a's".to_string()) && texts.contains(&"b's".to_string()));
}

#[test]
fn a_deleted_board_goes_on_every_pc() {
    use glasslet_memo_core::board::Card;
    use glasslet_memo_core::store::Store;
    let dir = tmp("board-delete");
    let drive = Fake::new();
    let (mut pc_a, mut pc_b) = (Pc::new(&dir, "a"), Pc::new(&dir, "b"));
    for i in 0..6 {
        pc_a.put(&format!("keep{i}.md"), &format!("keep {i}"));
    }
    {
        let mut s = Store::open(&pc_a.root).unwrap();
        let w = s.new_board("", "업무", "Board").unwrap();
        let sub = s.new_board(&w, "회의", "Board").unwrap();
        s.create(&w, "할 일", "Untitled", Some(Card::new(1.0, 2.0, "azalea")))
            .unwrap();
        s.create(&sub, "안건", "Untitled", Some(Card::new(3.0, 4.0, "ocean")))
            .unwrap();
    }
    settle(&mut pc_a, &mut pc_b, &drive);
    assert!(pc_b.root.join("업무/회의").is_dir());
    assert!(
        pc_b.root.join("업무/.glasslet/board.json").exists(),
        "layout synced"
    );
    let before = all_texts(&[&pc_a, &pc_b], &drive);
    let mut s = Store::open(&pc_a.root).unwrap();
    let t = s.trash_board("업무").unwrap();
    assert!(!t.kept && !pc_a.root.join("업무").exists());
    settle(&mut pc_a, &mut pc_b, &drive);
    settle(&mut pc_a, &mut pc_b, &drive);
    for pc in [&pc_a, &pc_b] {
        assert!(
            !pc.root.join("업무").exists(),
            "board came back on {:?}",
            pc.root
        );
        assert_eq!(pc.memos().len(), 6);
    }
    // On b they are in the trash, in their board's place there.
    let in_trash = |sub: &str| -> Vec<String> {
        std::fs::read_dir(pc_b.root.join(".glasslet/trash").join(sub))
            .unwrap()
            .flatten()
            .filter(|e| e.path().is_file())
            .map(|e| std::fs::read_to_string(e.path()).unwrap())
            .collect()
    };
    assert_eq!(in_trash("업무"), vec!["할 일".to_string()]);
    assert_eq!(in_trash("업무/회의"), vec!["안건".to_string()]);
    invariant(&before, &[&pc_a, &pc_b], &drive);
    // Undo on a after the sync: the board comes back everywhere.
    s.untrash_board(&t).unwrap();
    settle(&mut pc_a, &mut pc_b, &drive);
    assert!(
        pc_b.memos()
            .iter()
            .any(|(k, v)| k.starts_with("업무/회의/") && v == "안건")
    );
    assert_eq!(pc_a.memos(), pc_b.memos());
}

#[test]
fn set_aside_moves_leftovers_and_skips_an_empty_folder() {
    let base = tmp("aside");
    let dir = base.join("memo");
    let keep = base.join("elsewhere");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::create_dir_all(&keep).unwrap();
    assert_eq!(crate::service::set_aside(&dir, &keep).unwrap(), None);
    assert!(dir.is_dir());
    std::fs::write(dir.join("옛 메모.md"), "옛").unwrap();
    let to = crate::service::set_aside(&dir, &keep).unwrap().unwrap();
    assert!(!dir.exists());
    assert!(
        to.file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("memo.old-")
    );
    assert_eq!(
        std::fs::read_to_string(to.join("옛 메모.md")).unwrap(),
        "옛"
    );
    // A missing folder holds nothing.
    assert_eq!(crate::service::set_aside(&dir, &keep).unwrap(), None);
    // The folder in use, or one around it, never goes aside.
    std::fs::write(keep.join("지금.md"), "지금").unwrap();
    assert!(crate::service::set_aside(&keep, &keep).is_err());
    assert!(crate::service::set_aside(&base, &keep).is_err());
    #[cfg(unix)]
    {
        let alias = base.join("alias");
        std::os::unix::fs::symlink(&keep, &alias).unwrap();
        assert!(crate::service::set_aside(&alias, &keep).is_err());
    }
    assert!(keep.join("지금.md").is_file());
}
