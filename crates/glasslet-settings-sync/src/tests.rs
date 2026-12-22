//! Two PCs, one fake Drive.

use std::path::{Path, PathBuf};

use glasslet_calc_core::format::Prefs;
use glasslet_calc_core::{BinaryOp, Record, RecordKind};
use glasslet_drive::Remote;
use glasslet_drive::fake::Fake;
use glasslet_google::hash::md5_hex;
use serde_json::Value;
use std::collections::BTreeMap;

use crate::{DOCS, Report, history, sync};

struct Pc {
    cfg: PathBuf,
    state: PathBuf,
}

impl Pc {
    fn new(base: &Path, n: &str) -> Pc {
        let cfg = base.join(n).join("cfg");
        std::fs::create_dir_all(cfg.join("calc")).unwrap();
        Pc {
            state: base.join(n).join("state"),
            cfg,
        }
    }
    fn prefs(&self) -> Prefs {
        let mut p = Prefs::default();
        if let Ok(t) = std::fs::read_to_string(self.cfg.join("calc/settings.json")) {
            p.merge_json(&t).unwrap();
        }
        p
    }
    fn set(&self, f: impl FnOnce(&mut Prefs)) {
        let mut p = self.prefs();
        f(&mut p);
        std::fs::write(self.cfg.join("calc/settings.json"), p.to_json(None)).unwrap();
    }
    fn hist(&self) -> Vec<Record> {
        std::fs::read_to_string(self.cfg.join("calc/history.csv"))
            .ok()
            .and_then(|t| history::from_doc(&t))
            .unwrap_or_default()
    }
    fn set_hist(&self, r: &[Record]) {
        std::fs::write(self.cfg.join("calc/history.csv"), history::to_csv_ids(r)).unwrap();
    }
    fn sync(&self, d: &Fake) -> Report {
        let mut r = d.clone();
        let rep = sync(&self.cfg, &self.state, DOCS, &mut r, "me@x", 1);
        assert!(rep.errors.is_empty(), "{:?}", rep.errors);
        rep
    }
}

