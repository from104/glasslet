//! Two (or three) PCs and one fake Drive.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use glasslet_drive::fake::Fake;
use glasslet_google::hash::md5_hex;
use glasslet_memo_core::board::Card;
use glasslet_memo_core::store::Store;

use crate::engine::{Opts, Report, sync};
use crate::local::{abs, scan, trash_if};
use crate::remote::Remote;
use crate::service::{Paths, move_folder, set_aside};
use crate::state::State;

fn tmp(name: &str) -> PathBuf {
    static ONCE: std::sync::Once = std::sync::Once::new();
    let base = std::env::temp_dir().join(format!("glasslet-memo-sync-{}", std::process::id()));
    ONCE.call_once(|| {
        // SAFETY: set once, before any test reads it.
        unsafe { std::env::set_var("GLASSLET_STATE_DIR", base.join("_state")) };
    });
    let p = base.join(name);
    let _ = fs::remove_dir_all(&p);
    fs::create_dir_all(&p).unwrap();
    p
}

struct Pc {
    root: PathBuf,
    /// Where its sync state is kept between runs.
    state: PathBuf,
}

impl Pc {
    fn new(dir: &Path, n: &str) -> Pc {
        let root = dir.join(n);
        fs::create_dir_all(&root).unwrap();
        let state = dir.join(format!("{n}-state"));
        Pc { root, state }
    }
    fn put(&self, rel: &str, text: &str) {
        let p = abs(&self.root, rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    }
    fn get(&self, rel: &str) -> Option<String> {
        fs::read_to_string(abs(&self.root, rel)).ok()
    }
    /// As the app does: into the trash.
    fn rm(&self, rel: &str) {
        let md5 = md5_hex(self.get(rel).unwrap().as_bytes());
        assert!(trash_if(&self.root, rel, &md5).unwrap().is_some());
    }
    fn mv(&self, from: &str, to: &str) {
        let p = abs(&self.root, to);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::rename(abs(&self.root, from), p).unwrap();
    }
    fn memos(&self) -> BTreeMap<String, String> {
        let memos = scan(&self.root).unwrap().memos;
        memos.into_iter().map(|(k, v)| (k, v.text)).collect()
    }
    fn has_text(&self, text: &str) -> bool {
        self.memos().values().any(|t| t == text)
    }
    fn sync_with(&self, d: &Fake, allow_deletes: bool) -> Report {
        let opts = Opts {
            allow_deletes,
            now: 1_000_000_000,
            account: "me@x".into(),
        };
        let mut st = State::load(&self.state);
        let r = sync(&self.root, &mut st, &mut |_| {}, &mut d.clone(), &opts);
        st.save(&self.state).unwrap();
        r
    }
    fn sync(&self, d: &Fake) -> Report {
        let r = self.sync_with(d, false);
        assert!(r.errors.is_empty(), "{:?}", r.errors);
        r
    }
}

/// PCs `a` and `b` that both have `memos`, synced.
fn two(name: &str, memos: &[(&str, &str)]) -> (Pc, Pc, Fake) {
    let dir = tmp(name);
    let (a, b, d) = (Pc::new(&dir, "a"), Pc::new(&dir, "b"), Fake::new());
    for (rel, text) in memos {
        a.put(rel, text);
    }
    settle(&[&a, &b], &d);
    (a, b, d)
}

fn settle(pcs: &[&Pc], d: &Fake) {
    for _ in 0..3 {
        for p in pcs {
            p.sync(d);
        }
    }
}

/// Every text in `before` is still in some PC's folder or on Drive.
fn invariant(before: &[String], pcs: &[&Pc], d: &Fake) {
    fn walk(dir: &Path, out: &mut Vec<String>) {
        for e in fs::read_dir(dir).unwrap().flatten() {
            if e.path().is_dir() {
                walk(&e.path(), out);
            } else if e.path().extension().is_some_and(|x| x == "md") {
                out.push(fs::read_to_string(e.path()).unwrap());
            }
        }
    }
    let mut now = d.texts();
    for p in pcs {
        walk(&p.root, &mut now);
    }
    for t in before {
        assert!(now.contains(t), "lost: {t:?}");
    }
}

#[test]
fn first_sync_is_a_union() {
    let (a, b, d) = two("union", &[]);
    a.put("one.md", "from a");
    a.put("업무/two.md", "board memo");
    b.put("three.md", "from b");
    b.put("one.md", "b's own one"); // same name, other text: two memos
    settle(&[&a, &b], &d);
    assert_eq!(a.memos(), b.memos());
    assert_eq!(a.memos().len(), 4);
    assert!(a.has_text("from a") && a.has_text("b's own one"));
    assert!(!a.sync(&d).changed(), "quiet when nothing changed");
}

#[test]
fn edits_go_across_and_conflicts_keep_both() {
    let (a, b, d) = two("conflict", &[("m.md", "v1")]);
    a.put("m.md", "v2 from a");
    a.sync(&d);
    b.sync(&d);
    assert_eq!(b.get("m.md").as_deref(), Some("v2 from a"));
    // Both edit offline.
    a.put("m.md", "a's v3");
    b.put("m.md", "b's v3");
    a.sync(&d);
    assert_eq!(b.sync(&d).conflicts.len(), 1);
    settle(&[&a, &b], &d);
    assert_eq!(a.memos(), b.memos());
    assert_eq!(b.get("m.md").as_deref(), Some("b's v3"));
    assert!(a.has_text("a's v3"));
}

#[test]
fn deletes_go_to_the_trash_and_edits_beat_deletes() {
    let memos = [("x.md", "x"), ("y.md", "y"), ("z.md", "z"), ("w.md", "w")];
    let (a, b, d) = two("deletes", &memos);
    a.rm("x.md");
    a.sync(&d);
    assert!(a.get("x.md").is_none(), "came back in the same run");
    assert_eq!(b.sync(&d).trashed, 1);
    assert!(b.get("x.md").is_none());
    assert_eq!(b.get(".glasslet/trash/x.md").as_deref(), Some("x"));
    // Deleted on one, edited on the other: the edit wins, whoever syncs first.
    a.rm("y.md");
    b.put("y.md", "y edited");
    settle(&[&a, &b], &d);
    a.put("z.md", "z edited");
    b.rm("z.md");
    settle(&[&b, &a], &d);
    for pc in [&a, &b] {
        assert_eq!(pc.get("y.md").as_deref(), Some("y edited"));
        assert_eq!(pc.get("z.md").as_deref(), Some("z edited"));
    }
    // Restored from the trash on b: comes back everywhere.
    b.mv(".glasslet/trash/x.md", "x.md");
    settle(&[&b, &a], &d);
    assert_eq!(a.get("x.md").as_deref(), Some("x"));
}

#[test]
fn moves_and_board_renames_follow_with_edits() {
    let (a, b, d) = two("moves", &[("m.md", "memo"), ("업무/n.md", "in a board")]);
    // a moves m into the board, b edits it meanwhile.
    a.mv("m.md", "업무/m.md");
    b.put("m.md", "memo edited");
    settle(&[&a, &b], &d);
    assert_eq!(a.get("업무/m.md").as_deref(), Some("memo edited"));
    assert_eq!(a.memos(), b.memos());
    assert!(b.get("m.md").is_none());
    b.mv("업무", "회사");
    settle(&[&b, &a], &d);
    assert_eq!(a.get("회사/n.md").as_deref(), Some("in a board"));
    assert!(!a.root.join("업무").exists(), "old board folder left");
    assert_eq!(a.memos(), b.memos());
    assert_eq!(d.live_names().len(), 2);
}

#[test]
fn a_run_cut_short_anywhere_loses_nothing_and_settles() {
    let memos = [("m.md", "base"), ("gone.md", "gone"), ("s.md", "stays")];
    for k in 1..60 {
        let (a, b, d) = two(&format!("cut{k}"), &memos);
        a.put("m.md", "a edit");
        a.put("new-a.md", "new on a");
        a.rm("gone.md");
        b.put("m.md", "b edit");
        b.put("new-b.md", "new on b");
        a.sync(&d);
        let before: Vec<String> = [&a, &b]
            .iter()
            .flat_map(|p| p.memos().into_values())
            .collect();
        d.0.borrow_mut().calls = 0;
        d.0.borrow_mut().fail_at = Some(k);
        let _ = b.sync_with(&d, false);
        d.0.borrow_mut().fail_at = None;
        invariant(&before, &[&a, &b], &d);
        settle(&[&a, &b], &d);
        invariant(&before, &[&a, &b], &d);
        assert_eq!(a.memos(), b.memos(), "cut at {k}");
        // No endless copies.
        let n = a.memos().len();
        settle(&[&a, &b], &d);
        assert_eq!(a.memos().len(), n, "cut at {k}");
    }
}

#[test]
fn safety_stops() {
    let memos = [("0.md", "0"), ("1.md", "1"), ("2.md", "2"), ("3.md", "3")];
    let (a, b, d) = two("safety", &memos);
    // The folder is empty (unplugged): nothing happens.
    let saved = a.root.with_extension("away");
    fs::rename(&a.root, &saved).unwrap();
    fs::create_dir_all(&a.root).unwrap();
    assert!(a.sync_with(&d, false).blocked.is_some());
    fs::remove_dir_all(&a.root).unwrap();
    fs::rename(&saved, &a.root).unwrap();
    // Every memo deleted: asks first.
    for (rel, _) in memos {
        a.rm(rel);
    }
    a.put("other.md", "keeps the folder non-empty");
    assert!(a.sync_with(&d, false).blocked.is_some());
    assert_eq!(b.sync(&d).trashed, 0);
    assert_eq!(a.sync_with(&d, true).tombstoned, 4);
}

#[test]
fn twins_on_drive_become_one() {
    let (a, _, d) = two("twins", &[]);
    let p = BTreeMap::from([("k".to_string(), "memo".to_string())]);
    d.clone().create("t.md", &p, "same").unwrap();
    d.clone().create("t.md", &p, "same").unwrap();
    settle(&[&a], &d);
    assert_eq!((a.memos().len(), d.live_names().len()), (1, 1));
}

#[test]
fn emptied_or_unreadable_files_are_left_alone() {
    let (a, b, d) = two("frozen", &[("e.md", "text")]);
    a.put("e.md", "");
    assert_eq!(a.sync(&d).frozen.len(), 1);
    b.sync(&d);
    assert_eq!(b.get("e.md").as_deref(), Some("text"));
    // Not UTF-8: not sent, not deleted.
    fs::write(a.root.join("bin.md"), [0xff, 0xfe, 0x00]).unwrap();
    a.sync(&d);
    assert!(!d.live_names().contains("bin.md"));
    assert!(a.root.join("bin.md").exists());
}

#[test]
fn board_layouts_merge_per_card() {
    let base = r#"{"bg":"autumn","cards":{"a":{"x":1},"b":{"x":2,"tint":"ocean"}}}"#;
    let here = r#"{"bg":"autumn","cards":{"a":{"x":5},"b":{"x":2,"tint":"ocean"}}}"#;
    let there = r#"{"bg":"forest","cards":{"a":{"x":1},"b":{"x":2,"tint":"rose"},"c":{"x":3}}}"#;
    let merged = crate::engine::merge_board(base, here, there).unwrap();
    let m: serde_json::Value = serde_json::from_str(&merged).unwrap();
    assert_eq!(m["bg"], "forest");
    let cards = serde_json::json!({"a":{"x":5},"b":{"x":2,"tint":"rose"},"c":{"x":3}});
    assert_eq!(m["cards"], cards);
}

#[test]
fn three_pcs_revive_a_delete_without_losing_either_edit() {
    let (a, b, d) = two("three", &[("m.md", "base"), ("k.md", "keep")]);
    let c = Pc::new(a.root.parent().unwrap(), "c");
    c.sync(&d);
    a.rm("m.md");
    a.sync(&d);
    b.put("m.md", "b edit");
    c.put("m.md", "c edit");
    settle(&[&b, &c, &a], &d);
    assert_eq!(a.memos(), b.memos());
    assert_eq!(b.memos(), c.memos());
    assert!(a.has_text("b edit") && a.has_text("c edit"));
}

#[test]
fn two_uploads_at_once_keep_both() {
    let (a, _, d) = two("race", &[("m.md", "x")]);
    a.put("m.md", "a's");
    a.sync(&d);
    // b uploaded at the same moment, over "x" (it never saw "a's"): what
    // its write leaves on Drive.
    let id = d.0.borrow().files.keys().next().unwrap().clone();
    let h = BTreeMap::from([("h".to_string(), Some(md5_hex(b"x")[..8].to_string()))]);
    d.clone().update(&id, None, &h, Some("b's")).unwrap();
    assert_eq!(a.sync(&d).conflicts.len(), 1);
    assert!(a.has_text("a's") && a.has_text("b's"));
}

#[test]
fn a_deleted_board_goes_on_every_pc() {
    let (a, b, d) = two("board-delete", &[]);
    for i in 0..6 {
        a.put(&format!("keep{i}.md"), &format!("keep {i}"));
    }
    let mut store = Store::open(&a.root).unwrap();
    let board = store.new_board("", "업무", "").unwrap();
    let sub = store.new_board(&board, "회의", "").unwrap();
    let made = [(&board, "할 일"), (&sub, "안건")].map(|(folder, text)| {
        let card = Card::new(1.0, 2.0, "azalea");
        (store.create(folder, text, "", Some(card)).unwrap(), text)
    });
    settle(&[&a, &b], &d);
    assert!(
        b.get("업무/.glasslet/board.json").is_some(),
        "layout synced"
    );
    let t = store.trash_board("업무").unwrap();
    settle(&[&a, &b], &d);
    for pc in [&a, &b] {
        assert!(!pc.root.join("업무").exists(), "came back: {:?}", pc.root);
        assert_eq!(pc.memos().len(), 6);
    }
    // On b they are in the trash, in their board's place there.
    for (path, text) in &made {
        let trashed = b.get(&format!(".glasslet/trash/{path}"));
        assert_eq!(trashed.as_deref(), Some(*text));
    }
    // Undo on a after the sync: the board comes back everywhere.
    store.untrash_board(&t).unwrap();
    settle(&[&a, &b], &d);
    assert_eq!(b.get(&made[1].0).as_deref(), Some("안건"));
    assert_eq!(a.memos(), b.memos());
}

#[test]
fn set_aside_moves_leftovers_and_never_the_folder_in_use() {
    let base = tmp("aside");
    let (dir, keep) = (base.join("memo"), base.join("elsewhere"));
    fs::create_dir_all(&dir).unwrap();
    fs::create_dir_all(&keep).unwrap();
    fs::write(dir.join("옛 메모.md"), "옛").unwrap();
    let to = set_aside(&dir, &keep).unwrap().unwrap();
    assert!(!dir.exists());
    assert_eq!(fs::read_to_string(to.join("옛 메모.md")).unwrap(), "옛");
    // The folder in use, one around it, or a link to it.
    fs::write(keep.join("지금.md"), "지금").unwrap();
    assert!(set_aside(&keep, &keep).is_err());
    assert!(set_aside(&base, &keep).is_err());
    #[cfg(unix)]
    {
        let alias = base.join("alias");
        std::os::unix::fs::symlink(&keep, &alias).unwrap();
        assert!(set_aside(&alias, &keep).is_err());
    }
}

#[test]
fn moving_the_folder_copies_and_never_overwrites() {
    let dir = tmp("move");
    let (old, new) = (Pc::new(&dir, "old"), Pc::new(&dir, "new"));
    old.put("a.md", "a");
    old.put("업무/b.md", "b");
    new.put("a.md", "other a");
    let p = Paths {
        config_root: dir.join("cfg"),
        config: dir.join("cfg/memo"),
        state: dir.join("state"),
    };
    let m = move_folder(&p, &old.root, &new.root).unwrap();
    assert_eq!((m.copied, m.renamed), (2, vec!["a (2).md".to_string()]));
    assert_eq!(new.get("a.md").as_deref(), Some("other a"));
    assert_eq!(new.get("a (2).md").as_deref(), Some("a"));
    assert_eq!(new.get("업무/b.md").as_deref(), Some("b"));
    assert_eq!(old.get("a.md").as_deref(), Some("a"));
    let prefs = fs::read_to_string(p.config.join("settings.json")).unwrap();
    let prefs = glasslet_memo_core::Prefs::parse(&prefs);
    assert_eq!(prefs.data_dir, new.root.to_string_lossy());
}
