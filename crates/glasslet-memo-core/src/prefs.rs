//! `settings.json` in the config folder (`~/.config/glasslet/memo/`): what
//! differs per machine, so it stays out of the data folder: the language,
//! the data folder itself, and each memo window's place on this screen.

use glasslet_num::to_int;
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;

/// Whether a memo's window is shown in its place (the desktop or its
/// board: the file's folder says which, docs/MEMO-BOARD.md) or hidden.
/// Every memo is in the list whatever it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum WinState {
    #[default]
    Float,
    Hidden,
}

impl WinState {
    fn name(self) -> &'static str {
        match self {
            WinState::Float => "float",
            WinState::Hidden => "hidden",
        }
    }
    fn from_name(s: &str) -> Self {
        match s {
            // The old "card only on its board" is a shown board memo now.
            "hidden" => WinState::Hidden,
            _ => WinState::Float,
        }
    }
}

/// One memo window on this machine. Position in physical pixels (None:
/// not known, as on native Wayland), size in logical pixels.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct MemoPrefs {
    pub state: WinState,
    pub pos: Option<(i32, i32)>,
    pub size: Option<(u32, u32)>,
    pub on_top: bool,
    /// The monitor it was on (name) and its logical place there: put back
    /// on that monitor even when monitors moved or scale differently.
    pub monitor: Option<(String, (f64, f64))>,
    /// The glass's opacity, 0.3–1 (None: the app's default).
    pub alpha: Option<f64>,
}

/// One board's window: its place, glass opacity (0.5–1, None: the app's
/// default), always on top, and whether it was open at quit (it opens again
/// at the start).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct BoardPrefs {
    pub geom: Geometry,
    pub alpha: Option<f64>,
    pub on_top: bool,
    pub open: bool,
}

/// A window's place: physical position (if known) and logical size.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Geometry {
    pub pos: Option<(i32, i32)>,
    pub size: Option<(u32, u32)>,
}

/// What the app does by itself.
#[derive(Clone, Debug, PartialEq)]
pub struct GeneralPrefs {
    /// Start at login, memo windows where they were.
    pub autostart: bool,
    /// Rename a memo's file when its title changes.
    pub rename_with_title: bool,
}

/// How locked memos close again.
#[derive(Clone, Debug, PartialEq)]
pub struct LockPrefs {
    /// Locked memos close again after this many minutes without use; 0 =
    /// open until Memo quits (docs/MEMO-LOCK-DESIGN.md).
    pub after: u32,
    /// Locked memos write no title line (MEMO-LOCK-DESIGN §9.2).
    pub hide_titles: bool,
    /// Locked memos close when the screen locks (§9.4).
    pub on_screen_lock: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Prefs {
    /// "" = the system's.
    pub lang: String,
    pub general: GeneralPrefs,
    /// How a memo shows: "live" (rendered; the pressed line edited as its
    /// source in place), "auto" (source while focused, rendered when not),
    /// "source" or "render".
    pub view: String,
    /// The data folder; "" = the default one.
    pub data_dir: String,
    /// Animations (off = instant, for those who prefer less motion).
    pub motion: bool,
    pub lock: LockPrefs,
    pub list: Geometry,
    /// The list window was open at quit: it opens again at the start, with
    /// the memos and boards.
    pub list_open: bool,
    /// The places folded in the list ("" the desktop, else a board).
    pub list_folded: Vec<String>,
    /// The list window's tint (one of the six) and glass opacity, 0.5–1
    /// (None: the app's default): as a memo window's.
    pub list_tint: String,
    pub list_alpha: Option<f64>,
    /// Each board's window on this machine, by its folder (one window per
    /// board; several can be open).
    pub boards: BTreeMap<String, BoardPrefs>,
    /// Keyed by memo path relative to the data folder.
    pub memos: BTreeMap<String, MemoPrefs>,
    /// The short tips at start (Calc's `showTips`): None before the first
    /// run, when they open once.
    pub show_tips: Option<bool>,
    other: Map<String, Value>,
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs {
            lang: String::new(),
            general: GeneralPrefs {
                autostart: true,
                rename_with_title: true,
            },
            view: "live".into(),
            data_dir: String::new(),
            motion: true,
            lock: LockPrefs {
                after: 5,
                hide_titles: false,
                on_screen_lock: true,
            },
            list: Geometry::default(),
            list_open: false,
            list_folded: Vec::new(),
            list_tint: "grey".into(),
            list_alpha: None,
            boards: BTreeMap::new(),
            memos: BTreeMap::new(),
            show_tips: None,
            other: Map::new(),
        }
    }
}