fn base(name: &str) -> PathBuf {
    let b = std::env::temp_dir().join(format!(
        "glasslet-settings-sync-{}-{name}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&b);
    b
}

fn rec(ts: i64, left: &str, id: u64) -> Record {
    Record {
        kind: RecordKind::Binary(BinaryOp::Add),
        left: left.into(),
        argument: Some("2".into()),
        result: "r".into(),
        id,
        memo: String::new(),
        timestamp: ts,
    }
}

#[test]
fn a_new_pc_takes_the_settings_and_keeps_its_window() {
    let b = base("new");
    let d = Fake::new();
    let (a, n) = (Pc::new(&b, "a"), Pc::new(&b, "n"));
    a.set(|p| {
        p.tint = 3;
        p.look.key_hints = true;
        p.window_pos = Some((10, 20));
        p.language = "ko".into();
    });
    a.sync(&d);
    // The window place never went to Drive.
    let on_drive: Value = serde_json::from_str(
        &d.texts()
            .into_iter()
            .find(|t| t.contains("schemaVersion"))
            .unwrap(),
    )
    .unwrap();
    assert!(on_drive.pointer("/glasslet/x").is_none());
    // A new PC with its defaults and its own window place.
    n.set(|p| p.window_pos = Some((500, 600)));
    n.sync(&d);
    let np = n.prefs();
    assert_eq!(np.tint, 3, "the new PC's default must not win");
    assert!(np.look.key_hints);
    assert_eq!(np.language, "ko");
    assert_eq!(np.window_pos, Some((500, 600)));
    // Quiet after that, both sides.
    assert_eq!(n.sync(&d), Report::default());
    assert_eq!(a.sync(&d), Report::default());
}

#[test]
fn both_pcs_keep_what_each_changed() {
    let dir = base("both");
    let drive = Fake::new();
    let (pc_a, pc_c) = (Pc::new(&dir, "a"), Pc::new(&dir, "c"));
    pc_a.set(|p| p.tint = 1);
    pc_a.sync(&drive);
    pc_c.sync(&drive);
    pc_a.set(|p| p.look.key_hints = true);
    pc_c.set(|p| p.show_tips = false);
    pc_a.sync(&drive);
    pc_c.sync(&drive);
    pc_a.sync(&drive);
    assert!(pc_a.prefs().look.key_hints && pc_c.prefs().look.key_hints);
    assert!(!pc_a.prefs().show_tips && !pc_c.prefs().show_tips);
    assert_eq!(pc_a.prefs().tint, 1);
    // An app that does not know a key (older) does not delete it elsewhere.
    let f = pc_a.cfg.join("calc/settings.json");
    let mut v: Value = serde_json::from_str(&std::fs::read_to_string(&f).unwrap()).unwrap();
    v.as_object_mut().unwrap().remove("radix");
    std::fs::write(&f, serde_json::to_string(&v).unwrap()).unwrap();
    pc_a.sync(&drive);
    pc_c.sync(&drive);
    let cv: Value = serde_json::from_str(
        &std::fs::read_to_string(pc_c.cfg.join("calc/settings.json")).unwrap(),
    )
    .unwrap();
    assert!(cv.get("radix").is_some());
}

#[test]
fn histories_merge_by_entry_with_each_pcs_ids() {
    let b = base("hist");
    let d = Fake::new();
    let (a, c) = (Pc::new(&b, "a"), Pc::new(&b, "c"));
    a.set_hist(&[rec(2, "a2", 2), rec(1, "a1", 1)]);
    c.set_hist(&[rec(3, "c3", 1)]);
    a.sync(&d);
    c.sync(&d);
    a.sync(&d);
    let lefts = |v: Vec<Record>| v.iter().map(|r| r.left.clone()).collect::<Vec<_>>();
    assert_eq!(lefts(a.hist()), vec!["c3", "a2", "a1"]);
    assert_eq!(lefts(c.hist()), vec!["c3", "a2", "a1"]);
    // c keeps its own id 1 for c3; a's new entry gets a's next id.
    assert_eq!(c.hist().iter().find(|r| r.left == "c3").unwrap().id, 1);
    assert_eq!(a.hist().iter().find(|r| r.left == "c3").unwrap().id, 3);
    // A delete on one PC goes everywhere.
    a.set_hist(
        &a.hist()
            .into_iter()
            .filter(|r| r.left != "a1")
            .collect::<Vec<_>>(),
    );
    a.sync(&d);
    c.sync(&d);
    assert_eq!(lefts(c.hist()), vec!["c3", "a2"]);
    assert_eq!(c.sync(&d), Report::default());
}

#[test]
fn shared_settings_sync_and_unreadable_files_are_left_alone() {
    let dir = base("shared");
    let drive = Fake::new();
    let (pc_a, pc_c) = (Pc::new(&dir, "a"), Pc::new(&dir, "c"));
    std::fs::write(
        pc_a.cfg.join("shared.json"),
        r#"{"week_start":"sun","h24":true}"#,
    )
    .unwrap();
    pc_a.sync(&drive);
    pc_c.sync(&drive);
    let v: Value =
        serde_json::from_str(&std::fs::read_to_string(pc_c.cfg.join("shared.json")).unwrap())
            .unwrap();
    assert_eq!(v["week_start"], "sun");
    std::fs::write(pc_c.cfg.join("shared.json"), "not json").unwrap();
    let r = pc_c.sync(&drive);
    assert_eq!(r.skipped, vec!["shared.json".to_string()]);
    assert_eq!(
        std::fs::read_to_string(pc_c.cfg.join("shared.json")).unwrap(),
        "not json"
    );
}

#[test]
fn memo_keeps_its_window_places() {
    let dir = base("memo");
    let drive = Fake::new();
    let (pc_a, pc_c) = (Pc::new(&dir, "a"), Pc::new(&dir, "c"));
    std::fs::create_dir_all(pc_a.cfg.join("memo")).unwrap();
    std::fs::create_dir_all(pc_c.cfg.join("memo")).unwrap();
    std::fs::write(
        pc_a.cfg.join("memo/settings.json"),
        r#"{"lang":"en","view":"live","list":{"x":1,"tint":"ocean"},"memos":{"a.md":{"x":5}}}"#,
    )
    .unwrap();
    std::fs::write(
        pc_c.cfg.join("memo/settings.json"),
        r#"{"lang":"ko","list":{"x":900,"tint":"grey"},"memos":{"b.md":{"x":7}}}"#,
    )
    .unwrap();
    pc_a.sync(&drive);
    pc_c.sync(&drive);
    let v: Value = serde_json::from_str(
        &std::fs::read_to_string(pc_c.cfg.join("memo/settings.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(v["lang"], "en");
    assert_eq!(v["list"]["tint"], "ocean");
    assert_eq!(v["list"]["x"], 900);
    assert!(v["memos"].get("a.md").is_none() && v["memos"].get("b.md").is_some());
}

#[test]
fn day_and_todo_sync_their_choices_and_keep_this_pcs() {
    let dir = base("daytodo");
    let drive = Fake::new();
    let (pc_a, pc_c) = (Pc::new(&dir, "a"), Pc::new(&dir, "c"));
    for pc in [&pc_a, &pc_c] {
        std::fs::create_dir_all(pc.cfg.join("day")).unwrap();
        std::fs::create_dir_all(pc.cfg.join("todo")).unwrap();
    }
    std::fs::write(pc_a.cfg.join("day/settings.json"), r#"{"v":1,"lang":"en","tint":"ocean","lunar":2,"minutes":30,"alpha":0.6,"onTop":true,"data_dir":"/a/day","view":"list","hidden":["c1"]}"#).unwrap();
    std::fs::write(
        pc_a.cfg.join("todo/settings.json"),
        r#"{"v":1,"lang":"en","new_bottom":true,"remind":"-1h","data_dir":"/a/todo"}"#,
    )
    .unwrap();
    std::fs::write(
        pc_c.cfg.join("day/settings.json"),
        r#"{"v":1,"lang":"ko","alpha":0.9,"data_dir":"/c/day","view":"month","hidden":[]}"#,
    )
    .unwrap();
    std::fs::write(
        pc_c.cfg.join("todo/settings.json"),
        r#"{"v":1,"lang":"ko","data_dir":"/c/todo"}"#,
    )
    .unwrap();
    pc_a.sync(&drive);
    pc_c.sync(&drive);
    let read = |f: &str| -> Value {
        serde_json::from_str(&std::fs::read_to_string(pc_c.cfg.join(f)).unwrap()).unwrap()
    };
    let day = read("day/settings.json");
    assert_eq!(
        (
            day["lang"].as_str(),
            day["tint"].as_str(),
            day["lunar"].as_i64(),
            day["minutes"].as_i64()
        ),
        (Some("en"), Some("ocean"), Some(2), Some(30)),
        "the choices came"
    );
    assert_eq!(
        (
            day["alpha"].as_f64(),
            day["data_dir"].as_str(),
            day["view"].as_str()
        ),
        (Some(0.9), Some("/c/day"), Some("month")),
        "this PC's stay"
    );
    assert_eq!(day["hidden"], serde_json::json!([]));
    assert!(day.get("onTop").is_none(), "a's on-top never left a");
    let todo = read("todo/settings.json");
    assert_eq!(
        (
            todo["lang"].as_str(),
            todo["new_bottom"].as_bool(),
            todo["remind"].as_str()
        ),
        (Some("en"), Some(true), Some("-1h"))
    );
    assert_eq!(todo["data_dir"], "/c/todo");
    // What is on Drive has none of a's own values.
    let mut r = drive.clone();
    for f in r.list().unwrap() {
        let text = r.download(&f.id).unwrap();
        assert!(
            !text.contains("/a/") && !text.contains("0.6") && !text.contains("onTop"),
            "{text}"
        );
    }
    // c changes a choice; a takes it, keeps its glass.
    std::fs::write(
        pc_c.cfg.join("todo/settings.json"),
        r#"{"v":1,"lang":"ko","new_bottom":true,"remind":"-1h","data_dir":"/c/todo"}"#,
    )
    .unwrap();
    pc_c.sync(&drive);
    pc_a.sync(&drive);
    let todo: Value = serde_json::from_str(
        &std::fs::read_to_string(pc_a.cfg.join("todo/settings.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(
        (todo["lang"].as_str(), todo["data_dir"].as_str()),
        (Some("ko"), Some("/a/todo"))
    );
}

#[test]
fn following_the_system_language_is_no_endless_change() {
    let b = base("locale");
    let d = Fake::new();
    let (a, n) = (Pc::new(&b, "a"), Pc::new(&b, "n"));
    a.set(|p| p.language = "system".into());
    a.sync(&d);
    n.set(|p| p.language = "en".into());
    n.sync(&d);
    assert_eq!(n.prefs().language, "system");
    assert_eq!(n.sync(&d), Report::default());
    assert_eq!(a.sync(&d), Report::default());
    // Choosing a language goes across; going back to the system's too.
    n.set(|p| p.language = "ko".into());
    n.sync(&d);
    a.sync(&d);
    assert_eq!(a.prefs().language, "ko");
    a.set(|p| p.language = "system".into());
    a.sync(&d);
    n.sync(&d);
    assert_eq!(n.prefs().language, "system");
    assert_eq!(n.sync(&d), Report::default());
}

#[test]
fn two_uploads_at_once_lose_no_key() {
    let dir = base("race");
    let drive = Fake::new();
    let (pc_a, pc_c) = (Pc::new(&dir, "a"), Pc::new(&dir, "c"));
    pc_a.set(|p| p.tint = 1);
    pc_a.sync(&drive);
    pc_c.sync(&drive);
    // Both change a different key; a's upload lands, then c's lands over
    // the version before it (c never saw a's).
    pc_a.set(|p| p.look.key_hints = true);
    let before_c = std::fs::read_to_string(pc_c.cfg.join("calc/settings.json")).unwrap();
    pc_a.sync(&drive);
    {
        let mut r = drive.clone();
        let (id, old) = drive
            .0
            .borrow()
            .files
            .iter()
            .find(|(_, (f, _))| f.name == "cfg/calc/settings.json")
            .map(|(k, (_, t))| (k.clone(), t.clone()))
            .unwrap();
        let _ = old;
        let mut p = Prefs::default();
        p.merge_json(&before_c).unwrap();
        p.show_tips = false;
        let proj = crate::project(&DOCS[1], &p.to_json(None)).unwrap();
        let first = crate::project(&DOCS[1], &before_c).unwrap();
        let h = BTreeMap::from([(
            "h".to_string(),
            Some(md5_hex(first.as_bytes())[..8].to_string()),
        )]);
        r.update(&id, None, &h, Some(&proj)).unwrap();
    }
    pc_a.sync(&drive);
    pc_c.sync(&drive);
    pc_a.sync(&drive);
    assert!(
        pc_a.prefs().look.key_hints && !pc_a.prefs().show_tips,
        "a lost a key"
    );
    assert!(
        pc_c.prefs().look.key_hints && !pc_c.prefs().show_tips,
        "c lost a key"
    );
}
