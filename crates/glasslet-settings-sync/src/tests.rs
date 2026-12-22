//! Two PCs, one fake Drive.

use std::collections::BTreeMap;
use std::path::PathBuf;

use glasslet_calc_core::format::Prefs;
use glasslet_calc_core::{BinaryOp, Record, RecordKind};
use glasslet_drive::Remote;
use glasslet_drive::fake::Fake;
use glasslet_google::hash::md5_hex;
use serde_json::{Value, json};

use crate::{DOCS, Report, history, sync};

/// One PC's folder: `cfg` and the sync state beside it.
struct Pc(PathBuf);

impl Pc {
    fn write(&self, file: &str, text: &impl ToString) {
        let p = self.0.join("cfg").join(file);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text.to_string()).unwrap();
    }
    fn read(&self, file: &str) -> String {
        std::fs::read_to_string(self.0.join("cfg").join(file)).unwrap()
    }
    fn json(&self, file: &str) -> Value {
        serde_json::from_str(&self.read(file)).unwrap()
    }
    fn sync(&self, d: &Fake) -> Report {
        let (cfg, state) = (self.0.join("cfg"), self.0.join("state"));
        let r = sync(&cfg, &state, DOCS, &mut d.clone(), "me@x", 1);
        assert!(r.errors.is_empty(), "{:?}", r.errors);
        r
    }
}

fn two(name: &str) -> (Pc, Pc, Fake) {
    let base = format!("glasslet-settings-sync-{}-{name}", std::process::id());
    let base = std::env::temp_dir().join(base);
    let _ = std::fs::remove_dir_all(&base);
    (Pc(base.join("a")), Pc(base.join("c")), Fake::new())
}

#[test]
fn calc_shares_choices_not_its_window_or_the_systems_language() {
    let (a, c, d) = two("calc");
    let file = "calc/settings.json";
    let set = |pc: &Pc, language: &str, tint, x| {
        let p = Prefs {
            language: language.into(),
            tint,
            window_pos: Some((x, 20)),
            ..Prefs::default()
        };
        pc.write(file, &p.to_json(None));
    };
    let get = |pc: &Pc| {
        let mut p = Prefs::default();
        p.merge_json(&pc.read(file)).unwrap();
        (p.language, p.tint, p.window_pos)
    };
    set(&a, "system", 3, 10);
    a.sync(&d);
    // A new PC's defaults must not win; its window place stays.
    set(&c, "en", 0, 500);
    c.sync(&d);
    assert_eq!(get(&c), ("system".into(), 3, Some((500, 20))));
    for language in ["ko", "system"] {
        set(&c, language, 3, 500);
        c.sync(&d);
        a.sync(&d);
        assert_eq!(get(&a), (language.into(), 3, Some((10, 20))));
        // No endless change.
        assert_eq!(c.sync(&d), Report::default());
        assert_eq!(a.sync(&d), Report::default());
    }
}

#[test]
fn each_app_keeps_this_pcs_own_values() {
    let (a, c, d) = two("own");
    let cases = [
        (
            "memo/settings.json",
            json!({"lang":"en","view":"live","list":{"x":1,"tint":"sea"},"memos":{"a.md":{"x":5}}}),
            json!({"lang":"ko","list":{"x":900,"tint":"grey"},"memos":{"b.md":{"x":7}}}),
            json!({"lang":"en","view":"live","list":{"x":900,"tint":"sea"},"memos":{"b.md":{"x":7}}}),
        ),
        (
            "day/settings.json",
            json!({"lang":"en","lunar":2,"alpha":0.6,"onTop":true,"data_dir":"/a/","view":"list","hidden":["c1"]}),
            json!({"lang":"ko","alpha":0.9,"data_dir":"/c/","view":"month","hidden":[]}),
            json!({"lang":"en","lunar":2,"alpha":0.9,"data_dir":"/c/","view":"month","hidden":[]}),
        ),
    ];
    for (file, on_a, on_c, _) in &cases {
        a.write(file, on_a);
        c.write(file, on_c);
    }
    a.sync(&d);
    c.sync(&d);
    for (file, _, _, want) in &cases {
        assert_eq!(&c.json(file), want, "{file}");
    }
    // What is on Drive has none of a's own values.
    for text in d.texts() {
        for own in ["/a/", "0.6", "onTop", "a.md"] {
            assert!(!text.contains(own), "{own} in {text}");
        }
    }
}