fn geom_from(value: Option<&Value>) -> Geometry {
    let Some(o) = value.and_then(Value::as_object) else {
        return Geometry::default();
    };
    let int = |key: &str| o.get(key).and_then(Value::as_i64);
    let pos = match (int("x"), int("y")) {
        (Some(x), Some(y)) => Some((to_int::<i32>(x), to_int::<i32>(y))),
        _ => None,
    };
    let size = match (int("w"), int("h")) {
        (Some(w), Some(h)) if w > 0 && h > 0 => Some((to_int::<u32>(w), to_int::<u32>(h))),
        _ => None,
    };
    Geometry { pos, size }
}

fn geom_into(o: &mut Map<String, Value>, g: Geometry) {
    if let Some((x, y)) = g.pos {
        o.insert("x".into(), json!(x));
        o.insert("y".into(), json!(y));
    }
    if let Some((w, h)) = g.size {
        o.insert("w".into(), json!(w));
        o.insert("h".into(), json!(h));
    }
}

impl Prefs {
    pub fn parse(text: &str) -> Self {
        let Ok(Value::Object(mut o)) = serde_json::from_str::<Value>(text) else {
            return Prefs::default();
        };
        let mut p = Prefs::default();
        let string =
            |o: &Map<String, Value>, k: &str| o.get(k).and_then(Value::as_str).map(str::to_string);
        let flag = |o: &Map<String, Value>, k: &str| o.get(k).and_then(Value::as_bool);
        p.lang = string(&o, "lang").unwrap_or_default();
        p.general.autostart = flag(&o, "autostart").unwrap_or(true);
        p.general.rename_with_title = flag(&o, "renameWithTitle").unwrap_or(true);
        p.view = string(&o, "view")
            .filter(|v| matches!(v.as_str(), "live" | "auto" | "source" | "render"))
            .unwrap_or_else(|| "live".into());
        p.data_dir = string(&o, "dataDir").unwrap_or_default();
        p.motion = flag(&o, "motion").unwrap_or(true);
        p.lock.after = o
            .get("lockAfter")
            .and_then(Value::as_u64)
            .map_or(5, |m| m.min(24 * 60) as u32);
        p.lock.hide_titles = flag(&o, "hideLockedTitles").unwrap_or(false);
        p.lock.on_screen_lock = flag(&o, "lockOnScreenLock").unwrap_or(true);
        p.show_tips = flag(&o, "showTips");
        p.read_list(&o);
        p.read_boards(&o);
        p.read_memos(&o);
        for key in [
            "v",
            "lang",
            "autostart",
            "renameWithTitle",
            "view",
            "dataDir",
            "motion",
            "lockAfter",
            "hideLockedTitles",
            "lockOnScreenLock",
            "showTips",
            "list",
            "board",
            "boards",
            "memos",
        ] {
            o.remove(key);
        }
        p.other = o;
        p
    }

    /// The list window's place, state, folds and look.
    fn read_list(&mut self, o: &Map<String, Value>) {
        self.list = geom_from(o.get("list"));
        self.list_open = o
            .get("list")
            .and_then(|v| v.get("open"))
            .and_then(Value::as_bool)
            .unwrap_or(false);
        self.list_folded = o
            .get("list")
            .and_then(|v| v.get("folded"))
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        self.list_tint = o
            .get("list")
            .and_then(|v| v.get("tint"))
            .and_then(Value::as_str)
            .and_then(glasslet_shell::tint::canonical)
            .unwrap_or("grey")
            .into();
        self.list_alpha = o
            .get("list")
            .and_then(|v| v.get("alpha"))
            .and_then(Value::as_f64)
            .map(|a| a.clamp(0.5, 1.0));
    }

    /// Each board's window, the pre-12-02 single one included.
    fn read_boards(&mut self, o: &Map<String, Value>) {
        let board_of = |v: &Value| BoardPrefs {
            geom: geom_from(Some(v)),
            alpha: v
                .get("alpha")
                .and_then(Value::as_f64)
                .map(|a| a.clamp(0.5, 1.0)),
            on_top: v.get("onTop").and_then(Value::as_bool).unwrap_or(false),
            open: v.get("open").and_then(Value::as_bool).unwrap_or(false),
        };
        if let Some(Value::Object(m)) = o.get("boards") {
            for (k, v) in m {
                self.boards.insert(k.clone(), board_of(v));
            }
        }
        // Before 12-02 there was one board window ("board", its folder).
        if let Some(v) = o.get("board")
            && let Some(f) = v
                .get("folder")
                .and_then(Value::as_str)
                .filter(|f| !f.is_empty())
        {
            self.boards
                .entry(f.to_string())
                .or_insert_with(|| board_of(v));
        }
    }

    /// Each memo window's place and state.
    fn read_memos(&mut self, o: &Map<String, Value>) {
        if let Some(Value::Object(map)) = o.get("memos") {
            for (path, entry) in map {
                let geom = geom_from(Some(entry));
                self.memos.insert(
                    path.clone(),
                    MemoPrefs {
                        state: WinState::from_name(
                            entry
                                .get("state")
                                .and_then(Value::as_str)
                                .unwrap_or("float"),
                        ),
                        pos: geom.pos,
                        size: geom.size,
                        on_top: entry.get("onTop").and_then(Value::as_bool).unwrap_or(false),
                        alpha: entry
                            .get("alpha")
                            .and_then(Value::as_f64)
                            .map(|a| a.clamp(0.5, 1.0)),
                        monitor: match (
                            entry.get("mon").and_then(Value::as_str),
                            entry.get("mx").and_then(Value::as_f64),
                            entry.get("my").and_then(Value::as_f64),
                        ) {
                            (Some(name), Some(x), Some(y)) => Some((name.to_string(), (x, y))),
                            _ => None,
                        },
                    },
                );
            }
        }
    }

    #[must_use]
    pub fn to_json(&self) -> String {
        let mut o = self.other.clone();
        o.insert("v".into(), json!(1));
        o.insert("lang".into(), json!(self.lang));
        o.insert("autostart".into(), json!(self.general.autostart));
        o.insert(
            "renameWithTitle".into(),
            json!(self.general.rename_with_title),
        );
        o.insert("view".into(), json!(self.view));
        o.insert("dataDir".into(), json!(self.data_dir));
        o.insert("motion".into(), json!(self.motion));
        o.insert("lockAfter".into(), json!(self.lock.after));
        o.insert("hideLockedTitles".into(), json!(self.lock.hide_titles));
        o.insert("lockOnScreenLock".into(), json!(self.lock.on_screen_lock));
        if let Some(b) = self.show_tips {
            o.insert("showTips".into(), json!(b));
        }
        let mut l = Map::new();
        geom_into(&mut l, self.list);
        if self.list_open {
            l.insert("open".into(), json!(true));
        }
        if !self.list_folded.is_empty() {
            l.insert("folded".into(), json!(self.list_folded));
        }
        l.insert("tint".into(), json!(self.list_tint));
        if let Some(a) = self.list_alpha {
            l.insert("alpha".into(), json!((a * 100.0).round() / 100.0));
        }
        o.insert("list".into(), Value::Object(l));
        let boards: Map<String, Value> = self
            .boards
            .iter()
            .map(|(k, b)| {
                let mut e = Map::new();
                geom_into(&mut e, b.geom);
                if let Some(a) = b.alpha {
                    e.insert("alpha".into(), json!((a * 100.0).round() / 100.0));
                }
                e.insert("onTop".into(), json!(b.on_top));
                e.insert("open".into(), json!(b.open));
                (k.clone(), Value::Object(e))
            })
            .collect();
        o.insert("boards".into(), Value::Object(boards));
        let memos: Map<String, Value> = self
            .memos
            .iter()
            .map(|(k, m)| {
                let mut e = Map::new();
                e.insert("state".into(), json!(m.state.name()));
                geom_into(
                    &mut e,
                    Geometry {
                        pos: m.pos,
                        size: m.size,
                    },
                );
                e.insert("onTop".into(), json!(m.on_top));
                if let Some(a) = m.alpha {
                    e.insert("alpha".into(), json!((a * 100.0).round() / 100.0));
                }
                if let Some((n, (x, y))) = &m.monitor {
                    e.insert("mon".into(), json!(n));
                    e.insert("mx".into(), json!(x.round()));
                    e.insert("my".into(), json!(y.round()));
                }
                (k.clone(), Value::Object(e))
            })
            .collect();
        o.insert("memos".into(), Value::Object(memos));
        serde_json::to_string_pretty(&Value::Object(o)).unwrap_or_default() + "\n"
    }