#[test]
fn both_pcs_keep_what_each_changed() {
    let (a, c, d) = two("both");
    let file = "shared.json";
    a.write(file, &json!({"h24":true,"week_start":"sun","style":1}));
    a.sync(&d);
    c.sync(&d);
    // A key each, one key both (the later sync wins), one key a does not
    // know: an older app's missing key is no deletion.
    a.write(file, &json!({"h24":false,"style":2}));
    c.write(file, &json!({"h24":true,"week_start":"mon","style":3}));
    a.sync(&d);
    c.sync(&d);
    a.sync(&d);
    let want = json!({"h24":false,"week_start":"mon","style":3});
    assert_eq!((a.json(file), c.json(file)), (want.clone(), want));
    // An unreadable file is left alone.
    c.write(file, &"not json");
    assert_eq!(c.sync(&d).skipped, [file]);
    assert_eq!(c.read(file), "not json");
}

#[test]
fn two_uploads_at_once_lose_no_key() {
    let (a, c, d) = two("race");
    let file = "shared.json";
    let base = json!({"h24":true,"week_start":"sun"});
    a.write(file, &base);
    a.sync(&d);
    c.sync(&d);
    // Each changes a key; a's upload lands, then c's lands over the version
    // before it (c never saw a's).
    a.write(file, &json!({"h24":false,"week_start":"sun"}));
    a.sync(&d);
    let id = d.0.borrow().files.keys().next().unwrap().clone();
    let hash = md5_hex(base.to_string().as_bytes())[..8].to_string();
    let h = BTreeMap::from([("h".to_string(), Some(hash))]);
    let theirs = json!({"h24":true,"week_start":"mon"}).to_string();
    d.clone().update(&id, None, &h, Some(&theirs)).unwrap();
    a.sync(&d);
    c.sync(&d);
    a.sync(&d);
    let want = json!({"h24":false,"week_start":"mon"});
    assert_eq!((a.json(file), c.json(file)), (want.clone(), want));
}

#[test]
fn histories_merge_by_entry_with_each_pcs_ids() {
    let (a, c, d) = two("hist");
    let file = "calc/history.csv";
    let rec = |timestamp, id, memo: &str| Record {
        kind: RecordKind::Binary(BinaryOp::Add),
        left: "1".into(),
        argument: Some("2".into()),
        result: "3".into(),
        id,
        memo: memo.into(),
        timestamp,
    };
    // Entries as "time:id memo", newest first.
    let get = |pc: &Pc| {
        let v = history::from_doc(&pc.read(file)).unwrap();
        let v = v
            .iter()
            .map(|r| format!("{}:{}{} ", r.timestamp, r.id, r.memo));
        v.collect::<String>()
    };
    let set = |pc: &Pc, v: &[Record]| pc.write(file, &history::to_csv_ids(v));
    set(&a, &[rec(3, 3, ""), rec(2, 2, ""), rec(1, 1, "")]);
    set(&c, &[rec(4, 1, "")]);
    a.sync(&d);
    c.sync(&d);
    a.sync(&d);
    // Each PC keeps its ids; new entries count on.
    assert_eq!(get(&a), "4:4 3:3 2:2 1:1 ");
    assert_eq!(get(&c), "4:1 3:4 2:3 1:2 ");
    // a deletes 1 and writes a memo on 3; c deletes 2 and 3 (the memo stays).
    set(&a, &[rec(4, 4, ""), rec(3, 3, "note"), rec(2, 2, "")]);
    set(&c, &[rec(4, 1, ""), rec(1, 2, "")]);
    a.sync(&d);
    c.sync(&d);
    a.sync(&d);
    assert_eq!(get(&a), "4:4 3:3note ");
    assert_eq!(get(&c), "4:1 3:3note ");
    assert_eq!(c.sync(&d), Report::default());
}