    /// A memo was renamed or moved: its window follows.
    pub fn rename(&mut self, from: &str, to: &str) {
        if let Some(m) = self.memos.remove(from) {
            self.memos.insert(to.into(), m);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let mut p = Prefs {
            lang: "ko".into(),
            general: GeneralPrefs {
                autostart: false,
                rename_with_title: true,
            },
            ..Prefs::default()
        };
        p.list = Geometry {
            pos: Some((10, -20)),
            size: Some((336, 640)),
        };
        p.list_tint = "forest".into();
        p.list_open = true;
        p.list_alpha = Some(0.8);
        p.boards.insert(
            "업무".into(),
            BoardPrefs {
                geom: Geometry {
                    pos: Some((40, 50)),
                    size: Some((900, 600)),
                },
                alpha: Some(0.7),
                on_top: true,
                open: true,
            },
        );
        p.boards.insert("집".into(), BoardPrefs::default());
        p.list_folded = vec![String::new(), "업무".into()];
        p.memos.insert(
            "a.md".into(),
            MemoPrefs {
                state: WinState::Hidden,
                pos: Some((5, 6)),
                size: Some((240, 180)),
                on_top: true,
                monitor: Some(("DP-1".into(), (12.0, 34.0))),
                alpha: Some(0.65),
            },
        );
        p.memos.insert("b.md".into(), MemoPrefs::default());
        let q = Prefs::parse(&p.to_json());
        assert_eq!(q, p);
    }

    #[test]
    fn one_old_board_window_becomes_its_entry() {
        let p = Prefs::parse(
            r#"{"board":{"folder":"업무","x":1,"y":2,"w":800,"h":500,"alpha":0.7,"onTop":true,"open":true}}"#,
        );
        let b = &p.boards["업무"];
        assert_eq!(
            (b.geom.pos, b.geom.size, b.alpha, b.on_top, b.open),
            (Some((1, 2)), Some((800, 500)), Some(0.7), true, true)
        );
        assert!(!p.to_json().contains("\"board\""));
    }

    #[test]
    fn old_board_state_is_shown() {
        let p = Prefs::parse(
            r#"{"memos":{"업무/a.md":{"state":"board"},"b.md":{"state":"hidden"},"업무/c.md":{"state":"float","x":5,"y":6}}}"#,
        );
        assert_eq!(p.memos["업무/a.md"].state, WinState::Float);
        assert_eq!(p.memos["b.md"].state, WinState::Hidden);
        assert_eq!(
            (p.memos["업무/c.md"].state, p.memos["업무/c.md"].pos),
            (WinState::Float, Some((5, 6)))
        );
    }

    #[test]
    fn broken_or_old_is_default() {
        assert_eq!(Prefs::parse("nope"), Prefs::default());
        let p = Prefs::parse(r#"{"view":"weird","future":[1]}"#);
        assert_eq!(p.view, "live");
        assert!(p.to_json().contains("\"future\""));
    }

    #[test]
    fn rename_moves_window() {
        let mut p = Prefs::default();
        p.memos.insert(
            "a.md".into(),
            MemoPrefs {
                on_top: true,
                ..MemoPrefs::default()
            },
        );
        p.rename("a.md", "b/a.md");
        assert!(p.memos["b/a.md"].on_top && !p.memos.contains_key("a.md"));
    }
}
